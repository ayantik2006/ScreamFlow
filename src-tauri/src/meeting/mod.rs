//! Meeting notetaker: lifecycle of a recording and the commands the UI calls.
//! Independent of voice typing; they share only the microphone, the AWS keys and the database.
mod ai;
mod capture;
mod export;
pub mod store;
mod stt;

use crate::{bedrock, pipeline::AppState};
use capture::{Capture, Event, Sinks, Source, Wav};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use stt::{SttEvent, SttProvider, Transcribe, Utterance};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State};
use tauri_plugin_dialog::DialogExt;

type Res<T> = Result<T, String>;
fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

#[derive(Serialize, Clone, Debug)]
pub struct SourceStatus {
    pub source: &'static str,
    pub ok: bool,
    pub message: String,
}

/// What the UI needs to redraw a recording it was not watching.
#[derive(Serialize, Clone)]
pub struct Live {
    pub id: i64,
    pub paused: bool,
    pub elapsed_ms: i64,
    pub devices: Vec<SourceStatus>,
    pub transcription: Vec<SourceStatus>,
}

struct Active {
    id: i64,
    language: String,
    with_system: bool,
    capture: Capture,
    provider: Arc<dyn SttProvider>,
    /// Transcription tasks and the tasks storing their results.
    tasks: Vec<tauri::async_runtime::JoinHandle<()>>,
    devices: Arc<Mutex<Vec<SourceStatus>>>,
    transcription: Arc<Mutex<Vec<SourceStatus>>>,
}

#[derive(Default)]
pub struct Meetings {
    active: Mutex<Option<Active>>,
    /// Serialises start, pause, resume and stop.
    lifecycle: tokio::sync::Mutex<()>,
    /// Serialises transcript writes so echo removal sees the other source's lines.
    writes: Arc<Mutex<()>>,
}

fn upsert(list: &Mutex<Vec<SourceStatus>>, status: SourceStatus) {
    let mut list = list.lock();
    list.retain(|s| s.source != status.source);
    list.push(status);
}

#[derive(Serialize, Clone)]
struct Partial<'a> {
    meeting_id: i64,
    source: &'static str,
    text: &'a str,
}

/// Saves final results, dropping microphone lines that only repeat the loudspeakers.
fn store_final(app: &AppHandle, meeting_id: i64, source: Source, utterances: Vec<Utterance>) {
    let st = app.state::<AppState>();
    let _write = app.state::<Meetings>().writes.clone();
    let _write = _write.lock();
    for u in utterances {
        let other = if source == Source::Mic { "system" } else { "mic" };
        // Results are cut differently per source, so compare against everything said nearby.
        let nearby = match st.db.overlapping(meeting_id, other, u.start_ms - 1500, u.end_ms + 1500) {
            Ok(n) => n,
            Err(err) => {
                eprintln!("echo check: {err}");
                vec![]
            }
        };
        if source == Source::Mic {
            let heard = nearby.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
            if stt::is_echo(&u.text, &heard) {
                continue;
            }
        } else {
            for mic in nearby.iter().filter(|m| stt::is_echo(&m.text, &u.text)) {
                if st.db.delete_segment(mic.id).is_ok() {
                    let _ = app.emit("meeting-segment-removed", mic.id);
                }
            }
        }
        let speaker = format!("{}-{}", source.key(), u.speaker.as_deref().unwrap_or("0"));
        match st.db.add_segment(meeting_id, &speaker, u.start_ms, u.end_ms, &u.text, u.confidence) {
            Ok(segment) => {
                let _ = app.emit("meeting-segment", segment);
            }
            Err(err) => {
                eprintln!("save segment: {err}");
                let _ = app.emit("notice", format!("A transcript line could not be saved: {err}"));
            }
        }
    }
}

/// Starts transcription of one source and returns where to send its audio.
fn transcribe(
    app: &AppHandle,
    provider: &dyn SttProvider,
    meeting_id: i64,
    source: Source,
    language: &str,
    offset_ms: i64,
    status: Arc<Mutex<Vec<SourceStatus>>>,
    tasks: &mut Vec<tauri::async_runtime::JoinHandle<()>>,
) -> tokio::sync::mpsc::UnboundedSender<Vec<i16>> {
    let (audio_tx, audio_rx) = tokio::sync::mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    tasks.push(provider.start(language.to_string(), offset_ms, audio_rx, event_tx));
    let app = app.clone();
    tasks.push(tauri::async_runtime::spawn(async move {
        while let Some(event) = event_rx.recv().await {
            let report = |ok: bool, message: String| {
                let s = SourceStatus { source: source.key(), ok, message };
                upsert(&status, s.clone());
                let _ = app.emit("meeting-stt", s);
            };
            match event {
                SttEvent::Partial(text) => {
                    let _ = app.emit("meeting-partial", Partial { meeting_id, source: source.key(), text: &text });
                }
                SttEvent::Final(u) => {
                    let _ = app.emit("meeting-partial", Partial { meeting_id, source: source.key(), text: "" });
                    store_final(&app, meeting_id, source, u);
                }
                SttEvent::Connected => report(true, "Transcribing".into()),
                SttEvent::Reconnecting(why) => report(false, format!("Reconnecting… {why}")),
                SttEvent::Notice(n) => {
                    let _ = app.emit("notice", n);
                }
                SttEvent::Failed(why) => {
                    report(false, why.clone());
                    let _ = app.emit("notice", why);
                }
            }
        }
    }));
    audio_tx
}

