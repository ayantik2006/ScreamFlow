//! Meeting audio: microphone and system output captured side by side on one clock.
//!
//! Each source delivers exactly the same number of samples per tick (silence when a device gives
//! nothing), so timestamps from both line up with each other and with the saved recording.
//! System audio is the default output device opened for input: WASAPI loopback on Windows, a
//! Core Audio process tap on macOS 14.6+.
use crate::audio::{resample, TARGET_RATE};
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat};
use parking_lot::Mutex;
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

pub const TICK: Duration = Duration::from_millis(100);
const BLOCK: usize = TARGET_RATE as usize / 10;
/// Ticks run this far behind real time so device jitter does not turn into gaps.
const LAG: Duration = Duration::from_millis(200);
const DEVICE_CHECK: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Mic,
    System,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::Mic => "mic",
            Source::System => "system",
        }
    }
}

struct Input {
    source: Source,
    /// Chosen microphone; None follows the system default.
    wanted: Option<String>,
    stream: Option<cpal::Stream>,
    device_name: String,
    native: Arc<Mutex<Vec<f32>>>,
    failed: Arc<AtomicBool>,
    rate: u32,
    last_check: Option<Instant>,
}

#[allow(deprecated)] // `name()` matches the device names already stored in settings.
fn name_of(d: &cpal::Device) -> String {
    d.name().unwrap_or_default()
}

fn pick(source: Source, wanted: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    match source {
        Source::System => host.default_output_device(),
        Source::Mic => wanted
            .and_then(|n| host.input_devices().ok()?.find(|d| name_of(d) == n))
            .or_else(|| host.default_input_device()),
    }
}

impl Input {
    fn new(source: Source, wanted: Option<String>) -> Self {
        Self { source, wanted, stream: None, device_name: String::new(), native: Default::default(), failed: Default::default(), rate: TARGET_RATE, last_check: None }
    }

    fn open(&mut self) -> Result<()> {
        self.close();
        let device = pick(self.source, self.wanted.as_deref()).ok_or_else(|| anyhow!("No device found"))?;
        let config = match self.source {
            Source::Mic => device.default_input_config(),
            Source::System => device.default_output_config(),
        }
        .map_err(|e| anyhow!("Cannot open the device: {e}"))?;
        let channels = (config.channels() as usize).max(1);
        self.rate = config.sample_rate();
        self.failed.store(false, Ordering::Relaxed);
        let failed = self.failed.clone();
        let on_error = move |e| {
            eprintln!("meeting audio stream error: {e}");
            failed.store(true, Ordering::Relaxed);
        };

        macro_rules! build {
            ($t:ty) => {{
                let native = self.native.clone();
                let cap = self.rate as usize * 10;
                device.build_input_stream(
                    &config.config(),
                    move |data: &[$t], _: &cpal::InputCallbackInfo| {
                        let mut buf = native.lock();
                        buf.extend(data.chunks(channels).map(|f| f.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / f.len() as f32));
                        let extra = buf.len().saturating_sub(cap);
                        buf.drain(..extra);
                    },
                    on_error,
                    None,
                )
            }};
        }
        let stream = match config.sample_format() {
            SampleFormat::F32 => build!(f32),
            SampleFormat::I16 => build!(i16),
            SampleFormat::I32 => build!(i32),
            SampleFormat::U16 => build!(u16),
            other => return Err(anyhow!("Unsupported sample format {other:?}")),
        }
        .map_err(|e| anyhow!("Cannot open the device: {e}"))?;
        stream.play().map_err(|e| anyhow!("Cannot start the device: {e}"))?;
        self.device_name = name_of(&device);
        self.stream = Some(stream);
        Ok(())
    }

    fn close(&mut self) {
        self.stream = None;
        self.native.lock().clear();
    }

    /// Exactly one tick of 16 kHz audio, padded with silence if the device delivered less.
    fn take(&mut self) -> Vec<f32> {
        let want = self.rate as usize / 10;
        let mut buf = self.native.lock();
        // Never let one source drift more than a second behind the other.
        let extra = buf.len().saturating_sub(want * 10);
        buf.drain(..extra);
        let n = buf.len().min(want);
        let mut chunk: Vec<f32> = buf.drain(..n).collect();
        drop(buf);
        chunk.resize(want, 0.0);
        let mut out = resample(&chunk, self.rate, TARGET_RATE);
        out.resize(BLOCK, 0.0);
        out
    }

    /// The device failed, disappeared, or the system default moved (headphones plugged in).
    fn stale(&self) -> bool {
        self.stream.is_none()
            || self.failed.load(Ordering::Relaxed)
            || pick(self.source, self.wanted.as_deref()).map(|d| name_of(&d)).unwrap_or_default() != self.device_name
    }
}

