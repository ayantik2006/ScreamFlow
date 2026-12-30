# Environment Discovery (Phase 0)

Date: 2026-11-01. Everything below was checked on this machine unless marked otherwise.

## Machine
| Item | Value |
|---|---|
| OS | Windows 11 Home SL 10.0.26100 |
| CPU / RAM | Intel i7-14650HX / ~15.7 GB |
| Project dir | `E:\WisprFlow clone` (was empty, not a git repo) |

## Toolchain
| Tool | Status |
|---|---|
| Node | 22.18.0 (REA wants >=22.23.4; REA 6.8.0 still runs, `rea doctor` flags it) |
| npm / pnpm | 11.7.0 / present |
| Python | 3.12.4 (Anaconda) |
| Rust | **Was missing.** Installed rustup stable via rustup-init: rustc 1.99.1 (winget installer failed with 0xC000013A, direct installer worked) |
| MSVC | VS Build Tools 2019, MSVC 14.29, Windows SDK 10.0.19041 (usable for Tauri; WebView2 ships with Win11) |
| git / winget | present / v1.29 |
| gh | missing (not needed) |
| `SARVAM_API_KEY` | **Not set. No live Sarvam call can be tested until the user supplies a key.** |

## REA (https://github.com/morluto/rea, npm `rea-agents`)
- Installed locally at `tools/rea` (rea-agents 6.8.0). Not installed globally; MCP registration for Claude Code was **not** done (`rea setup` edits user-level agent configs and needs a restart; CLI is used directly instead).
- `rea doctor`: unhealthy. Node below supported range; no native engines (Hopper, Ghidra, IDA, JADX, Kuna). Static JavaScript/Electron analysis and web-bundle analysis need none of them.
- Working capability, verified: `analyze-web-bundle` against headless Chrome over CDP. Evidence in `docs/reverse-engineering/evidence/wisprflow-web-bundle.json`.

## Target accessibility (Wispr Flow)
- Desktop app is **not installed** on this machine, so local inspection (process, Electron asar, network, latency, CPU/RAM) is **not possible**. Those findings are marked unknown rather than inferred.
- wisprflow.ai is a marketing site: REA captured 41 scripts and found 0 application routes. It reveals product claims only.
- No credentials, subscription bypass or private data were touched.

## Sarvam API facts (read from docs.sarvam.ai, 2026-11-01)
- Auth header: `api-subscription-key` (chat also accepts `Authorization: Bearer`).
- STT REST: `POST https://api.sarvam.ai/speech-to-text`, multipart (`file`, `model=saaras:v4`, `mode`, `keyterms` JSON array up to 50 terms/64 chars, v4 only). **30 s max per request.** Response: `request_id`, `transcript`, `language_code`.
- STT realtime WS: `/speech-to-text-realtime/ws`, model `saaras:v3-realtime` or `saaras:v4`; events `audio_input` (base64), `flush`, `end`; server `transcript.partial` / `transcript.final`, `session.end`; `keyterms` supported on v4. Docs are inconsistent between pages (the legacy streaming page differs); the exact wire format must be confirmed with a real key.
- Chat: `POST https://api.sarvam.ai/v1/chat/completions`, model `sarvam-105b` (128K ctx), `reasoning_effort: null` disables thinking (important for latency), `max_tokens` includes reasoning tokens.
- Other: Mayura (translation), Bulbul (TTS, optional).
- Note: the user's prompt said "Saaras v4"; docs confirm `saaras:v4` exists.

## Recommended architecture
Tauri 2 (Rust core) + React/TypeScript UI + SQLite (rusqlite). Rust owns audio capture (cpal), global shortcut, text insertion (clipboard + SendInput Ctrl+V, with SendInput unicode fallback), Sarvam HTTP/WS clients, and the API key (Windows Credential Manager via `keyring`), so the key never reaches the frontend bundle.

Rationale: low idle memory, native hooks needed for hold-to-talk, and a key-safe backend boundary without a separate server. Only Windows is targeted (the only OS available to test).

## Missing / risks
1. No Sarvam key → live transcription and LLM cleanup untestable until provided.
2. Wispr Flow desktop not installed → internals unverified.
3. Node older than REA's supported range.
4. No microphone/UI automation test harness yet; system-wide insertion tests are manual.