fn show_badge(app: &AppHandle, on: bool) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(if on { "ScreamFlow: recording a meeting" } else { "ScreamFlow" }));
    }
    let Some(w) = app.get_webview_window("recbadge") else { return };
    if !on {
        let _ = w.hide();
        return;
    }
    if let Ok(Some(m)) = app.primary_monitor() {
        let width = (200.0 * m.scale_factor()) as i32;
        let x = m.position().x + m.size().width as i32 - width - (16.0 * m.scale_factor()) as i32;
        let y = m.position().y + (40.0 * m.scale_factor()) as i32;
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    let _ = w.show();
}

pub fn is_recording(app: &AppHandle) -> bool {
    app.state::<Meetings>().active.lock().is_some()
}

#[derive(Deserialize)]
pub struct StartOptions {
    title: String,
    language: String,
    device: Option<String>,
    system_audio: bool,
    save_audio: bool,
    /// The user confirmed that the participants agreed to be recorded.
    consent: bool,
}

#[tauri::command]
pub async fn meeting_start(app: AppHandle, options: StartOptions) -> Res<i64> {
    if !options.consent {
        return Err("Recording needs the consent of the people in the meeting.".into());
    }
    let meetings = app.state::<Meetings>();
    let _guard = meetings.lifecycle.lock().await;
    if meetings.active.lock().is_some() {
        return Err("A meeting is already being recorded.".into());
    }
    let st = app.state::<AppState>();
    let creds = bedrock::get_creds().map_err(e)?;
    let title = options.title.trim();
    let title = if title.is_empty() { format!("Meeting {}", chrono::Local::now().format("%d %b, %H:%M")) } else { title.to_string() };
    let id = st.db.create_meeting(&title, &options.language).map_err(e)?;

    let started = (|| -> anyhow::Result<Active> {
        let wav = if options.save_audio {
            let dir = app.path().app_data_dir()?.join("meetings");
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(format!("{id}.wav"));
            st.db.set_audio_path(id, &path.to_string_lossy())?;
            Some(Wav::create(&path)?)
        } else {
            None
        };
        let provider: Arc<dyn SttProvider> = Arc::new(Transcribe { creds });
        let devices: Arc<Mutex<Vec<SourceStatus>>> = Default::default();
        let transcription: Arc<Mutex<Vec<SourceStatus>>> = Default::default();
        let mut tasks = vec![];
        let mut start = |source| transcribe(&app, provider.as_ref(), id, source, &options.language, 0, transcription.clone(), &mut tasks);
        let sinks = Sinks { mic: Some(start(Source::Mic)), system: options.system_audio.then(|| start(Source::System)) };
        let handle = app.clone();
        let seen = devices.clone();
        let count = std::sync::atomic::AtomicU32::new(0);
        let capture = Capture::start(options.device.clone(), options.system_audio, wav, sinks, move |event| match event {
            Event::Levels { mic, system } => {
                let _ = handle.emit("meeting-level", (mic, system));
                // Keep the stored duration close to the truth in case the app is killed.
                let n = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if n % 100 == 0 {
                    let _ = handle.state::<AppState>().db.set_duration(id, i64::from(n) * 100);
                }
            }
            Event::Status { source, ok, message } => {
                let s = SourceStatus { source: source.key(), ok, message };
                upsert(&seen, s.clone());
                let _ = handle.emit("meeting-device", s);
            }
        })?;
        Ok(Active { id, language: options.language.clone(), with_system: options.system_audio, capture, provider, tasks, devices, transcription })
    })();

    match started {
        Ok(active) => {
            *meetings.active.lock() = Some(active);
            show_badge(&app, true);
            let _ = app.emit("meetings-changed", ());
            Ok(id)
        }
        Err(err) => {
            let _ = st.db.delete_meeting(id);
            Err(e(err))
        }
    }
}

