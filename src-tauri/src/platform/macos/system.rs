//! System idle time, waiting on processes, opening URLs, and revealing paths in Finder.

use std::path::Path;
use std::time::{Duration, Instant};

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
}

/// kCGEventSourceStateCombinedSessionState
const CG_EVENT_SOURCE_STATE_COMBINED_SESSION: i32 = 0;
/// kCGAnyInputEventType (~0u32)
const CG_ANY_INPUT_EVENT_TYPE: u32 = u32::MAX;

/// Milliseconds since the last keyboard or mouse input anywhere in the session.
pub fn system_idle_ms() -> u64 {
    let secs = unsafe {
        CGEventSourceSecondsSinceLastEventType(
            CG_EVENT_SOURCE_STATE_COMBINED_SESSION,
            CG_ANY_INPUT_EVENT_TYPE,
        )
    };
    if secs.is_finite() && secs >= 0.0 {
        (secs * 1000.0) as u64
    } else {
        0
    }
}

/// Blocks until process `pid` exits or `timeout_ms` passes.
pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    if pid == 0 {
        return;
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
    while Instant::now() < deadline {
        // kill(pid, 0) checks process existence without sending a signal.
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if rc != 0 {
            let err = std::io::Error::last_os_error().raw_os_error();
            if err == Some(libc::ESRCH) {
                return; // process no longer exists
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开浏览器: {e}"))
}

pub fn reveal_path(path: &Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法在访达中显示文件: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_idle_ms_returns_reasonable_value() {
        let idle = system_idle_ms();
        // Should be a finite value (not u64::MAX).
        assert!(idle < 365 * 24 * 3600 * 1000);
    }

    #[test]
    fn wait_for_nonexistent_pid_returns_immediately() {
        let start = Instant::now();
        wait_for_pid_exit(999_999, 2_000);
        assert!(start.elapsed() < Duration::from_millis(500));
    }
}
