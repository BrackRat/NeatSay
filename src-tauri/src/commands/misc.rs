//! Small utility commands.

/// Opens an http(s) link in the user's default browser. The webview itself
/// ignores `target="_blank"`, so external links go through here.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("仅支持打开网页链接".to_string());
    }
    crate::platform::open_url(&url)
}

/// `file:///C:/a/b%20c.txt` -> `C:\a\b c.txt`. `None` for anything else,
/// including paths with `..` (a link should name a file, not climb to one).
pub fn file_url_to_path(url: &str) -> Option<std::path::PathBuf> {
    let rest = url.strip_prefix("file:///")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    if decoded.is_empty() || decoded.split('/').any(|seg| seg == "..") {
        return None;
    }
    #[cfg(windows)]
    let path = std::path::PathBuf::from(decoded.replace('/', "\\"));
    #[cfg(not(windows))]
    let path = std::path::PathBuf::from(format!("/{decoded}"));
    Some(path)
}

/// Shows a file an agent linked to, selected in its folder. Never opens it.
#[tauri::command]
pub fn reveal_file(url: String) -> Result<(), String> {
    let path = file_url_to_path(&url).ok_or_else(|| "无法识别的文件链接".to_string())?;
    crate::platform::reveal_path(&path)
}

#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("访问剪贴板失败: {e}"))?;
    cb.set_text(text).map_err(|e| format!("复制失败: {e}"))
}

#[tauri::command]
pub fn get_permissions_status() -> crate::platform::PermissionsStatus {
    crate::platform::permissions_status()
}

#[tauri::command]
pub fn request_permission(kind: String) -> Result<(), String> {
    crate::platform::request_permission(&kind)
}

/// Reveals the main window once after the frontend finishes its first painted frame.
#[tauri::command]
pub fn reveal_main_window(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, std::sync::Arc<crate::state::SharedState>>,
) {
    use tauri::Emitter;
    if state
        .pending_initial_show
        .swap(false, std::sync::atomic::Ordering::SeqCst)
    {
        let _ = window.show();
        let _ = window.set_focus();
        if let Some(target) = state.pending_navigate.lock().unwrap().take() {
            let _ = app.emit_to("main", crate::events::NAVIGATE, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn file_url_becomes_a_local_path() {
        #[cfg(windows)]
        {
            assert_eq!(file_url_to_path("file:///C:/Users/a/b.jpg"), Some(PathBuf::from("C:\\Users\\a\\b.jpg")));
            assert_eq!(
                file_url_to_path("file:///C:/x/my%20%E5%9B%BE.png"),
                Some(PathBuf::from("C:\\x\\my 图.png"))
            );
        }
        #[cfg(not(windows))]
        {
            assert_eq!(file_url_to_path("file:///Users/a/b.jpg"), Some(PathBuf::from("/Users/a/b.jpg")));
            assert_eq!(
                file_url_to_path("file:///tmp/my%20%E5%9B%BE.png"),
                Some(PathBuf::from("/tmp/my 图.png"))
            );
        }
        // Not a local file URL, or one that climbs out of its folder: nothing.
        assert_eq!(file_url_to_path("https://x.dev/a"), None);
        assert_eq!(file_url_to_path("file:///C:/x/../y"), None);
        assert_eq!(file_url_to_path("file:///"), None);
    }
}
