//! Floating overlay capsule window and webview preparation on macOS.

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSColor, NSScreen, NSWindow, NSWindowCollectionBehavior, NSWindowSharingType,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use tauri::WebviewWindow;

/// Floats above regular windows and full-screen spaces without activating.
/// Matches `CGWindowLevelForKey(kCGStatusWindowLevelKey)` (25).
const OVERLAY_WINDOW_LEVEL: isize = 25;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
    fn CFRelease(cf: *const std::ffi::c_void);
}

fn active_screen_visible_frame(mtm: MainThreadMarker) -> Option<CGRect> {
    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        return NSScreen::mainScreen(mtm).map(|s| s.visibleFrame());
    }

    // Find the screen containing the current mouse cursor (AppKit bottom-left coordinates).
    let primary_height = screens.objectAtIndex(0).frame().size.height;
    let cursor_cg = unsafe {
        let ev = CGEventCreate(std::ptr::null());
        if ev.is_null() {
            None
        } else {
            let pt = CGEventGetLocation(ev);
            CFRelease(ev);
            Some(pt)
        }
    };
    if let Some(pt) = cursor_cg {
        // Convert CoreGraphics top-left Y to AppKit bottom-left Y.
        let appkit_x = pt.x;
        let appkit_y = primary_height - pt.y;
        for screen in screens.iter() {
            let f = screen.frame();
            if appkit_x >= f.origin.x
                && appkit_x <= f.origin.x + f.size.width
                && appkit_y >= f.origin.y
                && appkit_y <= f.origin.y + f.size.height
            {
                return Some(screen.visibleFrame());
            }
        }
    }

    NSScreen::mainScreen(mtm).map(|s| s.visibleFrame())
}

/// Runs `f` with the underlying `NSWindow` strictly on the macOS main thread.
/// AppKit aborts with `SIGILL` ("Must only be used from the main thread") if any
/// `NSWindow` method is called from a Tokio or background worker thread.
fn with_ns_window(
    window: &WebviewWindow,
    f: impl FnOnce(&NSWindow, MainThreadMarker) + Send + 'static,
) {
    if let Some(mtm) = MainThreadMarker::new() {
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns_win = unsafe { &*(ptr as *const NSWindow) };
                f(ns_win, mtm);
            }
        }
        return;
    }
    let win = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if let Ok(ptr) = win.ns_window() {
            if !ptr.is_null() {
                let ns_win = unsafe { &*(ptr as *const NSWindow) };
                f(ns_win, mtm);
            }
        }
    });
}

fn sync_sharing_type(ns_win: &NSWindow) {
    let desired = if crate::overlay::overlay_capturable() {
        NSWindowSharingType::ReadOnly
    } else {
        NSWindowSharingType::None
    };
    ns_win.setSharingType(desired);
}

pub fn prepare_webview_window(_window: &WebviewWindow) {
    // Tauri handles macOS WKWebView initialization cleanly.
}

pub fn sync_overlay_capture_affinity(window: &WebviewWindow) {
    with_ns_window(window, |ns_win, _| sync_sharing_type(ns_win));
}

pub fn apply_overlay_style_and_position(
    window: &WebviewWindow,
    width_logical: f64,
    height_logical: f64,
    _clickable: bool,
) {
    with_ns_window(window, move |ns_win, mtm| {
        ns_win.setLevel(OVERLAY_WINDOW_LEVEL);
        ns_win.setOpaque(false);
        ns_win.setHasShadow(false);
        ns_win.setHidesOnDeactivate(false);
        ns_win.setBackgroundColor(Some(&NSColor::clearColor()));
        ns_win.setIgnoresMouseEvents(false);
        ns_win.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        sync_sharing_type(ns_win);

        if let Some(vf) = active_screen_visible_frame(mtm) {
            let w = width_logical.clamp(1.0, vf.size.width.max(1.0));
            let h = height_logical.clamp(1.0, vf.size.height.max(1.0));
            let x = vf.origin.x + (vf.size.width - w) / 2.0;
            // AppKit origin is bottom-left: vf.origin.y sits right above the Dock.
            let y = vf.origin.y;
            let frame = CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
            ns_win.setFrame_display(frame, true);
        }

        // Show without activating or stealing focus from the foreground app.
        ns_win.orderFrontRegardless();
    });
}

pub fn ensure_overlay_topmost(window: &WebviewWindow) {
    with_ns_window(window, |ns_win, _| {
        ns_win.setLevel(OVERLAY_WINDOW_LEVEL);
        ns_win.orderFrontRegardless();
    });
}

pub fn hide_overlay_window(window: &WebviewWindow) {
    with_ns_window(window, |ns_win, _| {
        ns_win.orderOut(None);
    });
}

pub fn set_overlay_region(window: &WebviewWindow, _region: Option<(i32, i32, i32, i32)>) {
    // Transparent NSWindows natively pass clicks through fully transparent (alpha == 0)
    // pixels while delivering hits on opaque capsule/panel areas.
    with_ns_window(window, |ns_win, _| {
        ns_win.setIgnoresMouseEvents(false);
    });
}
