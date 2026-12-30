//! Live meeting transcription. `SttProvider` is the seam for other engines (Whisper, Sarvam, ...);
//! `Transcribe` is the Amazon Transcribe implementation.
use crate::{audio::TARGET_RATE, bedrock::Creds};
use aws_sdk_transcribestreaming::config::{BehaviorVersion, Credentials, Region};
use aws_sdk_transcribestreaming::error::DisplayErrorContext;
use aws_sdk_transcribestreaming::primitives::Blob;
use aws_sdk_transcribestreaming::types::{error::AudioStreamError, AudioEvent, AudioStream, ItemType, LanguageCode, MediaEncoding, Result as SttResult, TranscriptResultStream};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;

/// One stretch of speech by one voice. Times are milliseconds of recorded meeting audio.
#[derive(Clone, Debug, PartialEq)]
pub struct Utterance {
    /// Voice number within this audio source; None when the engine cannot tell voices apart.
    pub speaker: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub confidence: Option<f64>,
}

#[derive(Clone, Debug)]
pub enum SttEvent {
    /// Text still being recognised; replaced by the next partial or final.
    Partial(String),
    Final(Vec<Utterance>),
    Connected,
    Reconnecting(String),
    /// Something the user should know that does not stop transcription.
    Notice(String),
    /// Transcription of this source has stopped for good.
    Failed(String),
}

pub trait SttProvider: Send + Sync {
    /// Transcribes 16 kHz mono PCM until `audio` closes. `offset_ms` is the meeting time of the first sample.
    fn start(&self, language: String, offset_ms: i64, audio: UnboundedReceiver<Vec<i16>>, events: UnboundedSender<SttEvent>) -> tauri::async_runtime::JoinHandle<()>;
}

pub struct Transcribe {
    pub creds: Creds,
}

/// Samples per audio event (100 ms).
const BLOCK: usize = TARGET_RATE as usize / 10;
/// Audio kept for resending after a dropped connection.
const REPLAY_CAP: usize = TARGET_RATE as usize * 300;

/// Audio not yet covered by a final result, so a reconnect can send it again.
#[derive(Default)]
struct Replay {
    samples: VecDeque<i16>,
    /// Index of `samples[0]` in the whole source.
    base: u64,
    closed: bool,
}

impl Replay {
    fn end(&self) -> u64 {
        self.base + self.samples.len() as u64
    }
    fn push(&mut self, chunk: &[i16]) {
        self.samples.extend(chunk);
        let extra = self.samples.len().saturating_sub(REPLAY_CAP);
        self.samples.drain(..extra);
        self.base += extra as u64;
    }
    fn trim_to(&mut self, index: u64) {
        let n = (index.saturating_sub(self.base) as usize).min(self.samples.len());
        self.samples.drain(..n);
        self.base += n as u64;
    }
    /// The next block at or after `cursor`; partial blocks only once the source has closed.
    fn block(&self, cursor: u64) -> Option<(Vec<i16>, u64)> {
        let from = cursor.max(self.base);
        let available = (self.end() - from.min(self.end())) as usize;
        if available == 0 || (available < BLOCK && !self.closed) {
            return None;
        }
        let start = (from - self.base) as usize;
        let n = available.min(BLOCK);
        Some((self.samples.range(start..start + n).copied().collect(), from + n as u64))
    }
}

type Shared = Arc<Mutex<Replay>>;

