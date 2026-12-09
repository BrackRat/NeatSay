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

#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("访问剪贴板失败: {e}"))?;
    cb.set_text(text).map_err(|e| format!("复制失败: {e}"))
}
