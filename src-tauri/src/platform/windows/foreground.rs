//! The app in front, and app icons.

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId,
};

/// Lowercase exe file name from a full image path; `None` unless it ends in `.exe`.
pub fn exe_name_from_path(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next()?.trim().to_lowercase();
    (name.len() > 4 && name.ends_with(".exe")).then_some(name)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn process_image_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

/// The exe's FileDescription (e.g. "微信"), if it has version info.
unsafe fn file_description(path: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wpath = wide(path);
    let size = GetFileVersionInfoSizeW(wpath.as_ptr(), std::ptr::null_mut());
    if size == 0 {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    if GetFileVersionInfoW(wpath.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
        return None;
    }
    let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    let trans = wide(r"\VarFileInfo\Translation");
    if VerQueryValueW(data.as_ptr().cast(), trans.as_ptr(), &mut ptr, &mut len) == 0 || len < 4 {
        return None;
    }
    let lang = *(ptr as *const u16);
    let codepage = *(ptr as *const u16).add(1);
    let key = wide(&format!(r"\StringFileInfo\{lang:04x}{codepage:04x}\FileDescription"));
    if VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut ptr, &mut len) == 0 || len == 0 {
        return None;
    }
    let chars = std::slice::from_raw_parts(ptr as *const u16, len as usize);
    let text = String::from_utf16_lossy(chars).trim_end_matches('\0').trim().to_string();
    (!text.is_empty()).then_some(text)
}

unsafe extern "system" fn find_other_pid_child(hwnd: HWND, lparam: LPARAM) -> i32 {
    let state = &mut *(lparam as *mut (u32, u32));
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 && pid != state.0 {
        state.1 = pid;
        return 0; // stop
    }
    1
}

/// The exe's main icon, 32×32, as PNG. `None` if it has no icon.
pub fn extract_exe_icon_png(path: &str) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO,
    };
    const SIZE: i32 = 32;
    unsafe {
        let wpath = wide(path);
        let mut icon: HICON = std::ptr::null_mut();
        let mut id = 0u32;
        let n = PrivateExtractIconsW(wpath.as_ptr(), 0, SIZE, SIZE, &mut icon, &mut id, 1, 0);
        if n == 0 || n == u32::MAX || icon.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(icon, &mut info) != 0;
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut got = false;
        if ok && !info.hbmColor.is_null() {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            got = GetDIBits(
                dc,
                info.hbmColor,
                0,
                SIZE as u32,
                pixels.as_mut_ptr().cast(),
                &mut bmi,
                DIB_RGB_COLORS,
            ) == SIZE;
            DeleteDC(dc);
        }
        if ok {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
        }
        DestroyIcon(icon);
        if !got {
            return None;
        }
        crate::app_icons::bgra_to_rgba(&mut pixels);
        crate::app_icons::encode_png(SIZE as u32, SIZE as u32, &pixels).ok()
    }
}

/// The app in front right now with its exe path, or `None` when unknown or NeatSay itself.
pub fn foreground_app() -> Option<(crate::style_select::AppIdentity, String)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::EnumChildWindows;
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut path = process_image_path(pid)?;
        // UWP apps are hosted by ApplicationFrameHost; the real app owns a child window.
        if exe_name_from_path(&path).as_deref() == Some("applicationframehost.exe") {
            let mut state: (u32, u32) = (pid, 0);
            EnumChildWindows(fg, Some(find_other_pid_child), &mut state as *mut _ as LPARAM);
            if state.1 == 0 {
                return None;
            }
            path = process_image_path(state.1)?;
        }
        let exe = exe_name_from_path(&path)?;
        let display_name = file_description(&path)
            .unwrap_or_else(|| exe.trim_end_matches(".exe").to_string());
        Some((crate::style_select::AppIdentity { exe, display_name }, path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_name_from_path_lowercases_and_strips_dir() {
        assert_eq!(
            exe_name_from_path(r"C:\Program Files\Tencent\WeChat\WeChat.exe"),
            Some("wechat.exe".to_string())
        );
        assert_eq!(exe_name_from_path(""), None);
        assert_eq!(exe_name_from_path(r"C:\x\notes"), None);
    }
}
