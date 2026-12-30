# Manual test plan

Prerequisite: Sarvam key saved and **Test** succeeds. Mark each row with date and result; none are verified yet.

| # | Scenario | Expected | Result |
|---|---|---|---|
| 1 | Notepad, hold shortcut, say a sentence, release | Cleaned text inserted | - |
| 2 | Chrome text field and Gmail compose | Inserted | - |
| 3 | VS Code editor | Inserted | - |
| 4 | Windows Terminal (paste) | Inserted (terminal may warn on multi-line) | - |
| 5 | Slack/Discord/WhatsApp desktop | Inserted | - |
| 6 | Elevated app (admin Notepad) | Text on clipboard, overlay explains | - |
| 7 | Esc during recording | Nothing sent, overlay shows Cancelled | - |
| 8 | Release in under 0.3 s | "Too short", no request | - |
| 9 | Toggle mode | Press starts, press stops | - |
| 10 | Mic disabled in Windows privacy | Clear error in overlay | - |
| 11 | Wrong API key | "rejected the API key" | - |
| 12 | Network off | Network error after retries; no insertion | - |
| 13 | Hindi, Hindi-English mixed (codemix mode), Tamil | Native script / mixed as spoken | - |
| 14 | 60 s monologue | Chunked, joined, inserted | - |
| 15 | Cleanup off | Raw transcript inserted, no LLM request (check Usage) | - |
| 16 | Dictionary replacement and snippet | Applied; snippet makes no LLM call | - |
| 17 | Restart app | Settings, history, dictionary persist | - |
| 18 | Clipboard had text before dictation | Restored afterwards | - |
| 19 | Select a sentence in Notepad/Word, hold hotkey, say "make this shorter" | Selection replaced by shorter text; Ctrl+Z restores original | - |
| 20 | Select text, say "translate to Hindi" | Selection replaced by Hindi translation | - |
| 21 | Select text, say something that is not an edit ("hello how are you") | "Not an edit command", selection untouched | - |
| 22 | Select text, network off / bad key | Error shown, selection untouched | - |
| 23 | Nothing selected, dictate normally | Normal dictation (no edit); clipboard restored | - |
| 24 | Select text in VS Code or a terminal | Voice editing not attempted (normal dictation) | - |
| 25 | Voice editing off in Settings, select text, dictate | No Ctrl+C probe; text inserted over the selection as plain dictation | - |
| 26 | Select > 4000 characters | "too long to edit by voice" error, selection untouched | - |
