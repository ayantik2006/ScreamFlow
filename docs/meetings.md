# Meetings

Records a call or conversation, transcribes it live, and turns it into a searchable report.

## How it fits the existing app
ScreamFlow is a Tauri 2 app: a Rust backend (audio, AWS, SQLite) and a React UI. Voice typing lives in `pipeline.rs`. Meetings is a separate module and shares only the microphone, the AWS keys, the Bedrock client, the database file and the UI components.

| File | Role |
|---|---|
| `src-tauri/src/meeting/capture.rs` | Microphone and system audio on one clock, device recovery, optional WAV |
| `src-tauri/src/meeting/stt.rs` | `SttProvider` trait and the Amazon Transcribe implementation with reconnect |
| `src-tauri/src/meeting/store.rs` | Tables and full-text search |
| `src-tauri/src/meeting/ai.rs` | Report and Ask AI prompts, report validation |
| `src-tauri/src/meeting/mod.rs` | Recording lifecycle and UI commands |
| `src/meetings/` | Dashboard, recording screen, detail page |

System audio is the default output device opened for input: WASAPI loopback on Windows, a Core Audio tap on macOS 14.6+.

## Data
`meetings`, `segments`, `speakers`, `meeting_notes`, `action_items`, `meeting_chat`, plus the `meeting_fts` search index, in the existing `voxflow.db`. Saved recordings are in `meetings/<id>.wav` next to it.

## Behaviour worth knowing
- Recording needs a consent tick, and shows a red badge on screen for as long as it runs.
- Times are positions in the recorded audio, so pauses are not counted.
- If a microphone line repeats what the system audio said at the same moment, it is dropped. Headphones still give the best result.
- Speaker labels only separate voices. Names are whatever you type. Labels are less reliable after a pause, resume or reconnect, because the transcription engine starts numbering again.
- After a network drop, untranscribed audio (up to 5 minutes) is sent again.
- A recording cut off by a crash or shutdown is kept and marked "Interrupted".
- The report drops any deadline or assignee that does not appear in the transcript or notes. It can still be wrong; check the timestamps.

## Costs
Two transcription streams run when system audio is on (microphone and system), so Amazon Transcribe bills about twice the meeting length. Each report and question is a Bedrock request containing the whole transcript.

## Limits
- Auto-detect covers Indian English and Hindi, and can write an English word in Hindi script. Choose a language if the meeting uses one.
- No calendar integration, so there is no list of upcoming meetings.
- Search is keyword search, not semantic.
- Live test on real services: `MEETING_WAV=<16 kHz mono wav> cargo test live_meeting -- --ignored --nocapture`.
