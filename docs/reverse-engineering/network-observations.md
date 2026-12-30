# Network observations

Wispr desktop traffic: **not captured** (app not installed).

Observed on wisprflow.ai via REA: a service worker served from `ss.wisprflow.ai` and 41 scripts. This is website infrastructure, not the dictation protocol.

ScreamFlow's network surface (api.sarvam.ai only):
- `POST /speech-to-text` and `POST /v1/chat/completions` over HTTPS from the Rust process. The API key never reaches the frontend, and the CSP allows no frontend network access beyond IPC.
- Only timing and counts are printed to stdout; transcripts and audio are not logged.
