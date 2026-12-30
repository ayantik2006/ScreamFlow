# Implementation progress

Updated 2026-11-01. Honest status: the app builds, installs, launches and runs the hotkey, recording and overlay path. The app was renamed from VoxFlow to ScreamFlow (display name only; the internal identifier `dev.voxflow.app`, credential-store name and database filename are unchanged so existing keys and history carry over).

**Live use (evidence, not run by me):** the History tab on the user's machine contains real dictations from `code.exe` and `chrome.exe` marked as AI-cleaned, including Hindi-English mixed speech, with 8 dictations and 150 words in the usage counters at the time. So live Saaras transcription and Sarvam LLM cleanup have worked with the user's own key. I did not run a live dictation myself, and no quality, latency or accuracy measurements exist.

## Verified (with evidence)
| Item | How |
|---|---|
| Rust core compiles; 17 unit tests pass | `cargo test`: audio (WAV, resample, chunking), text (dictionary, snippets, guard, prompt), SQLite (settings, history search/edit/delete, dictionary), Sarvam client against a local stub server (success, 503 retry then success, 403 not retried with clear message, chat parsing) |
| Frontend typechecks and builds | `tsc --noEmit`, `vite build` |
| App launches in dev, window "ScreamFlow" renders all settings | `pnpm tauri dev`, screenshot; ~36 MB working set right after launch |
| Global shortcut works end to end up to the network call | Simulated Ctrl+Alt+Space (hold 1.2 s, release) while WhatsApp was focused: mic opened, overlay "Listeningâ€¦" appeared without taking focus from the target app; on release, overlay showed "No Sarvam API key set. Open Settings and paste your key." |
| REA installed and used | REA 6.8.0 at `tools/rea`; `analyze-web-bundle` run against wisprflow.ai (evidence JSON saved) |

| Release build and installer | `pnpm tauri build` produced `src-tauri/target/release/bundle/nsis/ScreamFlow_0.1.0_x64-setup.exe` (2.84 MB, unsigned). First attempt failed on a dropped NSIS tooling download; the retry succeeded. |
| Installer installs and app runs | Silent per-user install (then named VoxFlow, to `%LOCALAPPDATA%\VoxFlow`), Start Menu shortcut created, installed exe launched and stayed responsive; host process ~27 MB working set after 5 s (WebView2 runs in 9 separate child processes not counted in that figure). Hotkey was **not** re-tested on the installed build. |

## Not verified / not done
- Cleanup quality, keyterms effect, Hindi/code-mix accuracy: no measurements (works, quality not scored).
- Systematic insertion matrix (Notepad, browsers, VS Code, terminal, chat apps, elevated app, clipboard restore): not run; see docs/testing/manual-test-plan.md. History shows VS Code and Chrome in use.
- Settings/history persistence across restart: covered by unit tests only; DB file was created at `%APPDATA%\dev.voxflow.app\voxflow.db`, no restart test run.
- Installer is unsigned (SmartScreen will warn), has no auto-updater, and was tested only on this machine.
- Benchmarks: none run (docs/benchmarks/README.md).
- Wispr Flow desktop reverse engineering: app not installed, so architecture, latency and insertion internals are unknown (docs/reverse-engineering/). REA is not registered as an MCP server in Claude Code; the CLI was used directly. Node 22.18 is below REA's supported range (`rea doctor` flags it).
- Not implemented: realtime WebSocket streaming, Mayura translation / transliteration service, Bulbul speech output, audio retention, secure-field detection, other OSes, tests for the React UI.
- `SarvamTranslationService` and `SarvamSpeechService` from the brief do not exist yet.

## Next steps
1. Supply a Sarvam key (Settings > paste > Test), then run the manual plan and fill the benchmark table.
2. `pnpm tauri build` and smoke-test the installer.
3. Prototype realtime streaming once the wire format can be checked against a live key.


## App-aware writing (context)

- `src-tauri/src/context.rs` classifies the foreground window at record start from the process name and, for browsers, the tab title (chat, email, social, AI prompt, document, code editor with file extension, terminal). Native apps and web apps (WhatsApp Web, Gmail, LinkedIn, ...) are both covered by name tables.
- The LLM receives only the derived kind, product name and file extension, never the window title (titles can contain email subjects or chat names). Setting `use_context` (default on) turns this off.
- Tone precedence: per-app rule, then the context default (chat casual, email and LinkedIn professional) only while the global tone is "Keep my tone", then the global tone.
- Verified: 28 unit tests pass (11 new for context and tone) (classifier, tone precedence, prompt never contains the title) and one live check that the foreground window title is read on this machine.
- Not verified: end-to-end dictation into each app, and how much the prompt changes output quality (no evaluation was run). Limits: classification is per window, not per text field (it cannot tell a message box from a search box), and it depends on the tab title naming the site.
