//! Where the capsule goes on a monitor's work area.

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

#[cfg(test)]
mod tests {
    use super::*;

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
