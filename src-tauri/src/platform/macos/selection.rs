//! Reading selected text in the frontmost app on macOS.
//!
//! Uses a two-tier strategy so both native apps and Electron/Qt apps (such as QQ
//! and WeChat) are recognized reliably:
//! 1. Pure Accessibility API (`AXUIElement`): enables `AXManualAccessibility` and
//!    `AXEnhancedUserInterface` (with warm-up polling the first time an app is seen),
//!    and tries `AXSelectedText`, `AXSelectedTextRange` + `AXStringForRange`,
//!    `AXSelectedTextRange` (`CFRange`) sliced from `AXValue`, and
//!    `AXSelectedTextMarkerRange` + `AXStringForTextMarkerRange`.
//! 2. Clipboard-preserving `Cmd+C` fallback: only when pure AX yields nothing AND
//!    the focused element is not a password field, not Finder, not non-text UI, and
//!    `Edit -> Copy` is not disabled. Snapshots `NSPasteboard`, sends an isolated
//!    `Cmd+C`, reads plain text (rejecting file URLs), and restores the clipboard
//!    immediately.

use super::super::selection_logic::{
    clipboard_fallback_allowed, is_password_ax, normalize_line_breaks, slice_utf16_range,
};
use super::super::{Selection, SelectionTarget};
use super::input::{
    pasteboard_change_count, post_cmd_key, read_pasteboard_text, restore_pasteboard,
    snapshot_pasteboard,
};
use super::keymap::KVK_ANSI_C;
use objc2_app_kit::NSWorkspace;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const READ_TIMEOUT: Duration = Duration::from_millis(450);
const CHECK_TIMEOUT: Duration = Duration::from_millis(600);
const AX_WARMUP_ATTEMPTS: usize = 6;
const AX_WARMUP_STEP: Duration = Duration::from_millis(25);
const COPY_POLL_TIMEOUT: Duration = Duration::from_millis(120);
const COPY_POLL_STEP: Duration = Duration::from_millis(8);

const K_AX_ERROR_SUCCESS: i32 = 0;
const K_AX_VALUE_CF_RANGE_TYPE: u32 = 4;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT32_TYPE: isize = 3;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CfRange {
    location: isize,
    length: isize,
}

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
    fn AXValueGetValue(value: *const c_void, value_type: u32, value_ptr: *mut c_void) -> bool;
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
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(the_array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(boolean: *const c_void) -> bool;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: *const c_void, the_type: isize, value_ptr: *mut c_void) -> bool;
    fn CFRelease(cf: *const c_void);
    static kCFBooleanTrue: *const c_void;
}

static ENABLED_AX_PIDS: OnceLock<Mutex<HashSet<i32>>> = OnceLock::new();

fn mark_ax_enabled(pid: i32) -> bool {
    let set = ENABLED_AX_PIDS.get_or_init(|| Mutex::new(HashSet::new()));
    let Ok(mut guard) = set.lock() else {
        return false;
    };
    if guard.len() > 64 {
        guard.clear();
    }
    guard.insert(pid)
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

fn cf_to_bool(cf: *const c_void) -> Option<bool> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != CFBooleanGetTypeID() {
            return None;
        }
        Some(CFBooleanGetValue(cf))
    }
}

