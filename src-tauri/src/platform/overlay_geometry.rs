//! Where the capsule goes on a monitor's work area.
#![cfg_attr(not(windows), allow(dead_code))]

pub fn compute_overlay_rect(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    desired_w: i32,
    desired_h: i32,
) -> (i32, i32, i32, i32) {
    let avail_w = (work_right - work_left).max(1);
    let avail_h = (work_bottom - work_top).max(1);
    let w = desired_w.clamp(1, avail_w);
    let h = desired_h.clamp(1, avail_h);
    let x = work_left + (avail_w - w) / 2;
    let y = work_bottom - h;
    (x, y, w, h)
}

/// The page's hit rect `(x, y, w, h)` in CSS px, measured in a `view` of that many CSS
/// px, as a window region in physical px `(x, y, w, h)`. None when the page measured
/// another window size (a resize is under way) or nothing is left inside the window.
pub fn region_physical(
    rect: (f64, f64, f64, f64),
    view: (f64, f64),
    window_px: (i32, i32),
    scale: f64,
) -> Option<(i32, i32, i32, i32)> {
    let (ww, wh) = window_px;
    if (view.0 * scale - ww as f64).abs() > 2.0 || (view.1 * scale - wh as f64).abs() > 2.0 {
        return None;
    }
    let (x, y, w, h) = rect;
    let x0 = ((x * scale).floor() as i32).clamp(0, ww);
    let y0 = ((y * scale).floor() as i32).clamp(0, wh);
    let x1 = (((x + w) * scale).ceil() as i32).clamp(0, ww);
    let y1 = (((y + h) * scale).ceil() as i32).clamp(0, wh);
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_maps_the_page_rect_onto_the_window() {
        // 150% scale, 640x640 logical window = 960x960 physical.
        let r = region_physical((100.2, 300.5, 440.0, 300.0), (640.0, 640.0), (960, 960), 1.5);
        assert_eq!(r, Some((150, 450, 661, 451)));
        // Rounds outward and stays inside the window.
        assert_eq!(region_physical((-10.0, 600.4, 700.0, 80.0), (640.0, 640.0), (960, 960), 1.5), Some((0, 900, 960, 60)));
        // Measured for another window size (a resize is under way): not applied.
        assert_eq!(region_physical((0.0, 0.0, 100.0, 100.0), (640.0, 174.0), (960, 960), 1.5), None);
        // Nothing left inside the window.
        assert_eq!(region_physical((0.0, 700.0, 100.0, 50.0), (640.0, 640.0), (960, 960), 1.5), None);
    }

    #[test]
    fn compute_overlay_rect_handles_primary_negative_monitor_and_clamping() {
        // Primary 1920x1040 work area
        assert_eq!(
            compute_overlay_rect(0, 0, 1920, 1040, 360, 100),
            (780, 940, 360, 100)
        );
        // Secondary monitor to the left with negative X coordinates
        assert_eq!(
            compute_overlay_rect(-1920, 0, 0, 1080, 640, 100),
            (-1280, 980, 640, 100)
        );
        // Narrow display clamps width/height cleanly
        assert_eq!(
            compute_overlay_rect(0, 0, 480, 80, 640, 100),
            (0, 0, 480, 80)
        );
    }
}
