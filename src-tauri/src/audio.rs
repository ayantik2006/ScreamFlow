//! Microphone capture (cpal) and conversion to 16 kHz mono PCM for Amazon Transcribe.
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat};
use parking_lot::Mutex;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

pub const TARGET_RATE: u32 = 16_000;
/// Hard cap so a stuck toggle can't grow memory without bound.
const MAX_SECONDS: usize = 600;

#[allow(deprecated)] // `name()` matches the device names already stored in settings.
pub fn list_devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub struct Recorder {
    stop: Sender<()>,
    handle: Option<JoinHandle<()>>,
    buf: Arc<Mutex<Vec<f32>>>,
    rate: u32,
}

impl Recorder {
    /// Starts capture on a dedicated thread (cpal streams are !Send). Returns once the
    /// stream is actually running, so device/permission errors surface to the caller.
    #[allow(deprecated)]
    pub fn start(device: Option<&str>, on_audio: impl Fn(&[f32]) + Send + 'static) -> Result<Self> {
        let host = cpal::default_host();
        let dev = match device {
            Some(n) => host
                .input_devices()?
                .find(|d| d.name().map(|x| x == n).unwrap_or(false))
                .or_else(|| host.default_input_device()),
            None => host.default_input_device(),
        }
        .ok_or_else(|| anyhow!("No microphone found. Connect one or check the microphone permission in your system's privacy settings."))?;
        let cfg = dev.default_input_config().map_err(|e| anyhow!("Cannot open microphone: {e}"))?;
        let rate = cfg.sample_rate();
        let channels = cfg.channels() as usize;
        let fmt = cfg.sample_format();
        let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 30)));
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let b = buf.clone();
        let cap = rate as usize * MAX_SECONDS;

        let handle = std::thread::spawn(move || {
            let push = move |mono: Vec<f32>| {
                if !mono.is_empty() {
                    on_audio(&mono);
                }
                let mut g = b.lock();
                if g.len() < cap {
                    g.extend(mono);
                }
            };
            let err_fn = |e| eprintln!("audio stream error: {e}");
            let cfg = cfg.config();
            let stream = match fmt {
                SampleFormat::F32 => {
                    dev.build_input_stream(&cfg, move |d: &[f32], _| push(downmix(d, channels, |s| s)), err_fn, None)
                }
                SampleFormat::I16 => dev.build_input_stream(
                    &cfg,
                    move |d: &[i16], _| push(downmix(d, channels, |s| s.to_sample::<f32>())),
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => dev.build_input_stream(
                    &cfg,
                    move |d: &[u16], _| push(downmix(d, channels, |s| s.to_sample::<f32>())),
                    err_fn,
                    None,
                ),
                other => {
                    let _ = ready_tx.send(Err(format!("Unsupported sample format {other:?}")));
                    return;
                }
            };
            match stream.map_err(|e| e.to_string()).and_then(|s| s.play().map(|_| s).map_err(|e| e.to_string())) {
                Ok(s) => {
                    let _ = ready_tx.send(Ok(()));
                    let _ = stop_rx.recv();
                    drop(s);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("Cannot start microphone: {e}")));
                }
            }
        });
        match ready_rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self { stop: stop_tx, handle: Some(handle), buf, rate }),
            Ok(Err(e)) => Err(anyhow!(e)),
            Err(_) => Err(anyhow!("Microphone did not start within 5 s")),
        }
    }

    /// Sample rate of the audio handed to `on_audio`.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Stops capture and returns 16 kHz mono samples.
    pub fn finish(mut self) -> Vec<f32> {
        let _ = self.stop.send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let raw = std::mem::take(&mut *self.buf.lock());
        resample(&raw, self.rate, TARGET_RATE)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

fn downmix<T: Copy>(data: &[T], ch: usize, conv: impl Fn(T) -> f32) -> Vec<f32> {
    data.chunks(ch.max(1)).map(|f| f.iter().map(|&s| conv(s)).sum::<f32>() / f.len() as f32).collect()
}

/// Box-filter decimation (cheap anti-aliasing); adequate for speech at 16 kHz.
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let n = (x.len() as f64 / ratio) as usize;
    let half = (ratio / 2.0).max(0.5);
    (0..n)
        .map(|i| {
            let c = i as f64 * ratio;
            let lo = (c - half).floor().max(0.0) as usize;
            let hi = ((c + half).ceil() as usize).min(x.len() - 1);
            let s: f32 = x[lo..=hi].iter().sum();
            s / (hi - lo + 1) as f32
        })
        .collect()
}

/// 16-bit little-endian PCM.
pub fn encode_pcm(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    /// Records 2 s from the default microphone (nothing is saved or sent): `cargo test live_dictation_recorder -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_dictation_recorder() {
        let chunks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = chunks.clone();
        let rec = super::Recorder::start(None, move |_| {
            seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        })
        .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let rate = rec.rate();
        let samples = rec.finish();
        println!("rate={rate} samples={} chunks={}", samples.len(), chunks.load(std::sync::atomic::Ordering::Relaxed));
        assert!((28_000..36_000).contains(&samples.len()), "{}", samples.len());
    }

    use super::*;

    #[test]
    fn pcm_is_16_bit_little_endian() {
        assert_eq!(encode_pcm(&[0.0, 1.0, -2.0]), [0, 0, 0xff, 0x7f, 0x01, 0x80]);
    }

    #[test]
    fn resample_48k_to_16k_length() {
        let y = resample(&vec![0.1f32; 48000], 48000, 16000);
        assert!((y.len() as i64 - 16000).abs() <= 1);
    }
}
