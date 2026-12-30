# ScreamFlow on macOS (internal builds)

The Mac build is free: ad-hoc signed and not notarized by Apple, so macOS warns on first launch.

**Status:** not yet run on a Mac. Treat the first build as a test build. Requires macOS 14.6 or later.

## Build
Macs build the app; Windows cannot. Either use GitHub Actions or a Mac.

**GitHub Actions:** push a version tag (`git tag v0.2.1 && git push origin v0.2.1`). The workflow builds `ScreamFlow_macOS.dmg` and publishes it as the latest release, which the website links to.

**On a Mac** (Node 22, pnpm, Rust, Xcode Command Line Tools):

```sh
pnpm install
pnpm tauri build      # .dmg in src-tauri/target/release/bundle/dmg
```

## Install
1. Open the `.dmg` and drag ScreamFlow to Applications.
2. Open it. macOS blocks it: go to **System Settings > Privacy & Security** and click **Open Anyway**.
3. Allow **Microphone**, **Accessibility** and (for meetings) **System Audio Recording** when asked (both under Privacy & Security), then quit and reopen ScreamFlow.
4. In ScreamFlow's Settings, add the AWS keys and press **Test**. If macOS asks about Keychain access, choose **Always Allow**.
5. Hold `Ctrl+Shift+Space` and speak.

After installing a new version, Accessibility may look enabled but not work. Remove ScreamFlow from that list with the minus button and add it again.

## Test on the first build
- [ ] Dictate into Notes, a browser, Slack and VS Code
- [ ] Previous clipboard contents are restored after insertion
- [ ] The floating indicator appears without taking focus, including over a full-screen app
- [ ] Select text and give a voice edit ("make this shorter")
- [ ] "Type characters" insert method, with a "new paragraph" in the dictation
- [ ] Tone adapts in Mail and Slack
- [ ] Record a meeting on a call: both meters move and both sides are transcribed
- [ ] Esc cancels; closing the window and clicking the Dock icon brings it back
