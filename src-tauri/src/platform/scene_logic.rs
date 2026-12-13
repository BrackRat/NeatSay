//! Deciding from what UI Automation says about the focused element whether
//! the user is in a place to type. Kept OS-independent so it can be tested.
//!
//! Only sure cases are `NotEditable`; anything unclear is `Unknown`, which the
//! app treats like a text field (dictation), because starting an agent where
//! the user meant to type is far worse than the reverse.

use serde::Serialize;
use std::path::PathBuf;

// UIA control type ids (UIA_*ControlTypeId).
pub const BUTTON: i32 = 50000;
pub const EDIT: i32 = 50004;
pub const HYPERLINK: i32 = 50005;
pub const IMAGE: i32 = 50006;
pub const LIST_ITEM: i32 = 50007;
pub const LIST: i32 = 50008;
pub const MENU_ITEM: i32 = 50011;
pub const TREE: i32 = 50023;
pub const TREE_ITEM: i32 = 50024;
#[cfg(test)]
pub const CUSTOM: i32 = 50025;
pub const DOCUMENT: i32 = 50030;
#[cfg(test)]
pub const PANE: i32 = 50033;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusKind {
    Editable,
    NotEditable,
    #[default]
    Unknown,
}

/// What UI Automation reports about the focused element and its window.
/// `class_name` and `keyboard_focusable` are not used by `classify` yet; they
/// show in `Debug` output when a misclassified app is reported.
#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct FocusFacts {
    /// Class of the foreground top-level window.
    pub window_class: String,
    pub control_type: Option<i32>,
    pub class_name: String,
    pub has_text_pattern: bool,
    /// ValuePattern.IsReadOnly; `None` without a ValuePattern.
    pub value_read_only: Option<bool>,
    pub keyboard_focusable: bool,
    pub is_password: bool,
}

/// Where the hotkey was pressed.
#[derive(Debug, Clone, Default)]
pub struct SceneInfo {
    pub kind: FocusKind,
    pub window_title: String,
    /// The folder shown, in File Explorer or on the desktop.
    pub folder: Option<PathBuf>,
    pub selected_files: Vec<PathBuf>,
}

const SHELL_WINDOWS: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd"];
const NOT_TEXT: &[i32] = &[BUTTON, HYPERLINK, IMAGE, LIST_ITEM, LIST, MENU_ITEM, TREE, TREE_ITEM];

/// Of the Explorer views in one window (its tabs, with their names), the one
/// in front: the window title starts with its name. `None` when that is unclear.
pub fn pick_front_tab<T>(mut views: Vec<(T, String)>, title: &str) -> Option<T> {
    if views.len() == 1 {
        return views.pop().map(|(v, _)| v);
    }
    let fits = |name: &str| !name.is_empty() && (title == name || title.starts_with(&format!("{name} ")));
    let best = views.iter().filter(|(_, n)| fits(n)).map(|(_, n)| n.chars().count()).max()?;
    let mut matches: Vec<T> = views.into_iter().filter(|(_, n)| fits(n) && n.chars().count() == best).map(|(v, _)| v).collect();
    if matches.len() == 1 { matches.pop() } else { None }
}

