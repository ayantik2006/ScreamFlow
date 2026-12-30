# Feature inventory

"V" = public marketing claim only, "U" = unknown. Last column is ScreamFlow's state in code today (not yet tested end-to-end; see implementation-progress.md).

| Feature | Wispr (evidence) | ScreamFlow |
|---|---|---|
| Global hotkey, hold-to-talk | Not stated on site (U) | Implemented: Ctrl+Alt+Space default, configurable |
| Toggle mode | U | Implemented |
| Cancel recording | U | Implemented: Esc while recording |
| Recording overlay | "Flow bar" exists (V) | Implemented: bottom-centre pill with level bars |
| Mic selection | V (mic advice) | Implemented |
| Speech-to-text | Unknown vendor | Sarvam Saaras REST (saaras:v4), chunked at 28 s |
| Streaming partials | U | Not implemented (see transcription-pipeline.md) |
| Filler removal, punctuation, lists | V | Implemented via Sarvam LLM, can be disabled |
| Tone per app | V | Implemented: per-process tone map |
| Personal dictionary | V | Implemented: keyterms + replacement |
| Snippets | V | Implemented: exact-phrase trigger |
| History: search, edit, delete | U | Implemented |
| Usage metering | Word limit on free tier (V) | Implemented: requests, audio seconds, tokens |
| Languages | 100+ (V) | 14 Indian languages + auto-detect, via Saaras |
| Text insertion | "Types at cursor" (V) | Clipboard paste with restore; Unicode typing option; clipboard-only fallback |
| Mobile, notetaker, teams, SSO | V | Out of scope |
