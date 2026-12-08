//! Self-update: signed manifest, payload download, apply when idle.

pub mod manifest;
pub mod payload;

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
