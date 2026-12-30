# Application architecture (Wispr Flow)

| Question | Finding | Class |
|---|---|---|
| Is the marketing site the app? | No. REA `analyze-web-bundle` captured 41 scripts from wisprflow.ai and found 0 application routes. Evidence: `evidence/wisprflow-web-bundle.json` | Verified |
| Desktop framework | Not inspected: app not installed | Unknown |
| Native deps, IPC, update, auth, local storage | Not inspected | Unknown |
| Audio processed in the cloud | Plausible given multilingual LLM cleanup and privacy/SOC 2 messaging | Hypothesis |

Method: REA 6.8.0 CLI driving headless Chrome over CDP. To go further, install Wispr Flow, then run `rea analyze-javascript-application` on its install directory (static, needs no native engine) and `rea capture-process` for runtime behaviour. Those were not attempted without an installed, authorized copy.

ScreamFlow's own architecture is in /ARCHITECTURE.md.
