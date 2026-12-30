# Unknowns and assumptions

**Unknown (not inspected):** Wispr's framework, hotkey defaults, audio format, STT vendor, streaming vs batch, insertion mechanism, update and auth flow, storage, latency, CPU and RAM.

**Assumptions in ScreamFlow:** Windows 10/11 only; the user supplies a Sarvam key; REST chunking is acceptable instead of streaming; paste insertion is the best default; Hindi/English accuracy depends on Saaras and is unmeasured.

**Documentation conflicts in Sarvam's docs:** the realtime WebSocket page and the legacy streaming page differ in message shapes; the Saaras model page says `keyterms` is REST/Batch only while the realtime page lists it for v4.
