# Text insertion

Wispr: the site says text is typed at the cursor in any app. Mechanism **unknown**.

ScreamFlow (`src-tauri/src/insert.rs`), Windows only:

| Method | How | Trade-off |
|---|---|---|
| paste (default) | Save clipboard text, set text, wait for hotkey modifiers to be released, SendInput Ctrl+V, wait 250 ms, restore clipboard | Fast, works in most editors, browsers and Electron apps. Only text clipboard content is restored (images and files are lost). |
| type | SendInput with `KEYEVENTF_UNICODE` per UTF-16 unit | Works where paste is blocked; slower for long text; some apps drop fast input |
| fallback | If SendInput injects fewer events than requested (e.g. target is elevated, UIPI), the text stays on the clipboard and the overlay says to press Ctrl+V | Explicit, never silent |

Not implemented: UI Automation insertion, secure/password-field detection (Windows offers no reliable cross-app signal), per-app method override. The overlay window is non-focusable and click-through so focus stays in the target app.

The manual verification matrix is in docs/testing/manual-test-plan.md; **no row has been verified yet**.