/// A 16 kHz mono WAV written as the meeting goes. The header is refreshed regularly, so the file
/// still plays if the app is killed.
pub struct Wav {
    file: File,
    samples: u64,
    since_header: u64,
}

impl Wav {
    pub fn create(path: &Path) -> Result<Self> {
        let mut wav = Self { file: File::create(path)?, samples: 0, since_header: 0 };
        wav.header()?;
        Ok(wav)
    }

    fn header(&mut self) -> Result<()> {
        let bytes = (self.samples * 2).min(u32::MAX as u64 - 36) as u32;
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + bytes).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(TARGET_RATE.to_le_bytes());
        h.extend((TARGET_RATE * 2).to_le_bytes());
        h.extend(2u16.to_le_bytes());
        h.extend(16u16.to_le_bytes());
        h.extend(b"data");
        h.extend(bytes.to_le_bytes());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&h)?;
        self.file.seek(SeekFrom::End(0))?;
        self.since_header = 0;
        Ok(())
    }

    pub fn write(&mut self, samples: &[i16]) -> Result<()> {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.file.write_all(&bytes)?;
        self.samples += samples.len() as u64;
        self.since_header += samples.len() as u64;
        if self.since_header >= TARGET_RATE as u64 * 5 {
            self.header()?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        self.header()
    }
}

pub enum Event {
    Levels { mic: f32, system: f32 },
    Status { source: Source, ok: bool, message: String },
}

/// Where each source's audio goes while recording. Replaced on resume, dropped on pause.
#[derive(Default)]
pub struct Sinks {
    pub mic: Option<UnboundedSender<Vec<i16>>>,
    pub system: Option<UnboundedSender<Vec<i16>>>,
}

pub struct Capture {
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<()>>,
    sinks: Arc<Mutex<Sinks>>,
    paused: Arc<AtomicBool>,
    /// Samples of meeting time recorded so far (pauses excluded).
    recorded: Arc<AtomicU64>,
}

fn pcm(samples: &[f32]) -> Vec<i16> {
    samples.iter().map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).collect()
}

