//! The pointer position and a capture of the monitor under it.

use super::super::ScreenShot;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromPoint,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut pt) } != 0).then_some((pt.x, pt.y))
}

pub fn capture_monitor_at(x: i32, y: i32) -> Option<ScreenShot> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let mut out = None;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(mem, bmp);
            if BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT) != 0 {
                let len = (w * h * 4) as usize;
                let mut bgra = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
                for px in bgra.chunks_exact_mut(4) {
                    px[3] = 255;
                }
                out = Some(ScreenShot { left: r.left, top: r.top, width: w as u32, height: h as u32, bgra });
            }
            SelectObject(mem, old);
            DeleteObject(bmp);
        }
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        out
    }
}

#[cfg(test)]
mod tests {
    /// Real screen: `cargo test -- --ignored captures_and_writes` then look at the printed folder.
    #[test]
    #[ignore]
    fn captures_and_writes() {
        use crate::agents::attention::{write_files, Sample};
        let (x, y) = super::cursor_pos().unwrap();
        let shot = super::capture_monitor_at(x, y).unwrap();
        assert!(shot.width > 0 && shot.bgra.iter().any(|b| *b != 0 && *b != 255));
        let (cx, cy) = (shot.left + shot.width as i32 / 3, shot.top + shot.height as i32 / 3);
        let samples: Vec<Sample> = (0..120)
            .map(|i| {
                let a = i as f64 / 40.0 * std::f64::consts::TAU;
                let r = 140.0 - i as f64 * 0.6;
                Sample { t_ms: i * 16, x: cx + (r * a.cos()) as i32, y: cy + (r * 0.7 * a.sin()) as i32 }
            })
            .collect();
        let w = write_files(&shot, &samples, 4_102_444_800_000).unwrap();
        println!("{}", w.note);
        assert!(w.thumb.is_some());
    }
}
