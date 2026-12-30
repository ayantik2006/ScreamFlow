# ScreamFlow

System-wide voice dictation for Windows, using Amazon Transcribe for speech-to-text and Anthropic Claude on AWS Bedrock for cleanup and voice editing. Hold a hotkey, speak, release, and the text appears in whatever app has focus.

> **Status:** code complete for the core flow and unit-tested, but **not yet fully verified end-to-end against live APIs or in real target apps**. See [docs/implementation-progress.md](docs/implementation-progress.md) for exactly what is and isn't verified.

**Meetings** records calls, transcribes them live with speaker labels, and writes summaries, decisions and action items: see [docs/meetings.md](docs/meetings.md).

A macOS build (14.6+) is published on the releases page but has not been tested on a Mac yet: see [docs/macos.md](docs/macos.md). The sections below describe Windows.

## Privacy
Audio (16 kHz PCM) is streamed to Amazon Transcribe while you speak. Transcript text (and selected text, for voice editing) is sent to Claude on AWS Bedrock. Both use your chosen AWS region, and nothing else is contacted. Your AWS keys live in Windows Credential Manager, accessed only by the Rust backend. History and meetings are stored locally in SQLite (`%APPDATA%\dev.voxflow.app\voxflow.db`). Audio is written to disk only if you choose to save a meeting recording. A meeting streams audio for as long as it records.

## Setup
Requirements: Windows 10/11, Node 22+, pnpm, Rust (stable, MSVC target), VS Build Tools with the C++ workload, WebView2 (included in Windows 11).

```powershell
pnpm install
pnpm tauri dev        # run in development
pnpm tauri build      # NSIS installer in src-tauri/target/release/bundle
```

Then open **Settings**, add your AWS access key ID, secret access key and region under **AWS**, press **Test**, and dictate with `Ctrl+Alt+Space`. The IAM user needs `transcribe:StartStreamTranscription` and `bedrock:InvokeModel`.

## Usage
- Hold the shortcut to talk, release to insert (or switch to toggle mode in Settings). `Esc` cancels while recording.
- Writing cleanup (Claude): grammar, spelling, punctuation, filler words, self-corrections ("Tuesday, no wait, Wednesday", "scratch that"), sentence restructuring, spoken commands ("new line", "bullet point") and formatting suited to the app.
- With cleanup off or unavailable, only "um"/"uh" style hesitations are removed (English and Hindi); punctuation then comes from Amazon Transcribe.
- If the target app blocks input injection (for example it runs as administrator), the text is left on your clipboard and the overlay says so.
- Vocabulary tab: terms are passed to Claude so it keeps their spelling (they do not bias speech recognition); replacements are applied to the transcript; snippets expand a spoken phrase without any AI call.

## Tests
```powershell
cd src-tauri; cargo test      # audio, text logic, SQLite, Bedrock client (stub server)
pnpm exec tsc --noEmit        # frontend typecheck
```
Manual checks: [docs/testing/manual-test-plan.md](docs/testing/manual-test-plan.md).

## Docs
[ARCHITECTURE.md](ARCHITECTURE.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [docs/environment-discovery.md](docs/environment-discovery.md) · [docs/reverse-engineering/](docs/reverse-engineering/)