pub fn classify(f: &FocusFacts) -> FocusKind {
    if f.is_password {
        return FocusKind::Editable;
    }
    let on_shell = SHELL_WINDOWS.contains(&f.window_class.as_str());
    match f.control_type {
        Some(EDIT) => match f.value_read_only {
            Some(true) => FocusKind::Unknown,
            _ => FocusKind::Editable,
        },
        Some(DOCUMENT) => match f.value_read_only {
            Some(false) => FocusKind::Editable,
            Some(true) => FocusKind::NotEditable,
            None => FocusKind::Unknown,
        },
        Some(ct) if NOT_TEXT.contains(&ct) && !f.has_text_pattern => FocusKind::NotEditable,
        _ if on_shell && !f.has_text_pattern => FocusKind::NotEditable,
        _ => FocusKind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_named_in_the_window_title_is_in_front() {
        // Explorer tabs share one window; its title starts with the front tab's name.
        let tabs = || vec![(1, "LLM_Models".to_string()), (2, "testcase".to_string())];
        assert_eq!(pick_front_tab(tabs(), "testcase 和 1 个其他选项卡 - 文件资源管理器"), Some(2));
        assert_eq!(pick_front_tab(tabs(), "LLM_Models and 1 other tab - File Explorer"), Some(1));
        // A name that is the start of another name: the longer one that fits wins.
        let nested = vec![(1, "test".to_string()), (2, "test case".to_string())];
        assert_eq!(pick_front_tab(nested, "test case - 文件资源管理器"), Some(2));
        // A lone tab is the one, whatever the title.
        assert_eq!(pick_front_tab(vec![(7, "x".to_string())], ""), Some(7));
        // Two tabs with the same name, or no match: unknown rather than a wrong folder.
        let same = vec![(1, "新建文件夹".to_string()), (2, "新建文件夹".to_string())];
        assert_eq!(pick_front_tab(same, "新建文件夹 和 1 个其他选项卡 - 文件资源管理器"), None);
        assert_eq!(pick_front_tab(tabs(), "下载 - 文件资源管理器"), None);
    }

    fn facts(window_class: &str, control_type: Option<i32>) -> FocusFacts {
        FocusFacts {
            window_class: window_class.into(),
            control_type,
            class_name: String::new(),
            has_text_pattern: false,
            value_read_only: None,
            keyboard_focusable: true,
            is_password: false,
        }
    }

    #[test]
    fn desktop_icon_is_not_editable() {
        assert_eq!(classify(&facts("Progman", Some(LIST_ITEM))), FocusKind::NotEditable);
        assert_eq!(classify(&facts("WorkerW", Some(LIST))), FocusKind::NotEditable);
        // The desktop window itself with no useful element.
        assert_eq!(classify(&facts("Progman", None)), FocusKind::NotEditable);
    }

    #[test]
    fn taskbar_is_not_editable() {
        assert_eq!(classify(&facts("Shell_TrayWnd", Some(BUTTON))), FocusKind::NotEditable);
    }

    #[test]
    fn desktop_rename_box_is_editable() {
        let mut f = facts("Progman", Some(EDIT));
        f.value_read_only = Some(false);
        assert_eq!(classify(&f), FocusKind::Editable);
    }

    #[test]
    fn explorer_list_item_is_not_editable() {
        assert_eq!(classify(&facts("CabinetWClass", Some(LIST_ITEM))), FocusKind::NotEditable);
        assert_eq!(classify(&facts("CabinetWClass", Some(TREE_ITEM))), FocusKind::NotEditable);
    }

    #[test]
    fn explorer_address_edit_is_editable() {
        let mut f = facts("CabinetWClass", Some(EDIT));
        f.value_read_only = Some(false);
        f.has_text_pattern = true;
        assert_eq!(classify(&f), FocusKind::Editable);
    }

    #[test]
    fn read_only_edit_is_unknown_not_agent() {
        // A read-only Edit is rare and ambiguous (log views, some chat inputs report oddly).
        let mut f = facts("Notepad", Some(EDIT));
        f.value_read_only = Some(true);
        assert_eq!(classify(&f), FocusKind::Unknown);
    }

    #[test]
    fn browser_page_document_readonly_is_not_editable() {
        let mut f = facts("Chrome_WidgetWin_1", Some(DOCUMENT));
        f.value_read_only = Some(true);
        f.has_text_pattern = true;
        assert_eq!(classify(&f), FocusKind::NotEditable);
    }

    #[test]
    fn editable_document_is_editable() {
        let mut f = facts("OpusApp", Some(DOCUMENT));
        f.value_read_only = Some(false);
        f.has_text_pattern = true;
        assert_eq!(classify(&f), FocusKind::Editable);
    }

    #[test]
    fn document_without_value_pattern_is_unknown() {
        let mut f = facts("Chrome_WidgetWin_1", Some(DOCUMENT));
        f.has_text_pattern = true;
        assert_eq!(classify(&f), FocusKind::Unknown);
    }

    #[test]
    fn browser_input_is_editable() {
        let mut f = facts("Chrome_WidgetWin_1", Some(EDIT));
        f.has_text_pattern = true;
        assert_eq!(classify(&f), FocusKind::Editable);
    }

    #[test]
    fn button_link_image_menu_are_not_editable() {
        for ct in [BUTTON, HYPERLINK, IMAGE, MENU_ITEM, LIST, LIST_ITEM, TREE, TREE_ITEM] {
            assert_eq!(classify(&facts("SomeApp", Some(ct))), FocusKind::NotEditable, "{ct}");
        }
    }

    #[test]
    fn wechat_pane_is_unknown() {
        assert_eq!(classify(&facts("WeChatMainWndForPC", Some(PANE))), FocusKind::Unknown);
        assert_eq!(classify(&facts("Qt51514QWindowIcon", Some(CUSTOM))), FocusKind::Unknown);
    }

    #[test]
    fn element_with_text_pattern_is_never_not_editable() {
        // A focusable list item with a TextPattern may be an inline editor.
        let mut f = facts("SomeApp", Some(LIST_ITEM));
        f.has_text_pattern = true;
        assert_eq!(classify(&f), FocusKind::Unknown);
    }

    #[test]
    fn password_is_editable() {
        let mut f = facts("SomeApp", Some(EDIT));
        f.is_password = true;
        f.value_read_only = Some(true);
        assert_eq!(classify(&f), FocusKind::Editable);
    }

    #[test]
    fn no_focus_is_unknown() {
        assert_eq!(classify(&facts("SomeApp", None)), FocusKind::Unknown);
        assert_eq!(classify(&facts("", None)), FocusKind::Unknown);
    }
}