/// The request body for one connection: buffered audio first, then live audio as it arrives.
fn events(replay: Shared, grown: watch::Receiver<u64>, cursor: u64) -> impl futures_util::Stream<Item = Result<AudioStream, AudioStreamError>> {
    futures_util::StreamExt::fuse(futures_util::stream::unfold((replay, grown, cursor), |(replay, mut grown, cursor)| async move {
        loop {
            let (block, closed, backlog) = {
                let r = replay.lock();
                (r.block(cursor), r.closed, r.end().saturating_sub(cursor))
            };
            if let Some((samples, next)) = block {
                // Catching up after an outage: faster than real time, but not all at once.
                if backlog > 3 * BLOCK as u64 {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
                let event = AudioStream::AudioEvent(AudioEvent::builder().audio_chunk(Blob::new(bytes)).build());
                return Some((Ok(event), (replay, grown, next)));
            }
            if closed || grown.changed().await.is_err() && replay.lock().block(cursor).is_none() {
                return None;
            }
        }
    }))
}

/// Splits one final result where the speaker changes.
fn utterances(result: &SttResult, offset_ms: i64) -> Vec<Utterance> {
    let ms = |s: f64| offset_ms + (s * 1000.0).round() as i64;
    let Some(alt) = result.alternatives().first() else { return vec![] };
    let whole = alt.transcript().unwrap_or("").trim();
    if whole.is_empty() {
        return vec![];
    }
    let speakers: Vec<&str> = alt.items().iter().filter_map(|i| i.speaker()).collect();
    let confidence = |list: &[f64]| (!list.is_empty()).then(|| list.iter().sum::<f64>() / list.len() as f64);
    if speakers.windows(2).all(|w| w[0] == w[1]) {
        let scores: Vec<f64> = alt.items().iter().filter_map(|i| i.confidence()).collect();
        return vec![Utterance {
            speaker: speakers.first().map(|s| s.to_string()),
            start_ms: ms(result.start_time()),
            end_ms: ms(result.end_time()),
            text: whole.to_string(),
            confidence: confidence(&scores),
        }];
    }
    let mut out: Vec<(Utterance, Vec<f64>)> = vec![];
    for item in alt.items() {
        let word = item.content().unwrap_or("");
        let punctuation = item.r#type() == Some(&ItemType::Punctuation);
        let speaker = item.speaker().map(str::to_string);
        match out.last_mut() {
            Some((u, scores)) if punctuation || u.speaker == speaker => {
                if !punctuation {
                    u.text.push(' ');
                    u.end_ms = ms(item.end_time());
                }
                u.text.push_str(word);
                scores.extend(item.confidence());
            }
            _ if punctuation => {}
            _ => out.push((
                Utterance { speaker, start_ms: ms(item.start_time()), end_ms: ms(item.end_time()), text: word.to_string(), confidence: None },
                item.confidence().into_iter().collect(),
            )),
        }
    }
    smooth(out).into_iter().map(|(mut u, scores)| { u.confidence = confidence(&scores); u }).collect()
}

/// Streaming speaker labels often flip for a word or two mid-sentence ("That works for | me").
/// Such a fragment, spoken without a pause, belongs to the sentence around it.
fn smooth(runs: Vec<(Utterance, Vec<f64>)>) -> Vec<(Utterance, Vec<f64>)> {
    let fragment = |u: &Utterance| u.text.split_whitespace().count() <= 2 && u.end_ms - u.start_ms < 1200;
    let open = |u: &Utterance| !u.text.ends_with(['.', '?', '!', '।']);
    let joined = |a: &Utterance, b: &Utterance| b.start_ms - a.end_ms < 300;
    let mut out: Vec<(Utterance, Vec<f64>)> = vec![];
    let mut runs = runs.into_iter().peekable();
    while let Some((u, mut scores)) = runs.next() {
        match out.last_mut() {
            // The tail of the previous sentence, or the same speaker again after a fragment was absorbed.
            Some((prev, all)) if joined(prev, &u) && (prev.speaker == u.speaker || fragment(&u) && open(prev)) => {
                prev.text.push(' ');
                prev.text.push_str(&u.text);
                prev.end_ms = u.end_ms;
                all.append(&mut scores);
            }
            _ => match runs.peek_mut() {
                // The head of the next sentence.
                Some((next, all)) if fragment(&u) && open(&u) && joined(&u, next) => {
                    next.text = format!("{} {}", u.text, next.text);
                    next.start_ms = u.start_ms;
                    all.append(&mut scores);
                }
                _ => out.push((u, scores)),
            },
        }
    }
    out
}

enum Ended {
    Done,
    /// Worth another attempt.
    Lost(String),
    /// The request itself was refused.
    Refused(String),
    /// Keys or permissions: retrying cannot help.
    Denied(String),
}

fn classify(error: String) -> Ended {
    let short: String = error.chars().take(300).collect();
    let has = |words: &[&str]| words.iter().any(|w| error.contains(w));
    if has(&["AccessDenied", "UnrecognizedClient", "InvalidSignature", "security token", "not authorized", "SubscriptionRequired"]) {
        Ended::Denied(short)
    } else if has(&["BadRequestException"]) {
        Ended::Refused(short)
    } else {
        Ended::Lost(short)
    }
}

struct Connection<'a> {
    client: &'a aws_sdk_transcribestreaming::Client,
    language: &'a str,
    diarize: bool,
    offset_ms: i64,
    replay: &'a Shared,
    grown: watch::Receiver<u64>,
    out: &'a UnboundedSender<SttEvent>,
}

