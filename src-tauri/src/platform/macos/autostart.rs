//! Start at login on macOS via a user LaunchAgent plist.

use std::path::{Path, PathBuf};

const LABEL: &str = "com.neatsay.app";

fn plist_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(
        home.join("Library")
            .join("LaunchAgents")
            .join(format!("{LABEL}.plist")),
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn render_plist(exe: &Path) -> String {
    let exe_escaped = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe_escaped}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn is_autostart_enabled() -> bool {
    plist_path().is_some_and(|p| p.is_file())
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = plist_path().ok_or_else(|| "无法确定用户主目录".to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("读取程序路径失败: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建 LaunchAgents 目录失败: {e}"))?;
        }
        std::fs::write(&path, render_plist(&exe))
            .map_err(|e| format!("写入开机自启配置失败: {e}"))?;
    } else if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("移除开机自启配置失败: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_plist_contains_exe_and_autostart_flag() {
        let xml = render_plist(Path::new("/Applications/NeatSay.app/Contents/MacOS/NeatSay"));
        assert!(xml.contains("<string>com.neatsay.app</string>"));
        assert!(xml.contains("<string>/Applications/NeatSay.app/Contents/MacOS/NeatSay</string>"));
        assert!(xml.contains("<string>--autostart</string>"));
        assert!(xml.contains("<true/>"));
    }

    #[test]
    fn render_plist_escapes_xml_chars() {
        let xml = render_plist(Path::new("/Users/a&b/Neat<Say>/neatsay"));
        assert!(xml.contains("/Users/a&amp;b/Neat&lt;Say&gt;/neatsay"));
    }
}
