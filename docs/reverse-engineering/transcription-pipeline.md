# Transcription pipeline

Wispr: **unknown**.

ScreamFlow, based on docs.sarvam.ai (read 2026-11-01):
- Chosen: `POST /speech-to-text` with `saaras:v4`, header `api-subscription-key`, form fields `file`, `model`, `mode`, optional `language_code`, and `keyterms` (JSON array, at most 50 terms of 64 chars, v4 only). Response fields: `transcript`, `language_code`.
- Retries: 3 attempts with backoff on network errors, 429 and 5xx. 401/403 and other 4xx fail immediately with a specific message. Covered by stub-server unit tests.
- Realtime WebSocket (`/speech-to-text-realtime/ws`, `transcript.partial` / `transcript.final`) exists, but the docs disagree between pages on the wire format and nothing could be verified without an API key. **Not implemented.** Dictation is "release key, text appears", so partials would not be shown anyway. Revisit once a key is available.
- Language: `unknown` omits `language_code` (auto-detect). `mode=codemix` returns English words in English and Indic words in native script, suited to Hindi-English speech.
- Accuracy and latency of Saaras are **not yet measured**.