impl Connection<'_> {
    async fn run(self) -> Ended {
        let cursor = self.replay.lock().base;
        let offset = self.offset_ms + (cursor * 1000 / TARGET_RATE as u64) as i64;
        let mut request = self
            .client
            .start_stream_transcription()
            .media_encoding(MediaEncoding::Pcm)
            .media_sample_rate_hertz(TARGET_RATE as i32)
            .show_speaker_label(self.diarize)
            .audio_stream(events(self.replay.clone(), self.grown, cursor).into());
        request = match self.language {
            "" | "unknown" => request.identify_multiple_languages(true).language_options("en-IN,hi-IN"),
            "od-IN" => request.language_code(LanguageCode::from("or-IN")),
            code => request.language_code(LanguageCode::from(code)),
        };
        let mut stream = match request.send().await {
            Ok(s) => s,
            Err(e) => return classify(DisplayErrorContext(e).to_string()),
        };
        let _ = self.out.send(SttEvent::Connected);
        loop {
            let event = match stream.transcript_result_stream.recv().await {
                Ok(Some(e)) => e,
                Ok(None) => break,
                Err(e) => return classify(DisplayErrorContext(e).to_string()),
            };
            let TranscriptResultStream::TranscriptEvent(event) = event else { continue };
            for result in event.transcript.iter().flat_map(|t| t.results()) {
                if result.is_partial() {
                    if let Some(text) = result.alternatives().first().and_then(|a| a.transcript()) {
                        let _ = self.out.send(SttEvent::Partial(text.to_string()));
                    }
                    continue;
                }
                let done = utterances(result, offset);
                // This audio is transcribed; it never needs to be sent again.
                self.replay.lock().trim_to(cursor + (result.end_time() * TARGET_RATE as f64) as u64);
                if !done.is_empty() {
                    let _ = self.out.send(SttEvent::Final(done));
                }
            }
        }
        // The service can end a stream (4 h limit, idle) while audio is still coming.
        if self.replay.lock().closed { Ended::Done } else { Ended::Lost("The transcription stream ended.".into()) }
    }
}

async fn run(creds: Creds, language: String, offset_ms: i64, mut audio: UnboundedReceiver<Vec<i16>>, out: UnboundedSender<SttEvent>) {
    let replay: Shared = Default::default();
    let (grown_tx, grown_rx) = watch::channel(0u64);
    let buffer = replay.clone();
    let pump = tauri::async_runtime::spawn(async move {
        while let Some(chunk) = audio.recv().await {
            let end = {
                let mut r = buffer.lock();
                r.push(&chunk);
                r.end()
            };
            let _ = grown_tx.send(end);
        }
        buffer.lock().closed = true;
        let _ = grown_tx.send(u64::MAX);
    });

    let config = aws_sdk_transcribestreaming::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new(creds.region.clone()))
        .credentials_provider(Credentials::new(&creds.access_key_id, &creds.secret_access_key, None, None, "voxflow"))
        .build();
    let client = aws_sdk_transcribestreaming::Client::from_conf(config);

    let mut diarize = true;
    let mut failures = 0u32;
    loop {
        // Connect only once there is something to send.
        let mut grown = grown_rx.clone();
        loop {
            let (ready, closed) = {
                let r = replay.lock();
                (r.samples.len() >= BLOCK || (r.closed && !r.samples.is_empty()), r.closed)
            };
            if ready {
                break;
            }
            if closed || grown.changed().await.is_err() {
                pump.abort();
                return;
            }
        }
        let started = std::time::Instant::now();
        let connection = Connection { client: &client, language: &language, diarize, offset_ms, replay: &replay, grown: grown_rx.clone(), out: &out };
        let problem = match connection.run().await {
            Ended::Done => break,
            Ended::Denied(e) => {
                let _ = out.send(SttEvent::Failed(format!("Amazon Transcribe refused the keys: {e}")));
                break;
            }
            Ended::Refused(e) if diarize => {
                diarize = false;
                let _ = out.send(SttEvent::Notice(format!("Speaker separation is not available for this language setting, so voices are not told apart. ({e})")));
                continue;
            }
            Ended::Refused(e) => {
                let _ = out.send(SttEvent::Failed(format!("Amazon Transcribe rejected the request: {e}")));
                break;
            }
            Ended::Lost(e) => e,
        };
        // A connection that lasted a while was healthy; start the backoff again.
        failures = if started.elapsed() > Duration::from_secs(60) { 1 } else { failures + 1 };
        let closed = replay.lock().closed;
        if closed && failures > 3 {
            let _ = out.send(SttEvent::Failed(format!("The end of the meeting could not be transcribed: {problem}")));
            break;
        }
        let _ = out.send(SttEvent::Reconnecting(problem));
        tokio::time::sleep(Duration::from_secs((1u64 << failures.min(4)).min(15))).await;
    }
    pump.abort();
}

