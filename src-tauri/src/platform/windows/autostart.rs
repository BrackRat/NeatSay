//! Start with Windows (HKCU Run key).

#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn is_autostart_enabled() -> bool {
    super::install::ops::is_autostart_enabled()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("读取程序路径失败: {e}"))?;
        super::install::ops::set_autostart_for_exe(&exe, true)
    } else {
        super::install::ops::set_autostart_for_exe(std::path::Path::new(""), false)
    }
}

#[cfg(test)]
mod tests {
    

    #[test]
    fn autostart_command_quotes_exe_and_appends_flag() {
        let cmd = crate::platform::windows::install::ops::autostart_command(std::path::Path::new(r"C:\Program Files\NeatSay\neatsay.exe"));
        assert_eq!(cmd, "\"C:\\Program Files\\NeatSay\\neatsay.exe\" --autostart");
    }
}
