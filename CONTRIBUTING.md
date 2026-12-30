# Contributing

- Run `cargo test` in `src-tauri` and `pnpm exec tsc --noEmit` before sending changes.
- All AI calls go through `src-tauri/src/transcribe.rs` (speech-to-text) or `src-tauri/src/bedrock.rs` (text). Do not add another AI provider or a silent fallback.
- Never log audio or transcripts; never commit keys (`.env` is ignored).
- Keep pure logic in `text.rs`/`audio.rs` with unit tests; keep Win32 code in `insert.rs`.
- Update `docs/implementation-progress.md` when you verify something or find a limitation.
