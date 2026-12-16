//! Real-time macOS permission checks and requests for Accessibility and Microphone.

use super::super::{MicPermissionState, PermissionsStatus};
use block2::RcBlock;
use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use std::ffi::c_void;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(cf: *const c_void);
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVMediaTypeAudio: *const AnyObject;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub fn accessibility_granted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn screen_recording_granted() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn microphone_status() -> MicPermissionState {
    let Some(cls) = AnyClass::get(c"AVCaptureDevice") else {
        return MicPermissionState::Authorized;
    };
    let status: isize = unsafe {
        let media = AVMediaTypeAudio;
        if media.is_null() {
            return MicPermissionState::Authorized;
        }
        msg_send![cls, authorizationStatusForMediaType: media]
    };
    match status {
        0 => MicPermissionState::NotDetermined,
        1 => MicPermissionState::Restricted,
        2 => MicPermissionState::Denied,
        3 => MicPermissionState::Authorized,
        _ => MicPermissionState::NotDetermined,
    }
}

pub fn status() -> PermissionsStatus {
    PermissionsStatus {
        accessibility: accessibility_granted(),
        microphone: microphone_status(),
        screen_recording: screen_recording_granted(),
    }
}

fn open_privacy_pane(pane: &str) -> Result<(), String> {
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    std::process::Command::new("open")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开系统设置: {e}"))
}

fn prompt_accessibility() {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let vals = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        if !dict.is_null() {
            let _ = AXIsProcessTrustedWithOptions(dict);
            CFRelease(dict);
        }
    }
}

fn request_microphone_access() {
    let Some(cls) = AnyClass::get(c"AVCaptureDevice") else {
        return;
    };
    unsafe {
        let media = AVMediaTypeAudio;
        if media.is_null() {
            return;
        }
        let handler = RcBlock::new(|_granted: Bool| {});
        let _: () = msg_send![cls, requestAccessForMediaType: media, completionHandler: &*handler];
    }
}

pub fn request(kind: &str) -> Result<(), String> {
    match kind {
        "accessibility" => {
            prompt_accessibility();
            open_privacy_pane("Privacy_Accessibility")
        }
        "microphone" => {
            match microphone_status() {
                MicPermissionState::NotDetermined => {
                    request_microphone_access();
                    Ok(())
                }
                MicPermissionState::Authorized => Ok(()),
                MicPermissionState::Denied | MicPermissionState::Restricted => {
                    open_privacy_pane("Privacy_Microphone")
                }
            }
        }
        "screen_recording" => {
            unsafe {
                let _ = CGRequestScreenCaptureAccess();
            }
            open_privacy_pane("Privacy_ScreenCapture")
        }
        _ => Err(format!("未知权限类型: {kind}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_queries_without_panicking() {
        let s = status();
        // Should return a valid enum variant.
        let _ = format!("{s:?}");
    }
}