#[tauri::command]
pub async fn meeting_pause(app: AppHandle) -> Res<()> {
    let meetings = app.state::<Meetings>();
    let _guard = meetings.lifecycle.lock().await;
    if let Some(a) = meetings.active.lock().as_ref() {
        a.capture.pause();
    }
    let _ = app.emit("meetings-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn meeting_resume(app: AppHandle) -> Res<()> {
    let meetings = app.state::<Meetings>();
    let _guard = meetings.lifecycle.lock().await;
    if let Some(a) = meetings.active.lock().as_mut() {
        if a.capture.is_paused() {
            let offset = a.capture.elapsed_ms();
            let (provider, language, id, status) = (a.provider.clone(), a.language.clone(), a.id, a.transcription.clone());
            let mut start = |source| transcribe(&app, provider.as_ref(), id, source, &language, offset, status.clone(), &mut a.tasks);
            let sinks = Sinks { mic: Some(start(Source::Mic)), system: a.with_system.then(|| start(Source::System)) };
            a.capture.resume(sinks);
        }
    }
    let _ = app.emit("meetings-changed", ());
    Ok(())
}

/// Stops recording, waits for the last words to be transcribed and saves the meeting.
pub async fn stop_active(app: &AppHandle) -> Res<Option<i64>> {
    let meetings = app.state::<Meetings>();
    let _guard = meetings.lifecycle.lock().await;
    // The meeting stays "active" until it is saved, so a second stop or quit waits its turn.
    let Some(active) = meetings.active.lock().take() else { return Ok(None) };
    let _ = app.emit("meeting-stopping", active.id);
    let id = active.id;
    let capture = active.capture;
    let duration = tauri::async_runtime::spawn_blocking(move || capture.stop()).await.map_err(e)?;
    let drain = futures_util::future::join_all(active.tasks);
    if tokio::time::timeout(Duration::from_secs(30), drain).await.is_err() {
        let _ = app.emit("notice", "The last part of the meeting took too long to transcribe and may be missing.");
    }
    let st = app.state::<AppState>();
    st.db.finish_meeting(id, duration).map_err(e)?;
    let streams = if active.with_system { 2.0 } else { 1.0 };
    st.db.log_usage("stt", duration as f64 / 1000.0 * streams, 0, 0);
    show_badge(app, false);
    let _ = app.emit("meetings-changed", ());
    Ok(Some(id))
}

#[tauri::command]
pub async fn meeting_stop(app: AppHandle) -> Res<Option<i64>> {
    stop_active(&app).await
}

#[tauri::command]
pub fn meeting_active(meetings: State<Meetings>) -> Option<Live> {
    meetings.active.lock().as_ref().map(|a| Live {
        id: a.id,
        paused: a.capture.is_paused(),
        elapsed_ms: a.capture.elapsed_ms(),
        devices: a.devices.lock().clone(),
        transcription: a.transcription.lock().clone(),
    })
}

#[tauri::command]
pub fn meeting_list(st: State<AppState>) -> Res<Vec<store::Meeting>> {
    st.db.meetings().map_err(e)
}

#[derive(Serialize)]
pub struct Detail {
    meeting: store::Meeting,
    segments: Vec<store::Segment>,
    speakers: Vec<store::Speaker>,
    notes: Vec<store::Note>,
    actions: Vec<store::ActionItem>,
    chat: Vec<store::ChatMessage>,
}

#[tauri::command]
pub fn meeting_get(app: AppHandle, st: State<AppState>, id: i64) -> Res<Detail> {
    let meeting = st.db.meeting(id).map_err(e)?;
    // The player may read this one recording, nothing else on disk.
    if let Some(path) = &meeting.audio_path {
        app.asset_protocol_scope().allow_file(path).map_err(e)?;
    }
    Ok(Detail {
        meeting,
        segments: st.db.segments(id).map_err(e)?,
        speakers: st.db.speakers(id).map_err(e)?,
        notes: st.db.notes(id).map_err(e)?,
        actions: st.db.actions(id).map_err(e)?,
        chat: st.db.chat_history(id).map_err(e)?,
    })
}

fn required(value: &str, what: &str, max: usize) -> Res<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(format!("{what} cannot be empty."));
    }
    if v.chars().count() > max {
        return Err(format!("{what} is too long (limit {max} characters)."));
    }
    Ok(v.to_string())
}

#[tauri::command]
pub fn meeting_rename(app: AppHandle, st: State<AppState>, id: i64, title: String) -> Res<()> {
    st.db.rename_meeting(id, &required(&title, "The title", 200)?).map_err(e)?;
    let _ = app.emit("meetings-changed", ());
    Ok(())
}