impl SttProvider for Transcribe {
    fn start(&self, language: String, offset_ms: i64, audio: UnboundedReceiver<Vec<i16>>, events: UnboundedSender<SttEvent>) -> tauri::async_runtime::JoinHandle<()> {
        tauri::async_runtime::spawn(run(self.creds.clone(), language, offset_ms, audio, events))
    }
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()).filter(|w| !w.is_empty()).collect()
}

/// Whether `mic` is the loudspeakers being picked up again: nearly all its words were also heard
/// on the system audio at the same time. Very short replies are never treated as echo.
pub fn is_echo(mic: &str, system: &str) -> bool {
    let mic = words(mic);
    if mic.len() < 4 {
        return false;
    }
    let mut pool = words(system);
    let shared = mic.iter().filter(|w| pool.iter().position(|p| &p == w).map(|i| pool.swap_remove(i)).is_some()).count();
    shared * 10 >= mic.len() * 7
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_sdk_transcribestreaming::types::{Alternative, Item};

    fn item(word: &str, speaker: &str, start: f64) -> Item {
        Item::builder().content(word).speaker(speaker).start_time(start).end_time(start + 0.4).confidence(0.8).r#type(ItemType::Pronunciation).build()
    }

    #[test]
    fn a_result_is_split_where_the_speaker_changes() {
        let dot = Item::builder().content(".").r#type(ItemType::Punctuation).build();
        let alt = Alternative::builder().transcript("Hello there. Hi.").items(item("Hello", "0", 0.0)).items(item("there", "0", 0.5)).items(dot.clone()).items(item("Hi", "1", 1.2)).items(dot).build();
        let r = SttResult::builder().start_time(0.0).end_time(1.6).alternatives(alt).build();
        let u = utterances(&r, 10_000);
        assert_eq!(u.iter().map(|u| (u.speaker.as_deref().unwrap(), u.text.as_str(), u.start_ms)).collect::<Vec<_>>(), [("0", "Hello there.", 10_000), ("1", "Hi.", 11_200)]);
        assert!((u[0].confidence.unwrap() - 0.8).abs() < 1e-9);
    }

    #[test]
    fn a_flickering_label_does_not_split_a_sentence() {
        let dot = Item::builder().content(".").r#type(ItemType::Punctuation).build();
        let result = |items: Vec<Item>| {
            let alt = Alternative::builder().transcript("x").set_items(Some(items)).build();
            SttResult::builder().start_time(0.0).end_time(3.0).alternatives(alt).build()
        };
        let tail = utterances(&result(vec![item("That", "2", 0.0), item("works", "2", 0.4), item("for", "2", 0.8), item("me", "1", 1.2), dot.clone()]), 0);
        assert_eq!(tail.iter().map(|u| (u.speaker.as_deref(), u.text.as_str())).collect::<Vec<_>>(), [(Some("2"), "That works for me.")]);
        let head = utterances(&result(vec![item("So", "1", 0.0), item("we", "0", 0.4), item("should", "0", 0.8), item("go", "0", 1.2), dot.clone()]), 0);
        assert_eq!(head.iter().map(|u| (u.speaker.as_deref(), u.text.as_str())).collect::<Vec<_>>(), [(Some("0"), "So we should go.")]);
        let reply = utterances(&result(vec![item("Ready", "0", 0.0), dot.clone(), item("Yes", "1", 0.5), dot]), 0);
        assert_eq!(reply.len(), 2, "a short answer to a finished sentence stays with its speaker");
    }

    #[test]
    fn replay_resends_only_untranscribed_audio() {
        let mut r = Replay::default();
        r.push(&vec![1; BLOCK * 3 + 10]);
        r.trim_to(BLOCK as u64);
        let (first, next) = r.block(0).unwrap();
        assert_eq!((first.len(), next), (BLOCK, 2 * BLOCK as u64));
        assert!(r.block(3 * BLOCK as u64).is_none(), "a partial block waits for more audio");
        r.closed = true;
        assert_eq!(r.block(3 * BLOCK as u64).unwrap().0.len(), 10);
        assert!(r.block(r.end()).is_none());
    }

    #[test]
    fn echo_needs_nearly_the_same_words() {
        assert!(is_echo("we should ship it on friday", "I think we should ship it on Friday."));
        assert!(!is_echo("no, let's wait until monday", "I think we should ship it on Friday."));
        assert!(!is_echo("yes sure", "yes sure"), "short agreement is kept");
    }
}
