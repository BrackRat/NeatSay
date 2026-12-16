//! Reading selected text in the frontmost app via macOS Accessibility API (`AXUIElement`).
//!
//! Never simulates Cmd+C or touches the clipboard. Queries the frontmost app's
//! `AXUIElementCreateApplication(pid)` (enabling `AXManualAccessibility` /
//! `AXEnhancedUserInterface` so Chromium & Electron apps expose their AX tree),
//! and reads selection via `AXSelectedText`, `AXSelectedTextRange` + `AXStringForRange`,
//! or `AXSelectedTextMarkerRange` + `AXStringForTextMarkerRange`.

use super::super::{Selection, SelectionTarget};
use objc2_app_kit::NSWorkspace;
use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_millis(250);
const CHECK_TIMEOUT: Duration = Duration::from_millis(450);

const K_AX_ERROR_SUCCESS: i32 = 0;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> *mut c_void;
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *mut *mut c_void,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: *mut c_void,
        parameterized_attribute: *const c_void,
        parameter: *const c_void,
        result: *mut *mut c_void,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *const c_void,
    ) -> i32;
    fn AXUIElementGetPid(element: *mut c_void, pid: *mut i32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external_representation: bool,
    ) -> *mut c_void;
    fn CFStringGetLength(the_string: *const c_void) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(
        the_string: *const c_void,
        buffer: *mut u8,
        buffer_size: isize,
        encoding: u32,
    ) -> bool;
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFRelease(cf: *const c_void);
    static kCFBooleanTrue: *const c_void;
}

struct CfGuard(*mut c_void);
impl Drop for CfGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn cf_str(s: &str) -> Option<CfGuard> {
    let ptr = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            false,
        )
    };
    (!ptr.is_null()).then_some(CfGuard(ptr))
}

pub(crate) fn cf_to_string(cf: *const c_void) -> Option<String> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != CFStringGetTypeID() {
            return None;
        }
        let len = CFStringGetLength(cf);
        let max_bytes = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
        let mut buf = vec![0u8; max_bytes.max(1) as usize];
        if !CFStringGetCString(cf, buf.as_mut_ptr(), max_bytes, K_CF_STRING_ENCODING_UTF8) {
            return None;
        }
        let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8(buf[..nul].to_vec()).ok()
    }
}