#[tauri::command]
pub fn meeting_delete(app: AppHandle, meetings: State<Meetings>, st: State<AppState>, id: i64) -> Res<()> {
    if meetings.active.lock().as_ref().is_some_and(|a| a.id == id) {
        return Err("Stop the recording before deleting it.".into());
    }
    let audio = st.db.meeting(id).map_err(e)?.audio_path;
    if let Some(path) = audio {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("The recording could not be deleted: {err}")),
        }
    }
    st.db.delete_meeting(id).map_err(e)?;
    let _ = app.emit("meetings-changed", ());
    Ok(())
}

#[tauri::command]
pub fn meeting_rename_speaker(st: State<AppState>, id: i64, speaker_id: String, name: String) -> Res<()> {
    st.db.rename_speaker(id, &speaker_id, &required(&name, "The name", 60)?).map_err(e)
}

#[tauri::command]
pub fn meeting_highlight(st: State<AppState>, segment_id: i64, on: bool) -> Res<()> {
    st.db.set_highlight(segment_id, on).map_err(e)
}

#[tauri::command]
pub fn meeting_save_note(st: State<AppState>, meeting_id: i64, note_id: Option<i64>, content: String, ts_ms: i64, kind: String) -> Res<i64> {
    if kind != "note" && kind != "bookmark" {
        return Err("Unknown note type.".into());
    }
    let content = required(&content, "A note", 10_000)?;
    st.db.save_note(meeting_id, note_id, &content, ts_ms.max(0), &kind).map_err(e)
}

#[tauri::command]
pub fn meeting_delete_note(st: State<AppState>, id: i64) -> Res<()> {
    st.db.delete_note(id).map_err(e)
}

#[tauri::command]
pub fn meeting_action_done(st: State<AppState>, id: i64, done: bool) -> Res<()> {
    st.db.set_action_done(id, done).map_err(e)
}

#[tauri::command]
pub fn meeting_search(st: State<AppState>, query: String) -> Res<Vec<store::SearchHit>> {
    st.db.search_meetings(&query).map_err(e)
}

/// Writes the report for a finished meeting.
pub(crate) async fn generate_report(st: &AppState, id: i64) -> anyhow::Result<()> {
    let meeting = st.db.meeting(id)?;
    let segments = st.db.segments(id)?;
    if segments.is_empty() {
        anyhow::bail!("There is no transcript to summarise.");
    }
    let speakers = st.db.speakers(id)?;
    let notes = st.db.notes(id)?;
    let context = ai::context(&meeting.title, &meeting.started_at, &segments, &speakers, &notes)?;
    let model = st.db.settings().llm_model;
    let creds = bedrock::get_creds()?;
    let reply = st.bedrock.chat_long(&creds, &model, ai::REPORT_PROMPT, &context, 8000).await?;
    st.db.log_usage("llm", 0.0, reply.prompt_tokens, reply.completion_tokens);
    if reply.truncated {
        anyhow::bail!("The report was cut off by the length limit. Try again.");
    }
    let end = segments.iter().map(|s| s.end_ms).max().unwrap_or(0).max(meeting.duration_ms);
    let report = ai::parse_report(&reply.text, &context, &speakers, end)?;
    // Only replace the automatic title, never one the user typed.
    let title = (meeting.title.starts_with("Meeting ") && !report.title.trim().is_empty()).then(|| report.title.trim().to_string());
    st.db.save_report(id, title.as_deref(), &serde_json::to_string(&report)?, &report.search_text(), &report.actions())?;
    Ok(())
}

#[tauri::command]
pub async fn meeting_summarize(app: AppHandle, id: i64) -> Res<()> {
    generate_report(&app.state::<AppState>(), id).await.map_err(|err| {
        eprintln!("meeting report: {err:#}");
        e(err)
    })?;
    let _ = app.emit("meetings-changed", ());
    Ok(())
}

pub(crate) async fn ask(st: &AppState, id: i64, question: &str) -> anyhow::Result<String> {
    let meeting = st.db.meeting(id)?;
    let segments = st.db.segments(id)?;
    if segments.is_empty() {
        anyhow::bail!("This meeting has no transcript yet.");
    }
    let context = ai::context(&meeting.title, &meeting.started_at, &segments, &st.db.speakers(id)?, &st.db.notes(id)?)?;
    let system = format!("{}\n\n{context}", ai::ASK_PROMPT);
    let message = ai::ask_message(&st.db.chat_history(id)?, question);
    let creds = bedrock::get_creds()?;
    let reply = st.bedrock.chat_long(&creds, &st.db.settings().llm_model, &system, &message, 2000).await?;
    st.db.log_usage("llm", 0.0, reply.prompt_tokens, reply.completion_tokens);
    let answer = if reply.truncated { format!("{}\n\n(The answer was cut off.)", reply.text) } else { reply.text };
    st.db.add_chat(id, question, &answer)?;
    Ok(answer)
}

