//! Self-update: signed manifest, payload download, apply when idle.

pub mod apply;
pub mod manifest;
pub mod payload;
pub mod runtime;

/// The release signing public key, or `None` until `pnpm release keygen` has run.
pub fn public_key() -> Option<[u8; 32]> {
    use base64::Engine;
    let text = include_str!("public_key.txt").trim();
    if text.is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .ok()?
        .try_into()
        .ok()
}

/// On startup: which old version to show "what's new" from, and whether
/// `last_seen_version` must be rewritten to `current`.
pub fn whats_new_from(last_seen: &str, current: &str) -> (Option<String>, bool) {
    let last_seen = last_seen.trim();
    if last_seen == current {
        return (None, false);
    }
    if manifest::is_newer(current, last_seen) {
        return (Some(last_seen.to_string()), true);
    }
    // Fresh install, downgrade or unreadable value: record silently.
    (None, true)
}

#[cfg(test)]
mod whats_new_tests {
    use super::*;

    #[test]
    fn whats_new_fresh_install_records_version_silently() {
        assert_eq!(whats_new_from("", "0.3.0"), (None, true));
    }

    #[test]
    fn whats_new_after_upgrade_shows_from_old_version() {
        assert_eq!(whats_new_from("0.2.0", "0.3.0"), (Some("0.2.0".to_string()), true));
    }

    #[test]
    fn whats_new_same_version_does_nothing() {
        assert_eq!(whats_new_from("0.3.0", "0.3.0"), (None, false));
    }

    #[test]
    fn whats_new_downgrade_or_garbage_resets_silently() {
        assert_eq!(whats_new_from("0.4.0", "0.3.0"), (None, true));
        assert_eq!(whats_new_from("abc", "0.3.0"), (None, true));
    }
}
