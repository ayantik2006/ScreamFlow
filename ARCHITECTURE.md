# Architecture

Tauri 2 app: a Rust core does everything sensitive; the React UI only calls typed commands.

```
hotkey (global-shortcut plugin, Pressed/Released)
   -> pipeline::start   audio::Recorder (cpal thread) + overlay window
   -> pipeline::stop    16 kHz mono WAV, chunk <= 28 s
        -> transcribe::Session     Amazon Transcribe streaming, fed while you speak
        -> text::match_snippet | text::apply_dictionary
        -> bedrock::chat        POST /model/{id}/invoke, SigV4-signed (optional)
        -> insert::insert       clipboard + Ctrl+V (or Unicode typing), clipboard-only fallback
        -> db::add_history
```

| Module | Role |
|---|---|
| `audio.rs` | capture, resample, WAV, chunking |
| `transcribe.rs` | speech-to-text with Amazon Transcribe streaming |
| `bedrock.rs` | Claude on AWS Bedrock: cleanup and voice editing, AWS key storage, retries/timeouts |
| `text.rs` | pure logic: dictionary, snippets, cleanup prompt, output guard |
| `insert.rs` | foreground app detection, SendInput, clipboard |
| `db.rs` | SQLite: settings, history, dictionary, snippets, usage |
| `pipeline.rs` | state machine Idle/Recording/Processing, overlay and events |
| `lib.rs` | commands, shortcut registration, tray |

Decisions
- **REST, not WebSocket:** the realtime docs were inconsistent and unverifiable without a key; hold-to-talk inserts once, so partials add little. Long audio is chunked.
- **Failure is visible:** if cleanup fails or looks wrong (empty/runaway), the raw transcript is inserted and the overlay says why. There is no fallback to any other provider.
- **Auto-detect** covers English (India) and Hindi only; other languages must be selected. Urdu and Assamese are not available in Transcribe streaming.
- Win32 only; other OSes need a new `insert.rs`.
