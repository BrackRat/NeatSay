//! Reading the active scene on macOS: whether the focused control is editable
//! (via Accessibility API) and, when Finder is in front, its folder and selected files.

use super::selection::{ax_copy_attr, ax_string_attr};
use crate::platform::{FocusKind, SceneInfo};
use objc2_app_kit::NSWorkspace;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_FILES: usize = 50;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> *mut c_void;
    fn AXUIElementGetPid(element: *mut c_void, pid: *mut i32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
}

struct CfGuard(*mut c_void);
impl Drop for CfGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Classifies a macOS Accessibility role into `FocusKind`.
pub(crate) fn classify_ax_role(role: Option<&str>, subrole: Option<&str>, is_finder: bool) -> FocusKind {
    if matches!(subrole, Some("AXSecureTextField" | "AXSearchField")) {
        return FocusKind::Editable;
    }
    match role {
        Some("AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField") => FocusKind::Editable,
        Some(
            "AXButton" | "AXLink" | "AXImage" | "AXMenuItem" | "AXMenuBarItem" | "AXList"
            | "AXRow" | "AXOutline" | "AXCell" | "AXIcon" | "AXBrowser" | "AXStaticText",
        ) => FocusKind::NotEditable,
        Some("AXGroup" | "AXScrollArea") if is_finder => FocusKind::NotEditable,
        _ => FocusKind::Unknown,
    }
}

fn finder_context() -> Option<(PathBuf, Vec<PathBuf>)> {
    let script = r#"
tell application "Finder"
    set outLines to {}
    try
        set f to POSIX path of (insertion location as alias)
        set end of outLines to "DIR:" & f
    end try
    try
        set sel to selection
        repeat with itemRef in sel
            set end of outLines to "FILE:" & (POSIX path of (itemRef as alias))
        end repeat
    end try
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell
"#;
    let out = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let mut folder = None;
    let mut files = Vec::new();
    for line in text.lines() {
        if let Some(dir) = line.strip_prefix("DIR:") {
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                folder = Some(PathBuf::from(trimmed));
            }
        } else if let Some(file) = line.strip_prefix("FILE:") {
            let trimmed = file.trim();
            if !trimmed.is_empty() && files.len() < MAX_FILES {
                files.push(PathBuf::from(trimmed));
            }
        }
    }
    Some((folder?, files))
}

fn scene_now() -> SceneInfo {
    let workspace = NSWorkspace::sharedWorkspace();
    let Some(app) = workspace.frontmostApplication() else {
        return SceneInfo::default();
    };
    let pid = app.processIdentifier();
    if pid <= 0 || pid as u32 == std::process::id() {
        return SceneInfo::default();
    }
    let bundle_id = app
        .bundleIdentifier()
        .map(|s| s.to_string().to_lowercase())
        .unwrap_or_default();
    let is_finder = bundle_id == "com.apple.finder";
    let window_title = app
        .localizedName()
        .map(|s| s.to_string())
        .unwrap_or_default();

    let mut kind = FocusKind::Unknown;
    if unsafe { AXIsProcessTrusted() } {
        let sys = CfGuard(unsafe { AXUIElementCreateSystemWide() });
        if !sys.0.is_null() {
            if let Some(focused_ptr) = ax_copy_attr(sys.0, "AXFocusedUIElement") {
                let focused = CfGuard(focused_ptr);
                let mut fpid: i32 = 0;
                if unsafe { AXUIElementGetPid(focused.0, &mut fpid) } == 0
                    && fpid as u32 != std::process::id()
                {
                    let role = ax_string_attr(focused.0, "AXRole");
                    let subrole = ax_string_attr(focused.0, "AXSubrole");
                    kind = classify_ax_role(role.as_deref(), subrole.as_deref(), is_finder);
                }
            }
        }
    }

    let mut scene = SceneInfo {
        kind,
        window_title,
        ..Default::default()
    };

    if is_finder && kind == FocusKind::NotEditable {
        if let Some((folder, files)) = finder_context() {
            scene.folder = Some(folder);
            scene.selected_files = files;
        }
    }

    scene
}

pub fn read_scene() -> SceneInfo {
    let (tx, rx) = mpsc::channel();
    let Ok(_) = std::thread::Builder::new()
        .name("neatsay-ax-scene".into())
        .spawn(move || {
            let _ = tx.send(scene_now());
        })
    else {
        return SceneInfo::default();
    };
    rx.recv_timeout(READ_TIMEOUT).unwrap_or_default()
}

pub fn warm_up() {
    // No COM initialization required on macOS.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ax_role_classification_matches_expectations() {
        assert_eq!(classify_ax_role(Some("AXTextField"), None, false), FocusKind::Editable);
        assert_eq!(classify_ax_role(Some("AXTextArea"), None, false), FocusKind::Editable);
        assert_eq!(
            classify_ax_role(Some("AXTextField"), Some("AXSecureTextField"), false),
            FocusKind::Editable
        );
        assert_eq!(classify_ax_role(Some("AXButton"), None, false), FocusKind::NotEditable);
        assert_eq!(classify_ax_role(Some("AXRow"), None, true), FocusKind::NotEditable);
        assert_eq!(classify_ax_role(Some("AXGroup"), None, true), FocusKind::NotEditable);
        assert_eq!(classify_ax_role(Some("AXGroup"), None, false), FocusKind::Unknown);
        assert_eq!(classify_ax_role(Some("AXWebArea"), None, false), FocusKind::Unknown);
        assert_eq!(classify_ax_role(None, None, false), FocusKind::Unknown);
    }
}
