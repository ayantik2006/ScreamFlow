# Implementation plan

Stack: Tauri 2 with a Rust core (cpal, rusqlite, reqwest, keyring, arboard, windows) and a React/TypeScript UI. Chosen for low idle memory, a native global hotkey that reports key release (hold-to-talk), and keeping the API key in Rust.

Status is tracked in /docs/implementation-progress.md.

Next steps once a Sarvam key exists: live end-to-end test, WER and latency benchmark, realtime WebSocket prototype, installer smoke test, manual insertion matrix.