fn cf_to_i32(cf: *const c_void) -> Option<i32> {
    if cf.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(cf) != CFNumberGetTypeID() {
            return None;
        }
        let mut out: i32 = 0;
        CFNumberGetValue(cf, K_CF_NUMBER_SINT32_TYPE, &mut out as *mut i32 as *mut c_void)
            .then_some(out)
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

fn ax_copy_param_attr(
    element: *mut c_void,
    attr: &str,
    param: *const c_void,
) -> Option<*mut c_void> {
    let attr_cf = cf_str(attr)?;
    let mut out: *mut c_void = std::ptr::null_mut();
    let err = unsafe {
        AXUIElementCopyParameterizedAttributeValue(element, attr_cf.0, param, &mut out)
    };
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

fn ax_bool_attr(element: *mut c_void, attr: &str) -> Option<bool> {
    let val = CfGuard(ax_copy_attr(element, attr)?);
    cf_to_bool(val.0)
}

fn ax_i32_attr(element: *mut c_void, attr: &str) -> Option<i32> {
    let val = CfGuard(ax_copy_attr(element, attr)?);
    cf_to_i32(val.0)
}

fn frontmost_app() -> Option<(i32, Option<String>)> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let pid = app.processIdentifier();
    if pid <= 0 || pid as u32 == std::process::id() {
        return None;
    }
    let bundle_id = app.bundleIdentifier().map(|s| s.to_string());
    Some((pid, bundle_id))
}

fn extract_selected_text(focused: *mut c_void) -> Option<String> {
    // 1. Direct AXSelectedText (native AppKit, Notes, TextEdit, Xcode, most editors).
    if let Some(text) = ax_string_attr(focused, "AXSelectedText") {
        if !text.trim().is_empty() {
            return Some(text);
        }
    }

    // 2. AXSelectedTextRange -> AXStringForRange, or slice AXValue by CFRange (Qt / custom views).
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
        let mut cf_range = CfRange::default();
        let got_range = unsafe {
            AXValueGetValue(
                range.0,
                K_AX_VALUE_CF_RANGE_TYPE,
                &mut cf_range as *mut CfRange as *mut c_void,
            )
        };
        if got_range && cf_range.length > 0 {
            if let Some(full) = ax_string_attr(focused, "AXValue") {
                if let Some(sliced) = slice_utf16_range(&full, cf_range.location, cf_range.length) {
                    return Some(sliced);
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

enum AxProbe {
    Selected(String),
    Password,
    NoSelection {
        role: Option<String>,
        subrole: Option<String>,
    },
}

fn probe_element(focused: *mut c_void) -> AxProbe {
    let role = ax_string_attr(focused, "AXRole");
    let subrole = ax_string_attr(focused, "AXSubrole");
    if is_password_ax(role.as_deref(), subrole.as_deref()) {
        return AxProbe::Password;
    }
    if let Some(text) = extract_selected_text(focused) {
        return AxProbe::Selected(text);
    }
    AxProbe::NoSelection { role, subrole }
}

/// Checks whether the app's `Cmd+C` menu item (`Edit -> Copy`) is enabled.
/// Returns `None` when the menu bar does not expose it (some Electron/Qt apps),
/// so callers only skip `Cmd+C` when it is explicitly `Some(false)`.
fn copy_menu_enabled(app_el: *mut c_void) -> Option<bool> {
    let menu_bar = CfGuard(ax_copy_attr(app_el, "AXMenuBar")?);
    let bar_items = CfGuard(ax_copy_attr(menu_bar.0, "AXChildren")?);
    unsafe {
        if CFGetTypeID(bar_items.0) != CFArrayGetTypeID() {
            return None;
        }
        let bar_count = CFArrayGetCount(bar_items.0).min(16);
        for i in 0..bar_count {
            let bar_item = CFArrayGetValueAtIndex(bar_items.0, i) as *mut c_void;
            if bar_item.is_null() {
                continue;
            }
            let Some(menus_ptr) = ax_copy_attr(bar_item, "AXChildren") else {
                continue;
            };
            let menus = CfGuard(menus_ptr);
            if CFGetTypeID(menus.0) != CFArrayGetTypeID() || CFArrayGetCount(menus.0) <= 0 {
                continue;
            }
            let menu = CFArrayGetValueAtIndex(menus.0, 0) as *mut c_void;
            if menu.is_null() {
                continue;
            }
            let Some(items_ptr) = ax_copy_attr(menu, "AXChildren") else {
                continue;
            };
            let items = CfGuard(items_ptr);
            if CFGetTypeID(items.0) != CFArrayGetTypeID() {
                continue;
            }
            let item_count = CFArrayGetCount(items.0).min(40);
            for j in 0..item_count {
                let item = CFArrayGetValueAtIndex(items.0, j) as *mut c_void;
                if item.is_null() {
                    continue;
                }
                let is_c = ax_string_attr(item, "AXMenuItemCmdChar")
                    .is_some_and(|ch| ch.eq_ignore_ascii_case("C"));
                // AXMenuItemCmdModifiers == 0 means Command only (no Shift/Option/Control).
                if is_c && ax_i32_attr(item, "AXMenuItemCmdModifiers").unwrap_or(0) == 0 {
                    return ax_bool_attr(item, "AXEnabled");
                }
            }
        }
    }
    None
}

/// Simulates an isolated `Cmd+C` and restores `NSPasteboard` immediately after reading.
fn read_selection_via_clipboard() -> Option<String> {
    let previous = snapshot_pasteboard();
    let before_count = pasteboard_change_count();
    if post_cmd_key(KVK_ANSI_C, true).is_err() {
        return None;
    }

    let deadline = Instant::now() + COPY_POLL_TIMEOUT;
    let mut changed = false;
    while Instant::now() < deadline {
        std::thread::sleep(COPY_POLL_STEP);
        if pasteboard_change_count() != before_count {
            changed = true;
            break;
        }
    }
    if !changed {
        return None;
    }

    let text = read_pasteboard_text();
    restore_pasteboard(&previous);
    text.filter(|s| !s.trim().is_empty())
}

fn read_selection_for_app(pid: i32, bundle_id: Option<&str>) -> Option<Selection> {
    let target = SelectionTarget {
        window: pid as isize,
    };
    let mut last_role: Option<String> = None;
    let mut last_subrole: Option<String> = None;

    let mut copy_enabled: Option<bool> = None;
    let app_el = CfGuard(unsafe { AXUIElementCreateApplication(pid) });
    if !app_el.0.is_null() {
        // 1. Fast path: query AXFocusedUIElement immediately.
        if let Some(ptr) = ax_copy_attr(app_el.0, "AXFocusedUIElement") {
            let focused = CfGuard(ptr);
            match probe_element(focused.0) {
                AxProbe::Selected(text) => return Some(Selection { text, target }),
                AxProbe::Password => return None,
                AxProbe::NoSelection { role, subrole } => {
                    last_role = role;
                    last_subrole = subrole;
                }
            }
        }

        // 2. Enable AXManualAccessibility / AXEnhancedUserInterface for Electron/Chromium/Qt.
        // First time a PID is seen, poll briefly while Chromium builds its AX tree asynchronously
        // (skip the long poll if Edit -> Copy is already explicitly disabled).
        ax_set_bool(app_el.0, "AXManualAccessibility");
        ax_set_bool(app_el.0, "AXEnhancedUserInterface");
        copy_enabled = copy_menu_enabled(app_el.0);
        let attempts = if copy_enabled == Some(false) {
            0
        } else if mark_ax_enabled(pid) {
            AX_WARMUP_ATTEMPTS
        } else {
            1
        };
        for _ in 0..attempts {
            std::thread::sleep(AX_WARMUP_STEP);
            if let Some(ptr) = ax_copy_attr(app_el.0, "AXFocusedUIElement") {
                let focused = CfGuard(ptr);
                match probe_element(focused.0) {
                    AxProbe::Selected(text) => return Some(Selection { text, target }),
                    AxProbe::Password => return None,
                    AxProbe::NoSelection { role, subrole } => {
                        if role.is_some() {
                            last_role = role;
                        }
                        if subrole.is_some() {
                            last_subrole = subrole;
                        }
                    }
                }
            }
        }
    }

    // 3. System-wide focused element fallback (sometimes deeper than app-level focus).
    let sys = CfGuard(unsafe { AXUIElementCreateSystemWide() });
    if !sys.0.is_null() {
        if let Some(ptr) = ax_copy_attr(sys.0, "AXFocusedUIElement") {
            let focused = CfGuard(ptr);
            let mut fpid: i32 = 0;
            if unsafe { AXUIElementGetPid(focused.0, &mut fpid) } == K_AX_ERROR_SUCCESS
                && fpid == pid
            {
                match probe_element(focused.0) {
                    AxProbe::Selected(text) => return Some(Selection { text, target }),
                    AxProbe::Password => return None,
                    AxProbe::NoSelection { role, subrole } => {
                        if last_role.is_none() {
                            last_role = role;
                        }
                        if last_subrole.is_none() {
                            last_subrole = subrole;
                        }
                    }
                }
            }
        }
    }

    // 4. Comprehensive fallback: clipboard-preserving Cmd+C for custom editors (WeChat/QQ)
    // that do not expose selected text through Accessibility.
    if clipboard_fallback_allowed(
        bundle_id,
        last_role.as_deref(),
        last_subrole.as_deref(),
        copy_enabled,
    ) {
        if let Some(text) = read_selection_via_clipboard() {
            return Some(Selection { text, target });
        }
    }

    None
}

fn read_selection_now() -> Option<Selection> {
    if !unsafe { AXIsProcessTrusted() } {
        return None;
    }
    let (pid, bundle_id) = frontmost_app()?;
    read_selection_for_app(pid, bundle_id.as_deref())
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
    let want_pid = target.window as i32;
    let want_text = normalize_line_breaks(text);
    on_worker_thread(CHECK_TIMEOUT, move || {
        if !unsafe { AXIsProcessTrusted() } {
            return false;
        }
        let Some((pid, bundle_id)) = frontmost_app() else {
            return false;
        };
        if pid != want_pid {
            return false;
        }
        let Some(now) = read_selection_for_app(pid, bundle_id.as_deref()) else {
            return false;
        };
        normalize_line_breaks(&now.text) == want_text
    })
    .unwrap_or(false)
}
