# Audio pipeline

Wispr: all details **unknown** (not inspected). Public advice only: the built-in mic works well; Bluetooth earbuds may miss speech starts.

ScreamFlow design (`src-tauri/src/audio.rs`; WAV encoding, resampling and chunking are unit-tested):
1. Hotkey press starts `Recorder`, which opens the chosen cpal input device on a dedicated thread. Start returns only once the stream is playing, so missing-mic or permission errors surface immediately.
2. Samples are down-mixed to mono f32 in the callback; RMS level is emitted for the overlay. The buffer is capped at 10 minutes.
3. On stop: box-filter decimation to 16 kHz mono, 16-bit WAV. Clips under 0.3 s are dropped without a network call.
4. Audio longer than 28 s is split at the quietest 200 ms window in the last 3 s (the REST limit is 30 s).
5. Audio stays in memory and is never written to disk (optional audio retention is not implemented).

Known gaps: hot-unplug of the mic mid-recording is only logged; Bluetooth start-clipping is not mitigated.