fn level(samples: &[f32]) -> f32 {
    ((samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt() * 6.0).min(1.0)
}

impl Capture {
    /// Starts capturing. Fails only if the microphone cannot be opened; system audio problems are
    /// reported as status events and retried.
    pub fn start(device: Option<String>, with_system: bool, mut wav: Option<Wav>, sinks: Sinks, on_event: impl Fn(Event) + Send + 'static) -> Result<Self> {
        let sinks = Arc::new(Mutex::new(sinks));
        let paused = Arc::new(AtomicBool::new(false));
        let recorded = Arc::new(AtomicU64::new(0));
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let (s, p, r) = (sinks.clone(), paused.clone(), recorded.clone());

        // cpal streams stay on the thread that made them.
        let thread = std::thread::spawn(move || {
            let mut inputs = vec![Input::new(Source::Mic, device)];
            if let Err(e) = inputs[0].open() {
                let _ = ready_tx.send(Err(format!("Cannot use the microphone: {e}. Check the microphone permission in your system's privacy settings.")));
                return;
            }
            on_event(Event::Status { source: Source::Mic, ok: true, message: inputs[0].device_name.clone() });
            if with_system {
                let mut system = Input::new(Source::System, None);
                match system.open() {
                    Ok(()) => on_event(Event::Status { source: Source::System, ok: true, message: system.device_name.clone() }),
                    Err(e) => on_event(Event::Status { source: Source::System, ok: false, message: e.to_string() }),
                }
                inputs.push(system);
            }
            let _ = ready_tx.send(Ok(()));

            let mut clock = Instant::now();
            let mut ticks = 0u32;
            let mut was_paused = false;
            let mut stopping = false;
            while !stopping {
                // On stop, one last pass records what the lag was still holding back.
                stopping = !matches!(stop_rx.recv_timeout(TICK / 2), Err(mpsc::RecvTimeoutError::Timeout));
                if p.load(Ordering::Relaxed) {
                    if !was_paused {
                        // Release the devices so the OS shows that nothing is listening.
                        inputs.iter_mut().for_each(Input::close);
                        was_paused = true;
                    }
                    continue;
                }
                if was_paused {
                    was_paused = false;
                    inputs.iter_mut().for_each(|i| i.last_check = None);
                    clock = Instant::now();
                    ticks = 0;
                }
                for input in inputs.iter_mut().filter(|_| !stopping) {
                    if input.last_check.is_some_and(|t| t.elapsed() < DEVICE_CHECK) {
                        continue;
                    }
                    input.last_check = Some(Instant::now());
                    if !input.stale() {
                        continue;
                    }
                    let had = input.stream.is_some();
                    match input.open() {
                        Ok(()) => on_event(Event::Status { source: input.source, ok: true, message: input.device_name.clone() }),
                        Err(e) => {
                            if had {
                                on_event(Event::Status { source: input.source, ok: false, message: format!("Lost the device ({e}). Retrying.") });
                            }
                        }
                    }
                }
                while clock.elapsed() >= TICK * (ticks + 1) + if stopping { Duration::ZERO } else { LAG } {
                    ticks += 1;
                    let chunks: Vec<(Source, Vec<f32>)> = inputs.iter_mut().map(|i| (i.source, i.take())).collect();
                    let mut mix = vec![0.0f32; BLOCK];
                    let (mut mic_level, mut system_level) = (0.0, 0.0);
                    let sinks = s.lock();
                    for (source, chunk) in &chunks {
                        mix.iter_mut().zip(chunk).for_each(|(m, c)| *m += c);
                        let (sink, meter) = match source {
                            Source::Mic => (&sinks.mic, &mut mic_level),
                            Source::System => (&sinks.system, &mut system_level),
                        };
                        *meter = level(chunk);
                        if let Some(tx) = sink {
                            let _ = tx.send(pcm(chunk));
                        }
                    }
                    drop(sinks);
                    if let Some(w) = wav.as_mut() {
                        if let Err(e) = w.write(&pcm(&mix)) {
                            on_event(Event::Status { source: Source::Mic, ok: false, message: format!("Audio could not be saved: {e}") });
                            wav = None;
                        }
                    }
                    r.fetch_add(BLOCK as u64, Ordering::Relaxed);
                    on_event(Event::Levels { mic: mic_level, system: system_level });
                }
            }
            if let Some(w) = wav {
                if let Err(e) = w.finish() {
                    eprintln!("finish recording: {e}");
                }
            }
        });
        match ready_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(())) => Ok(Self { stop: stop_tx, thread: Some(thread), sinks, paused, recorded }),
            Ok(Err(e)) => Err(anyhow!(e)),
            Err(_) => Err(anyhow!("The audio devices did not start in time.")),
        }
    }

    pub fn elapsed_ms(&self) -> i64 {
        (self.recorded.load(Ordering::Relaxed) * 1000 / TARGET_RATE as u64) as i64
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Stops feeding audio and closes the sinks, so transcription can finalise.
    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
        *self.sinks.lock() = Sinks::default();
    }

    pub fn resume(&self, sinks: Sinks) {
        *self.sinks.lock() = sinks;
        self.paused.store(false, Ordering::Relaxed);
    }

    /// Stops capture, closes the sinks and finishes the recording file.
    pub fn stop(mut self) -> i64 {
        let _ = self.stop.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        *self.sinks.lock() = Sinks::default();
        self.elapsed_ms()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_matches_the_audio_written() {
        let path = std::env::temp_dir().join(format!("voxflow-wav-{}.wav", std::process::id()));
        let mut w = Wav::create(&path).unwrap();
        w.write(&[1, 2, 3]).unwrap();
        w.finish().unwrap();
        let b = std::fs::read(&path).unwrap();
        assert_eq!(b.len(), 50);
        assert_eq!(u32::from_le_bytes(b[40..44].try_into().unwrap()), 6);
        let _ = std::fs::remove_file(path);
    }

    /// Records both sources for 4 s on this machine: `cargo test live_capture -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_capture() {
        let (mic_tx, mut mic_rx) = tokio::sync::mpsc::unbounded_channel();
        let (sys_tx, mut sys_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<i16>>();
        let c = Capture::start(None, true, None, Sinks { mic: Some(mic_tx), system: Some(sys_tx) }, |e| {
            if let Event::Status { source, ok, message } = e {
                println!("{source:?} ok={ok} {message}");
            }
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(4));
        let ms = c.stop();
        let drain = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<i16>>| {
            let mut all = vec![];
            while let Ok(c) = rx.try_recv() {
                all.extend(c);
            }
            all
        };
        let (mic, sys) = (drain(&mut mic_rx), drain(&mut sys_rx));
        println!("recorded={ms}ms mic={} system={} system_peak={}", mic.len(), sys.len(), sys.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0));
        assert_eq!(mic.len(), sys.len(), "both sources share one clock");
        assert!((3500..=4200).contains(&ms), "{ms}");
    }
}
