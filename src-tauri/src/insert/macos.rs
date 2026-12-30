//! macOS keyboard injection and foreground-app lookup.
//! Posting key events and reading window titles both need the Accessibility permission.
use accessibility_sys::{kAXFocusedWindowAttribute, kAXTitleAttribute, kAXTrustedCheckOptionPrompt, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElementCopyAttributeValue, AXUIElementCreateApplication, AXUIElementRef};
use anyhow::{anyhow, Result};
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use objc2_app_kit::NSWorkspace;
use std::time::Duration;

const KEY_C: CGKeyCode = 8;
const KEY_V: CGKeyCode = 9;
const KEY_RETURN: CGKeyCode = 36;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

/// Shows the system dialog that sends the user to Privacy & Security > Accessibility.
pub fn request_permissions() {
    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::true_value().as_CFType())]);
        AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef());
    }
}

/// macOS silently discards events from untrusted apps, so check first and report it.
fn ensure_trusted() -> Result<()> {
    if unsafe { AXIsProcessTrusted() } {
        return Ok(());
    }
    Err(anyhow!("Allow ScreamFlow in System Settings > Privacy & Security > Accessibility"))
}

/// An attribute of an accessibility element, or None when the app does not expose it.
unsafe fn attribute(element: AXUIElementRef, name: &str) -> Option<CFType> {
    let name = CFString::new(name);
    let mut value = std::ptr::null();
    let status = AXUIElementCopyAttributeValue(element, name.as_concrete_TypeRef(), &mut value);
    (status == 0 && !value.is_null()).then(|| CFType::wrap_under_create_rule(value))
}

/// Lower-cased app name and focused window title, e.g. ("google chrome", "Inbox - Gmail").
pub fn foreground_window() -> (String, String) {
    let Some(app) = (unsafe { NSWorkspace::sharedWorkspace().frontmostApplication() }) else {
        return (String::new(), String::new());
    };
    let name = unsafe { app.localizedName() }.map(|n| n.to_string()).unwrap_or_default();
    // Some apps prefix their name with an invisible left-to-right mark (WhatsApp does).
    let name = name.trim_start_matches('\u{200e}').to_lowercase();
    let title = unsafe {
        let element = AXUIElementCreateApplication(app.processIdentifier());
        if element.is_null() {
            None
        } else {
            let _owner = CFType::wrap_under_create_rule(element as _);
            attribute(element, kAXFocusedWindowAttribute)
                .and_then(|w| attribute(w.as_CFTypeRef() as AXUIElementRef, kAXTitleAttribute))
                .and_then(|t| t.downcast::<CFString>())
                .map(|t| t.to_string())
        }
    };
    (name, title.unwrap_or_default())
}

/// A held-down hotkey modifier would turn Cmd+V into Ctrl+Cmd+V, so wait for release.
pub fn wait_modifiers_released() {
    let held = (CGEventFlags::CGEventFlagShift | CGEventFlags::CGEventFlagControl | CGEventFlags::CGEventFlagAlternate | CGEventFlags::CGEventFlagCommand).bits();
    for _ in 0..40 {
        // 0 = combined session state.
        if unsafe { CGEventSourceFlagsState(0) } & held == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn source() -> Result<CGEventSource> {
    CGEventSource::new(CGEventSourceStateID::CombinedSessionState).map_err(|_| anyhow!("Could not create a keyboard event source"))
}

fn post(code: CGKeyCode, flags: CGEventFlags, text: Option<&str>) -> Result<()> {
    let source = source()?;
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.clone(), code, down).map_err(|_| anyhow!("Could not create a keyboard event"))?;
        event.set_flags(flags);
        if let Some(t) = text {
            event.set_string(t);
        }
        event.post(CGEventTapLocation::HID);
    }
    Ok(())
}

pub fn send_paste() -> Result<()> {
    ensure_trusted()?;
    post(KEY_V, CGEventFlags::CGEventFlagCommand, None)
}

pub fn send_copy() -> Result<()> {
    ensure_trusted()?;
    post(KEY_C, CGEventFlags::CGEventFlagCommand, None)
}

pub fn type_text(text: &str) -> Result<()> {
    ensure_trusted()?;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            // Shift+Return breaks the line without sending the message in chat apps.
            post(KEY_RETURN, CGEventFlags::CGEventFlagShift, None)?;
        }
        // One keyboard event carries only about 20 UTF-16 units.
        let chars: Vec<char> = line.chars().filter(|c| *c != '\r').collect();
        for chunk in chars.chunks(10) {
            post(0, CGEventFlags::CGEventFlagNull, Some(&chunk.iter().collect::<String>()))?;
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    Ok(())
}