#[tauri::command]
pub async fn meeting_ask(app: AppHandle, id: i64, question: String) -> Res<String> {
    let question = required(&question, "The question", 2000)?;
    ask(&app.state::<AppState>(), id, &question).await.map_err(e)
}

/// Returns the saved path, or None if the user cancelled.
#[tauri::command]
pub async fn meeting_export(app: AppHandle, id: i64, format: String) -> Res<Option<String>> {
    let (content, title) = {
        let st = app.state::<AppState>();
        let m = st.db.meeting(id).map_err(e)?;
        let (segments, speakers) = (st.db.segments(id).map_err(e)?, st.db.speakers(id).map_err(e)?);
        let content = match format.as_str() {
            "md" => export::markdown(&m, &segments, &speakers, &st.db.notes(id).map_err(e)?, &st.db.actions(id).map_err(e)?),
            "txt" => export::text(&segments, &speakers),
            _ => return Err("Unknown export format.".into()),
        };
        (content, m.title)
    };
    let name: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '-' }).take(80).collect();
    let dialog = app.dialog().file().set_file_name(format!("{}.{format}", name.trim())).add_filter(if format == "md" { "Markdown" } else { "Text" }, &[format.as_str()]);
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_save_file()).await.map_err(e)?;
    let Some(path) = picked else { return Ok(None) };
    let path = path.into_path().map_err(e)?;
    std::fs::write(&path, content).map_err(|err| format!("Could not save the file: {err}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole chain on real services, without the UI: speech from a WAV file through Amazon
    /// Transcribe into the database, then the report and two questions through Bedrock.
    /// `MEETING_WAV=16k-mono.wav cargo test live_meeting -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_meeting() {
        let wav = std::fs::read(std::env::var("MEETING_WAV").expect("set MEETING_WAV")).unwrap();
        let data = wav.windows(4).position(|w| w == b"data").expect("data chunk") + 8;
        let samples: Vec<i16> = wav[data..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let db = std::env::temp_dir().join(format!("voxflow-live-meeting-{}.db", std::process::id()));
        let st = AppState {
            db: Arc::new(crate::db::Db::open(&db).unwrap()),
            phase: Mutex::new(crate::pipeline::Phase::Idle),
            recorder: Mutex::new(None),
            started: Mutex::new(None),
            target: Mutex::new(Default::default()),
            session: Mutex::new(None),
            bedrock: bedrock::Bedrock::new(),
        };
        for language in ["unknown", "en-IN"] {
            let id = st.db.create_meeting("Meeting live test", language).unwrap();
            let (audio_tx, audio_rx) = tokio::sync::mpsc::unbounded_channel();
            let (event_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
            let task = Transcribe { creds: bedrock::get_creds().unwrap() }.start(language.into(), 0, audio_rx, event_tx);
            let feed = samples.clone();
            tokio::spawn(async move {
                for chunk in feed.chunks(1600) {
                    audio_tx.send(chunk.to_vec()).unwrap();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            });
            let mut partials = 0;
            while let Some(event) = events.recv().await {
                match event {
                    SttEvent::Partial(_) => partials += 1,
                    SttEvent::Final(list) => {
                        for u in list {
                            println!("[{language}] {u:?}");
                            st.db.add_segment(id, &format!("mic-{}", u.speaker.as_deref().unwrap_or("0")), u.start_ms, u.end_ms, &u.text, u.confidence).unwrap();
                        }
                    }
                    other => println!("[{language}] {other:?}"),
                }
            }
            task.await.unwrap();
            println!("[{language}] partials={partials} speakers={:?}", st.db.speakers(id).unwrap());
            assert!(!st.db.segments(id).unwrap().is_empty(), "nothing was transcribed");
            if language == "en-IN" {
                st.db.finish_meeting(id, samples.len() as i64 / 16).unwrap();
                generate_report(&st, id).await.unwrap();
                println!("REPORT {}", st.db.meeting(id).unwrap().report.unwrap());
                println!("ACTIONS {:?}", st.db.actions(id).unwrap());
                for q in ["What deadlines were mentioned?", "What did they decide about hiring a designer?"] {
                    println!("Q {q}\nA {}", ask(&st, id, q).await.unwrap());
                }
            }
        }
    }
}