pub(crate) fn ax_copy_attr(element: *mut c_void, attr: &str) -> Option<*mut c_void> {
    let attr_cf = cf_str(attr)?;
    let mut out: *mut c_void = std::ptr::null_mut();
    let err = unsafe { AXUIElementCopyAttributeValue(element, attr_cf.0, &mut out) };
    if err == K_AX_ERROR_SUCCESS && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

fn ax_copy_param_attr(element: *mut c_void, attr: &str, param: *const c_void) -> Option<*mut c_void> {
    let attr_cf = cf_str(attr)?;
    let mut out: *mut c_void = std::ptr::null_mut();
    let err = unsafe { AXUIElementCopyParameterizedAttributeValue(element, attr_cf.0, param, &mut out) };
    if err == K_AX_ERROR_SUCCESS && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

fn ax_set_bool(element: *mut c_void, attr: &str) {
    if let Some(attr_cf) = cf_str(attr) {
        unsafe {
            let _ = AXUIElementSetAttributeValue(element, attr_cf.0, kCFBooleanTrue);
        }
    }
}

pub(crate) fn ax_string_attr(element: *mut c_void, attr: &str) -> Option<String> {
    let val = CfGuard(ax_copy_attr(element, attr)?);
    cf_to_string(val.0)
}

fn frontmost_pid() -> Option<i32> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let pid = app.processIdentifier();
    if pid <= 0 || pid as u32 == std::process::id() {
        return None;
    }
    Some(pid)
}

fn extract_selected_text(focused: *mut c_void) -> Option<String> {
    // 1. Direct AXSelectedText (native AppKit, Notes, TextEdit, Xcode, most editors).
    if let Some(text) = ax_string_attr(focused, "AXSelectedText") {
        if !text.trim().is_empty() {
            return Some(text);
        }
    }

    // 2. AXSelectedTextRange -> AXStringForRange (some custom/Chromium inputs).
    if let Some(range_ptr) = ax_copy_attr(focused, "AXSelectedTextRange") {
        let range = CfGuard(range_ptr);
        if let Some(str_ptr) = ax_copy_param_attr(focused, "AXStringForRange", range.0) {
            let s = CfGuard(str_ptr);
            if let Some(text) = cf_to_string(s.0) {
                if !text.trim().is_empty() {
                    return Some(text);
                }
            }
        }
    }

    // 3. AXSelectedTextMarkerRange -> AXStringForTextMarkerRange (WebKit / Safari / Chrome web content).
    if let Some(marker_ptr) = ax_copy_attr(focused, "AXSelectedTextMarkerRange") {
        let marker = CfGuard(marker_ptr);
        if let Some(str_ptr) = ax_copy_param_attr(focused, "AXStringForTextMarkerRange", marker.0) {
            let s = CfGuard(str_ptr);
            if let Some(text) = cf_to_string(s.0) {
                if !text.trim().is_empty() {
                    return Some(text);
                }
            }
        }
    }

    None
}

fn read_selection_from_element(focused: *mut c_void, pid: i32) -> Option<Selection> {
    if ax_string_attr(focused, "AXRole").as_deref() == Some("AXSecureTextField") {
        return None;
    }
    if ax_string_attr(focused, "AXSubrole").as_deref() == Some("AXSecureTextField") {
        return None;
    }
    let text = extract_selected_text(focused)?;
    Some(Selection {
        text,
        target: SelectionTarget { window: pid as isize },
    })
}

fn read_selection_now() -> Option<Selection> {
    if !unsafe { AXIsProcessTrusted() } {
        return None;
    }

    if let Some(pid) = frontmost_pid() {
        let app_el = CfGuard(unsafe { AXUIElementCreateApplication(pid) });
        if !app_el.0.is_null() {
            if let Some(ptr) = ax_copy_attr(app_el.0, "AXFocusedUIElement") {
                let focused = CfGuard(ptr);
                if let Some(sel) = read_selection_from_element(focused.0, pid) {
                    return Some(sel);
                }
            }
            // Chromium / Electron apps often return a generic AXWindow/AXWebArea or no focused
            // element until AXManualAccessibility / AXEnhancedUserInterface is enabled.
            ax_set_bool(app_el.0, "AXManualAccessibility");
            ax_set_bool(app_el.0, "AXEnhancedUserInterface");
            std::thread::sleep(Duration::from_millis(40));
            if let Some(ptr) = ax_copy_attr(app_el.0, "AXFocusedUIElement") {
                let focused = CfGuard(ptr);
                if let Some(sel) = read_selection_from_element(focused.0, pid) {
                    return Some(sel);
                }
            }
        }
    }

    // Fallback: system-wide focused element.
    let sys = CfGuard(unsafe { AXUIElementCreateSystemWide() });
    if sys.0.is_null() {
        return None;
    }
    let focused = CfGuard(ax_copy_attr(sys.0, "AXFocusedUIElement")?);
    let mut pid: i32 = 0;
    if unsafe { AXUIElementGetPid(focused.0, &mut pid) } != K_AX_ERROR_SUCCESS || pid <= 0 {
        return None;
    }
    if pid as u32 == std::process::id() {
        return None;
    }
    read_selection_from_element(focused.0, pid)
}

fn on_worker_thread<T: Send + 'static>(
    limit: Duration,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("neatsay-ax-sel".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .ok()?;
    rx.recv_timeout(limit).ok()
}

pub fn read_selection() -> Option<Selection> {
    on_worker_thread(READ_TIMEOUT, read_selection_now).flatten()
}

pub fn selection_still_there(target: &SelectionTarget, text: &str) -> bool {
    let want_pid = target.window;
    let want_text = normalize(text);
    on_worker_thread(CHECK_TIMEOUT, move || {
        let Some(now) = read_selection_now() else {
            return false;
        };
        now.target.window == want_pid && normalize(&now.text) == want_text
    })
    .unwrap_or(false)
}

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
}
