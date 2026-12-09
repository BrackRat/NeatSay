//! Windows-only installation code, shared with the setup exe in `src-installer/`
//! (which `#[path]`-includes `ops.rs`, so `ops.rs` must not use other `crate::` modules).

pub mod ops;
pub mod uninstaller;
