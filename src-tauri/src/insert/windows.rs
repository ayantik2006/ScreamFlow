//! Windows keyboard injection and foreground-app lookup.
use anyhow::{anyhow, Result};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};

/// Lower-cased executable name and title of the foreground window, e.g.
/// ("chrome.exe", "Inbox - Gmail - Google Chrome"). Either part is "" when unavailable.
pub fn foreground_window() -> (String, String) {
    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        if hwnd.0.is_null() {
            return (String::new(), String::new());
        }
        let mut tbuf = [0u16; 512];
        let tn = GetWindowTextW(hwnd, &mut tbuf).max(0) as usize;
        let title = String::from_utf16_lossy(&tbuf[..tn.min(tbuf.len())]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (String::new(), title) };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return (String::new(), title);
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        (path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase(), title)
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn unicode(unit: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<()> {
    let n = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if n as usize != inputs.len() {
        // Typically means the target window is elevated (UIPI) or input is blocked.
        return Err(anyhow!("Windows blocked input injection ({n}/{} events). The target app may be running as administrator.", inputs.len()));
    }
    Ok(())
}

/// A held-down hotkey modifier would turn Ctrl+V into Ctrl+Alt+V, so wait for release.
pub fn wait_modifiers_released() {
    for _ in 0..40 {
        let down = |vk: VIRTUAL_KEY| unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };
        if !(down(VK_MENU) || down(VK_SHIFT) || down(VK_LWIN) || down(VK_RWIN) || down(VK_CONTROL)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Nothing to ask for: Windows needs no permission to send input.
pub fn request_permissions() {}

pub fn send_paste() -> Result<()> {
    send(&[key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)])
}

pub fn send_copy() -> Result<()> {
    send(&[key(VK_CONTROL, false), key(VK_C, false), key(VK_C, true), key(VK_CONTROL, true)])
}

pub fn type_text(text: &str) -> Result<()> {
    let mut ev = vec![];
    for u in text.encode_utf16() {
        match u {
            // Shift+Enter breaks the line without sending the message in chat apps.
            0x0A => ev.extend([key(VK_SHIFT, false), key(VK_RETURN, false), key(VK_RETURN, true), key(VK_SHIFT, true)]),
            0x0D => {}
            _ => ev.extend([unicode(u, false), unicode(u, true)]),
        }
    }
    send(&ev)
}
