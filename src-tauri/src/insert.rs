//! System-wide text insertion: clipboard + paste with restore, or Unicode typing.
//! The keyboard and window calls differ per OS and live in `insert/`.
use anyhow::{anyhow, Result};
use std::time::Duration;

#[cfg_attr(windows, path = "insert/windows.rs")]
#[cfg_attr(target_os = "macos", path = "insert/macos.rs")]
mod sys;
pub use sys::{foreground_window, request_permissions};
use sys::{send_copy, send_paste, type_text, wait_modifiers_released};

/// The paste shortcut as the user knows it.
pub const PASTE_KEYS: &str = if cfg!(target_os = "macos") { "Cmd+V" } else { "Ctrl+V" };

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Inserted,
    /// Text left on the clipboard because injection failed.
    ClipboardOnly(String),
}

pub fn insert(text: &str, method: &str) -> Result<Outcome> {
    wait_modifiers_released();
    if method == "type" {
        return match type_text(text) {
            Ok(()) => Ok(Outcome::Inserted),
            Err(e) => {
                copy_only(text)?;
                Ok(Outcome::ClipboardOnly(e.to_string()))
            }
        };
    }
    let mut cb = arboard::Clipboard::new().map_err(|e| anyhow!("Clipboard unavailable: {e}"))?;
    let previous = cb.get_text().ok();
    cb.set_text(text.to_string()).map_err(|e| anyhow!("Could not write clipboard: {e}"))?;
    std::thread::sleep(Duration::from_millis(30));
    let sent = send_paste();
    match sent {
        Ok(()) => {
            // Give the target app time to read the clipboard before restoring it.
            std::thread::sleep(Duration::from_millis(250));
            if let Some(p) = previous {
                let _ = cb.set_text(p);
            }
            Ok(Outcome::Inserted)
        }
        Err(e) => Ok(Outcome::ClipboardOnly(e.to_string())),
    }
}

/// Reads the text currently selected in the focused app by sending the copy shortcut, then restores the clipboard.
///
/// A unique sentinel is placed on the clipboard first: if it is still there after the copy, nothing was
/// selected. (Comparing against the previous clipboard would misfire when the selection equals it.)
/// Returns Ok(None) when there is no selection or the app blocks input injection, so callers fall back
/// to plain dictation. Blocking; call from `spawn_blocking`.
pub fn capture_selection() -> Result<Option<String>> {
    wait_modifiers_released();
    let mut cb = arboard::Clipboard::new().map_err(|e| anyhow!("Clipboard unavailable: {e}"))?;
    let previous = cb.get_text().ok();
    let sentinel = format!("voxflow-probe-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    cb.set_text(sentinel.clone()).map_err(|e| anyhow!("Could not write clipboard: {e}"))?;
    std::thread::sleep(Duration::from_millis(20));

    let mut selected = None;
    if send_copy().is_ok() {
        // Apps fill the clipboard asynchronously; slow ones (Word, browsers) can take a few hundred ms.
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(20));
            match cb.get_text() {
                Ok(t) if t != sentinel => {
                    selected = Some(t);
                    break;
                }
                _ => {}
            }
        }
    }

    match previous {
        Some(p) => {
            let _ = cb.set_text(p);
        }
        None => {
            let _ = cb.clear();
        }
    }
    Ok(selected.filter(|t| !t.trim().is_empty()))
}

fn copy_only(text: &str) -> Result<()> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text.to_string()))
        .map_err(|e| anyhow!("Clipboard unavailable: {e}"))
}

pub fn copy_to_clipboard(text: &str) -> Result<()> {
    copy_only(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an interactive desktop with text selected in the focused app, and prints the result:
    /// `cargo test live_capture -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_capture_selection() {
        std::thread::sleep(Duration::from_secs(3));
        let (exe, _) = foreground_window();
        let sel = capture_selection().unwrap();
        println!("foreground={exe:?} selection={sel:?}");
        assert!(sel.is_some());
    }
}
