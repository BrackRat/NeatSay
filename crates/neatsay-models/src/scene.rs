//! Shared scene and screen-capture data types passed between platform and agents.

use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusKind {
    Editable,
    NotEditable,
    #[default]
    Unknown,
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

/// One monitor's pixels: its place on the virtual screen (physical px) and BGRA rows.
#[derive(Debug, Clone)]
pub struct ScreenShot {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// One frame of the pointer's on-screen tail: where it sits (physical px) and its
/// premultiplied BGRA rows.
#[derive(Debug, Clone)]
pub struct TrailLayer {
    pub left: i32,
    pub top: i32,
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
