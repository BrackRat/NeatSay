//! Pointer position and monitor capture on macOS.
//!
//! Coordinates are in macOS global display points (top-left origin of primary display),
//! matching `CGEventGetLocation` and `CGDisplayBounds`, and `capture_monitor_at`
//! scales/captures the monitor containing `(x, y)` into a BGRA `ScreenShot`.

use super::super::ScreenShot;
use objc2_core_foundation::{CGPoint, CGRect};
use std::ffi::c_void;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
    fn CFRelease(cf: *const c_void);
    fn CGGetDisplaysWithPoint(
        point: CGPoint,
        max_displays: u32,
        displays: *mut u32,
        matching_display_count: *mut u32,
    ) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    unsafe {
        let ev = CGEventCreate(std::ptr::null());
        if ev.is_null() {
            return None;
        }
        let pt = CGEventGetLocation(ev);
        CFRelease(ev);
        Some((pt.x.round() as i32, pt.y.round() as i32))
    }
}

pub fn capture_monitor_at(x: i32, y: i32) -> Option<ScreenShot> {
    let display_id = unsafe {
        let mut id: u32 = 0;
        let mut count: u32 = 0;
        let err = CGGetDisplaysWithPoint(
            CGPoint::new(x as f64, y as f64),
            1,
            &mut id,
            &mut count,
        );
        if err == 0 && count > 0 {
            id
        } else {
            CGMainDisplayID()
        }
    };
    let bounds = unsafe { CGDisplayBounds(display_id) };
    let (bx, by, bw, bh) = (
        bounds.origin.x.round() as i32,
        bounds.origin.y.round() as i32,
        bounds.size.width.round() as i32,
        bounds.size.height.round() as i32,
    );
    if bw <= 0 || bh <= 0 {
        return None;
    }

    // Use `screencapture` so capture works reliably across macOS 14/15/26+ (where
    // `CGDisplayCreateImage` was removed in favor of ScreenCaptureKit).
    let tmp = std::env::temp_dir().join(format!(
        "neatsay-cap-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let rect_arg = format!("{bx},{by},{bw},{bh}");
    let status = std::process::Command::new("screencapture")
        .args(["-x", "-R", &rect_arg, "-t", "png"])
        .arg(&tmp)
        .status()
        .ok()?;
    let png_bytes = std::fs::read(&tmp).ok();
    let _ = std::fs::remove_file(&tmp);
    if !status.success() {
        return None;
    }
    let png_bytes = png_bytes?;

    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let src = &buf[..info.buffer_size()];
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 {
        return None;
    }

    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    match info.color_type {
        png::ColorType::Rgba => {
            for px in src.chunks_exact(4) {
                bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        png::ColorType::Rgb => {
            for px in src.chunks_exact(3) {
                bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        _ => return None,
    }

    // Scale origin if Retina capture produced HiDPI pixels.
    let scale = (w as f64 / bw as f64).max(1.0);
    let left = (bx as f64 * scale).round() as i32;
    let top = (by as f64 * scale).round() as i32;

    Some(ScreenShot {
        left,
        top,
        width: w,
        height: h,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_pos_returns_some_coordinates() {
        assert!(cursor_pos().is_some());
    }
}
