//! The overlay capsule window: no-activate, topmost, bottom-centre.

use tauri::WebviewWindow;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateRectRgn, SetWindowRgn, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow,
    GetWindowDisplayAffinity, GetWindowLongPtrW, IsIconic, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, GWL_EXSTYLE, HWND_TOPMOST, SPI_GETWORKAREA, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, GWL_STYLE,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};
use crate::platform::overlay_geometry::compute_overlay_rect;

unsafe fn active_monitor_work_area() -> Option<RECT> {
    let fg = GetForegroundWindow();
    let monitor = if !fg.is_null() {
        MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
    } else {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) != 0 {
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        } else {
            std::ptr::null_mut()
        }
    };

    if !monitor.is_null() {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: std::mem::zeroed(),
            rcWork: std::mem::zeroed(),
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            return Some(info.rcWork);
        }
    }

    let mut work_area: RECT = std::mem::zeroed();
    if SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        &mut work_area as *mut RECT as *mut std::ffi::c_void,
        0,
    ) != 0
    {
        Some(work_area)
    } else {
        None
    }
}

/// tao keeps title-bar styles on frameless windows and puts them back on every show.
/// Once the overlay has a window region, DWM stops drawing its frame and Windows
/// paints that title bar itself, a classic caption flashing over the capsule.
pub(crate) fn frameless_style(style: u32) -> u32 {
    (style & !(WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)) | WS_POPUP
}

/// Synchronizes the overlay's display affinity with `overlay_capturable()`.
unsafe fn sync_capture_affinity(hwnd: HWND) {
    let desired = if crate::overlay::overlay_capturable() {
        WDA_NONE
    } else {
        WDA_EXCLUDEFROMCAPTURE
    };
    let mut affinity = 0u32;
    if GetWindowDisplayAffinity(hwnd, &mut affinity) == 0 || affinity != desired {
        SetWindowDisplayAffinity(hwnd, desired);
    }
}

pub fn sync_overlay_capture_affinity(window: &WebviewWindow) {
    if let Ok(raw_hwnd) = window.hwnd() {
        unsafe {
            sync_capture_affinity(raw_hwnd.0 as HWND);
        }
    }
}

pub fn apply_overlay_style_and_position(
    window: &WebviewWindow,
    width_logical: f64,
    height_logical: f64,
    _clickable: bool,
) {
    // Never tao's show(): it honours `"focus": false` only at creation (tao clears its
    // don't-focus marker right after), so every later show() is SW_SHOW and activates
    // the overlay. With a NeatSay window in front Windows allows that, and the main
    // window loses keyboard focus mid-press: neither its key listener nor the hook
    // (which sees nothing while we're in front) hears the hotkey again. Show and hide
    // stay raw Win32 below; nothing else changes tao's flags for this window after
    // setup, so tao never re-applies them.
    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = raw_hwnd.0 as HWND;
    unsafe {
        if IsIconic(hwnd) != 0 {
            // SW_RESTORE would activate it.
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // Never set WS_EX_LAYERED without SetLayeredWindowAttributes: doing so on Windows
        // turns a WebView2/DWM window completely invisible. Also clear WS_EX_TRANSPARENT
        // so the capsule stays clickable and properly composited.
        let desired = (ex_style
            | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize)
            & !((WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize);
        let mut style_changed = desired != ex_style;
        if style_changed {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let frameless = frameless_style(style as u32) as i32 as isize;
        if frameless != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, frameless);
            style_changed = true;
        }
        sync_capture_affinity(hwnd);

        let scale = window.scale_factor().unwrap_or(1.0);
        let desired_w = (width_logical * scale).round() as i32;
        let desired_h = (height_logical * scale).round() as i32;

        let work_area = active_monitor_work_area();
        let (x, y, w, h, have_work_area) = if let Some(wa) = work_area {
            let (rx, ry, rw, rh) =
                compute_overlay_rect(wa.left, wa.top, wa.right, wa.bottom, desired_w, desired_h);
            (rx, ry, rw, rh, true)
        } else {
            (0, 0, desired_w, desired_h, false)
        };

        let need_resize = match window.outer_size() {
            Ok(size) if size.width > 0 && size.height > 0 => {
                size.width as i32 != w || size.height as i32 != h
            }
            _ => true,
        };

        let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        if !need_resize {
            flags |= SWP_NOSIZE;
        } else {
            // The page measured its region for the old size; it reports a new one.
            SetWindowRgn(hwnd, std::ptr::null_mut(), 0);
        }
        if !have_work_area {
            flags |= SWP_NOMOVE;
        }
        if style_changed {
            flags |= SWP_FRAMECHANGED;
        }

        // Do NOT pass SWP_NOZORDER so HWND_TOPMOST always promotes the overlay on top.
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            if need_resize { w } else { 0 },
            if need_resize { h } else { 0 },
            flags,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn set_overlay_region(window: &WebviewWindow, region: Option<(i32, i32, i32, i32)>) {
    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = raw_hwnd.0 as HWND;
    unsafe {
        match region {
            // The system owns the region once it is set.
            Some((x, y, w, h)) => {
                let rgn = CreateRectRgn(x, y, x + w, y + h);
                if !rgn.is_null() {
                    SetWindowRgn(hwnd, rgn, 1);
                }
            }
            None => {
                SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
            }
        }
    }
}

pub fn ensure_overlay_topmost(window: &WebviewWindow) {
    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = raw_hwnd.0 as HWND;
    unsafe {
        if IsIconic(hwnd) != 0 {
            // SW_RESTORE would activate it.
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn hide_overlay_window(window: &WebviewWindow) {
    // Raw SW_HIDE only, never tao's hide(): see `apply_overlay_style_and_position`.
    if let Ok(raw_hwnd) = window.hwnd() {
        let hwnd = raw_hwnd.0 as HWND;
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
            // The next show starts without the last page's region (see `frameless_style`).
            SetWindowRgn(hwnd, std::ptr::null_mut(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
    };

    #[test]
    fn overlay_style_has_no_title_bar() {
        // What tao gives the frameless overlay (read from the running window).
        let tao = 0x04CB_0000u32;
        let s = frameless_style(tao);
        assert_eq!(s & (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX), 0);
        assert_eq!(s, 0x8400_0000);
        assert_eq!(frameless_style(s), s);
    }

    #[test]
    fn capture_exclusion_sticks_across_style_and_region_changes() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW,
        };
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class: Vec<u16> = "NeatSayOverlayAffinityTest\0".encode_utf16().collect();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: hinst,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                64,
                64,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());

            crate::overlay::set_overlay_capturable_flag(false);
            sync_capture_affinity(hwnd);
            let rgn = CreateRectRgn(0, 0, 64, 64);
            SetWindowRgn(hwnd, rgn, 0);
            SetWindowLongPtrW(hwnd, GWL_STYLE, frameless_style(WS_POPUP) as i32 as isize);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                64,
                64,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            let mut affinity = 0u32;
            let ok = GetWindowDisplayAffinity(hwnd, &mut affinity);
            assert_ne!(ok, 0);
            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE);

            // Toggling back to capturable clears the affinity live.
            crate::overlay::set_overlay_capturable_flag(true);
            sync_capture_affinity(hwnd);
            let ok2 = GetWindowDisplayAffinity(hwnd, &mut affinity);
            DestroyWindow(hwnd);
            assert_ne!(ok2, 0);
            assert_eq!(affinity, WDA_NONE);
        }
    }
}
