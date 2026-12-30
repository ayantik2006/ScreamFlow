//! Speech-to-text with Amazon Transcribe streaming. Uses the same AWS keys and region as Bedrock.
//! Audio is streamed while the user is still speaking, so only the tail is left to process on release.
//! No S3 bucket is involved.
use crate::{audio, bedrock::Creds};
use anyhow::{anyhow, Result};
use aws_sdk_transcribestreaming::config::{BehaviorVersion, Credentials, Region};
use aws_sdk_transcribestreaming::error::DisplayErrorContext;
use aws_sdk_transcribestreaming::primitives::Blob;
use aws_sdk_transcribestreaming::types::{error::AudioStreamError, AudioEvent, AudioStream, LanguageCode, MediaEncoding, TranscriptResultStream};
use std::time::Duration;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

/// Candidates for "Auto-detect". Transcribe needs a list, and a short one is more accurate.
const AUTO_LANGUAGES: &str = "en-IN,hi-IN";

pub struct Transcript {
    pub text: String,
    pub language: String,
}

/// The app's language setting as a Transcribe code; `None` means auto-detect.
fn language_code(setting: &str) -> Result<Option<LanguageCode>> {
    let code = match setting {
        "" | "unknown" => return Ok(None),
        "od-IN" => "or-IN",
        "ur-IN" | "as-IN" => return Err(anyhow!("Amazon Transcribe cannot stream this language. Pick another in Settings.")),
        other => other,
    };
    Ok(Some(LanguageCode::from(code)))
}

/// One utterance being transcribed. Audio goes in through the sender returned by `channel`;
/// the transcript is final once every sender has been dropped.
pub struct Session(tauri::async_runtime::JoinHandle<Result<Transcript>>);

impl Session {
    /// `rate` is the sample rate of the mono audio that will arrive on `audio`.
    pub fn start(creds: Result<Creds>, language: String, audio: UnboundedReceiver<Vec<f32>>, rate: u32) -> Self {
        Self(tauri::async_runtime::spawn(async move { stream(&creds?, audio, rate, &language).await }))
    }

    /// Waits for the final transcript. Call after the recording has stopped.
    pub async fn finish(mut self, seconds: f64) -> Result<Transcript> {
        match tokio::time::timeout(Duration::from_secs(20 + seconds as u64), &mut self.0).await {
            Ok(joined) => joined.map_err(|e| anyhow!("Transcription task failed: {e}"))?,
            Err(_) => Err(anyhow!("Amazon Transcribe timed out. Check your network.")),
        }
    }
}

impl Drop for Session {
    /// Cancelled or abandoned recordings must not keep streaming.
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub fn channel() -> (UnboundedSender<Vec<f32>>, UnboundedReceiver<Vec<f32>>) {
    mpsc::unbounded_channel()
}

/// Regroups captured audio into 100 ms blocks of 16 kHz PCM events.
fn events(audio: UnboundedReceiver<Vec<f32>>, rate: u32) -> impl futures_util::Stream<Item = Result<AudioStream, AudioStreamError>> {
    let block = rate as usize / 10;
    // The SDK polls once more after the end, which `unfold` alone does not allow.
    futures_util::StreamExt::fuse(futures_util::stream::unfold((audio, Vec::<f32>::new()), move |(mut audio, mut pending)| async move {
        while pending.len() < block {
            match audio.recv().await {
                Some(samples) => pending.extend(samples),
                None => break,
            }
        }
        if pending.is_empty() {
            return None;
        }
        let rest = pending.split_off(block.min(pending.len()));
        let pcm = audio::encode_pcm(&audio::resample(&pending, rate, audio::TARGET_RATE));
        let event = AudioStream::AudioEvent(AudioEvent::builder().audio_chunk(Blob::new(pcm)).build());
        Some((Ok(event), (audio, rest)))
    }))
}

async fn stream(creds: &Creds, audio: UnboundedReceiver<Vec<f32>>, rate: u32, language: &str) -> Result<Transcript> {
    let config = aws_sdk_transcribestreaming::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new(creds.region.clone()))
        .credentials_provider(Credentials::new(&creds.access_key_id, &creds.secret_access_key, None, None, "voxflow"))
        .build();
    let request = aws_sdk_transcribestreaming::Client::from_conf(config)
        .start_stream_transcription()
        .media_encoding(MediaEncoding::Pcm)
        .media_sample_rate_hertz(audio::TARGET_RATE as i32)
        .audio_stream(events(audio, rate).into());
    let fixed = language_code(language)?;
    let request = match &fixed {
        Some(code) => request.language_code(code.clone()),
        None => request.identify_multiple_languages(true).language_options(AUTO_LANGUAGES),
    };

    let fail = |e: String| anyhow!("Amazon Transcribe failed: {}", e.chars().take(300).collect::<String>());
    let mut out = request.send().await.map_err(|e| fail(DisplayErrorContext(e).to_string()))?;
    let mut text: Vec<String> = vec![];
    let mut detected = fixed.map(|c| c.as_str().to_string()).unwrap_or_default();
    while let Some(event) = out.transcript_result_stream.recv().await.map_err(|e| fail(DisplayErrorContext(e).to_string()))? {
        let TranscriptResultStream::TranscriptEvent(event) = event else { continue };
        for result in event.transcript.iter().flat_map(|t| t.results()).filter(|r| !r.is_partial()) {
            if let Some(said) = result.alternatives().first().and_then(|a| a.transcript()) {
                text.push(said.trim().to_string());
            }
            if detected.is_empty() {
                detected = result.language_code().map(|c| c.as_str().to_string()).unwrap_or_default();
            }
        }
    }
    Ok(Transcript { text: text.join(" ").trim().to_string(), language: detected })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_language_settings() {
        assert!(language_code("unknown").unwrap().is_none());
        assert_eq!(language_code("od-IN").unwrap().unwrap().as_str(), "or-IN");
        assert_eq!(language_code("hi-IN").unwrap().unwrap().as_str(), "hi-IN");
        assert!(language_code("ur-IN").is_err());
    }

    /// Transcribes a 16 kHz mono 16-bit WAV with the stored keys.
    /// `TEST_WAV=path cargo test --lib live_transcribe -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_transcribe() {
        let wav = std::fs::read(std::env::var("TEST_WAV").expect("set TEST_WAV")).unwrap();
        let data = wav.windows(4).position(|w| w == b"data").expect("data chunk") + 8;
        let samples: Vec<f32> = wav[data..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        for language in ["en-IN", "unknown"] {
            // Fed at real-time pace, as the microphone would; the number that matters is the wait after release.
            let (tx, rx) = channel();
            let session = Session::start(crate::bedrock::get_creds(), language.into(), rx, audio::TARGET_RATE);
            for part in samples.chunks(1600) {
                tx.send(part.to_vec()).unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            drop(tx);
            let released = std::time::Instant::now();
            let secs = samples.len() as f64 / audio::TARGET_RATE as f64;
            let r = session.finish(secs).await.unwrap_or_else(|e| panic!("[{language}] {e}"));
            println!("[{language}] audio={secs:.1}s wait_after_release={}ms lang={} text={:?}", released.elapsed().as_millis(), r.language, r.text);
        }
    }
}
