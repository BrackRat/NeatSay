//! The text selected in another app, read through UI Automation.
//!
//! Only UIA, never a simulated Ctrl+C: reading must not touch the clipboard or
//! the app. A selection counts when the focused element itself has a
//! TextPattern (editors do; chat bubbles, page text and password fields don't),
//! is not a password field, has exactly one non-blank selected range and is not
//! one of NeatSay's own windows. Each read runs on its own COM thread with a time
//! limit, so an app that hangs in UIA cannot hold up the hotkey.

use super::super::{Selection, SelectionTarget};
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Upper bound on one GetText call, in UTF-16 units: far above what may be rewritten,
/// so "too long" is decided on the real length.
const MAX_TEXT: i32 = 64_000;
/// Reading at the hotkey press; past this the dictation goes on as plain dictation.
const READ_TIMEOUT: Duration = Duration::from_millis(150);
/// Checking again before writing back.
const CHECK_TIMEOUT: Duration = Duration::from_millis(400);

pub(crate) fn read_selection() -> Option<Selection> {
    on_com_thread(READ_TIMEOUT, || {
        let window = foreground_window()?;
        let text = focused_selection()?;
        Some(Selection { text, target: SelectionTarget { window } })
    })
    .flatten()
}

pub(crate) fn selection_still_there(target: &SelectionTarget, text: &str) -> bool {
    let window = target.window;
    let want = normalize(text);
    on_com_thread(CHECK_TIMEOUT, move || {
        foreground_window() == Some(window)
            && focused_selection().is_some_and(|now| normalize(&now) == want)
    })
    .unwrap_or(false)
}

/// Runs `f` on a fresh multithreaded-COM thread; `None` if it takes longer than `limit`.
fn on_com_thread<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("neatsay-uia".into())
        .spawn(move || {
            // S_FALSE (already initialised) is fine; a real failure makes the UIA call fail below.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let _ = tx.send(f());
        })
        .ok()?;
    rx.recv_timeout(limit).ok()
}

/// The foreground window, unless it is NeatSay's own.
fn foreground_window() -> Option<isize> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != std::process::id()).then_some(hwnd.0 as isize)
    }
}

/// The selected text of the focused element, if it qualifies (see the module doc).
fn focused_selection() -> Option<String> {
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let focused = uia.GetFocusedElement().ok()?;
        if focused.CurrentProcessId().ok()? as u32 == std::process::id() {
            return None;
        }
        if focused.CurrentIsPassword().ok()?.as_bool() {
            return None;
        }
        let pattern = focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
        let ranges = pattern.GetSelection().ok()?;
        if ranges.Length().ok()? != 1 {
            return None;
        }
        let text = ranges.GetElement(0).ok()?.GetText(MAX_TEXT).ok()?.to_string();
        (!text.trim().is_empty()).then_some(text)
    }
}

/// Editors differ in how they report line breaks; compare without that difference.
fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_compare_equal() {
        assert_eq!(normalize("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }

    /// Opens Notepad on a file, selects its text through UIA and reads it back
    /// the way the hotkey does. Run: cargo test live_selection -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_selection() {
        let text = "明天下午三点开会\r\n第二行 NeatSay";
        let path = std::env::temp_dir().join("neatsay-selection-test.txt");
        std::fs::write(&path, text).unwrap();
        let mut notepad = std::process::Command::new("notepad.exe").arg(&path).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let focused = uia.GetFocusedElement().unwrap();
            let pattern = focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).unwrap();
            pattern.DocumentRange().unwrap().Select().unwrap();
        }
        let started = std::time::Instant::now();
        let sel = read_selection();
        println!("read in {:?}: {sel:?}", started.elapsed());
        let still = sel.as_ref().map(|s| (selection_still_there(&s.target, &s.text), selection_still_there(&s.target, "别的")));
        let _ = std::process::Command::new("taskkill").args(["/PID", &notepad.id().to_string(), "/T", "/F"]).output();
        let _ = notepad.wait();
        let sel = sel.expect("no selection read");
        assert_eq!(normalize(&sel.text), normalize(text));
        assert_eq!(still, Some((true, false)));
        println!("still-there check ok");
    }
}
