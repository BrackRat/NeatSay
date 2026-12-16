//! OS-independent selection helpers (UTF-16 range slicing, fallback eligibility,
//! line-break normalization) so macOS selection logic can be unit-tested on any OS.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

/// Slices `text` by a Cocoa/CoreFoundation `CFRange` (UTF-16 code-unit `location`
/// and `length`). Returns `None` if out of bounds, invalid UTF-16, or blank.
pub fn slice_utf16_range(text: &str, location: isize, length: isize) -> Option<String> {
    if location < 0 || length <= 0 {
        return None;
    }
    let start = location as usize;
    let end = start.checked_add(length as usize)?;
    let utf16: Vec<u16> = text.encode_utf16().collect();
    if end > utf16.len() {
        return None;
    }
    let sliced = String::from_utf16(&utf16[start..end]).ok()?;
    (!sliced.trim().is_empty()).then_some(sliced)
}

/// Returns `true` when macOS Accessibility identifies the focused element as a
/// password field. Selection reading must never touch password fields.
pub fn is_password_ax(role: Option<&str>, subrole: Option<&str>) -> bool {
    role == Some("AXSecureTextField") || subrole == Some("AXSecureTextField")
}

/// Roles that are clearly non-text chrome (buttons, menus, file lists, etc.)
/// where simulating `Cmd+C` would either beep or copy non-text items.
const NON_TEXT_ROLES: &[&str] = &[
    "AXButton",
    "AXLink",
    "AXImage",
    "AXMenuItem",
    "AXMenuBarItem",
    "AXList",
    "AXRow",
    "AXOutline",
    "AXCell",
    "AXIcon",
    "AXBrowser",
    "AXToolbar",
    "AXTabGroup",
];

/// Decides whether it is safe to fall back to a clipboard-preserving `Cmd+C`
/// when pure Accessibility attributes returned no selected text.
///
/// Allows editors, web areas, and custom containers (`AXGroup`, `AXScrollArea`,
/// `AXWebArea`, `AXUnknown`, or `None`) used by Electron/Qt apps like QQ and WeChat,
/// while blocking password fields, Finder, non-text UI, and apps whose `Edit -> Copy`
/// menu item is explicitly disabled.
pub fn clipboard_fallback_allowed(
    bundle_id: Option<&str>,
    role: Option<&str>,
    subrole: Option<&str>,
    copy_menu_enabled: Option<bool>,
) -> bool {
    if is_password_ax(role, subrole) {
        return false;
    }
    if bundle_id.is_some_and(|b| b.eq_ignore_ascii_case("com.apple.finder")) {
        return false;
    }
    if copy_menu_enabled == Some(false) {
        return false;
    }
    if role.is_some_and(|r| NON_TEXT_ROLES.contains(&r)) {
        return false;
    }
    true
}

/// Editors differ in how they report line breaks; compare without that difference.
pub fn normalize_line_breaks(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_ascii_cjk_and_emoji_by_utf16_units() {
        assert_eq!(slice_utf16_range("hello world", 6, 5).as_deref(), Some("world"));
        assert_eq!(slice_utf16_range("明天下午三点开会", 2, 4).as_deref(), Some("下午三点"));
        // 😀 is 2 UTF-16 code units (surrogate pair).
        assert_eq!(slice_utf16_range("hi😀你好", 2, 4).as_deref(), Some("😀你好"));
        // Splitting inside a surrogate pair returns None rather than panicking.
        assert_eq!(slice_utf16_range("hi😀你好", 2, 1), None);
    }

    #[test]
    fn rejects_empty_blank_or_out_of_bounds_ranges() {
        assert_eq!(slice_utf16_range("abc", -1, 2), None);
        assert_eq!(slice_utf16_range("abc", 0, 0), None);
        assert_eq!(slice_utf16_range("abc", 2, 5), None);
        assert_eq!(slice_utf16_range("a   b", 1, 3), None);
    }

    #[test]
    fn password_and_finder_never_use_clipboard_fallback() {
        assert!(!clipboard_fallback_allowed(
            Some("com.tencent.xinWeChat"),
            Some("AXSecureTextField"),
            None,
            Some(true),
        ));
        assert!(!clipboard_fallback_allowed(
            Some("com.tencent.qq"),
            Some("AXTextField"),
            Some("AXSecureTextField"),
            Some(true),
        ));
        assert!(!clipboard_fallback_allowed(
            Some("com.apple.finder"),
            Some("AXGroup"),
            None,
            Some(true),
        ));
    }

    #[test]
    fn disabled_copy_menu_and_non_text_roles_skip_clipboard_fallback() {
        assert!(!clipboard_fallback_allowed(
            Some("com.apple.Notes"),
            Some("AXTextArea"),
            None,
            Some(false),
        ));
        assert!(!clipboard_fallback_allowed(
            Some("com.tencent.qq"),
            Some("AXButton"),
            None,
            Some(true),
        ));
        assert!(!clipboard_fallback_allowed(
            Some("com.tencent.xinWeChat"),
            Some("AXRow"),
            None,
            None,
        ));
    }

    #[test]
    fn qq_and_wechat_custom_containers_allow_clipboard_fallback() {
        // Electron (QQ) / Qt (WeChat) often report AXGroup, AXScrollArea, AXWebArea, or None.
        for role in [Some("AXGroup"), Some("AXScrollArea"), Some("AXWebArea"), Some("AXTextArea"), None] {
            assert!(clipboard_fallback_allowed(
                Some("com.tencent.xinWeChat"),
                role,
                None,
                Some(true),
            ));
            assert!(clipboard_fallback_allowed(
                Some("com.tencent.qq"),
                role,
                None,
                None,
            ));
        }
    }

    #[test]
    fn line_breaks_compare_equal() {
        assert_eq!(normalize_line_breaks("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }
}
