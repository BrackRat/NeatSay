//! App icons for the style chip, the per-app rules and history: extracted
//! once per exe, kept as PNG in memory and under `<data>/icons/`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use base64::Engine;

/// Windows gives BGRA; PNG wants RGBA. Icons with no alpha at all are opaque.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn bgra_to_rgba(px: &mut [u8]) {
    let no_alpha = px.chunks_exact(4).all(|p| p[3] == 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        if no_alpha {
            p[3] = 255;
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn data_url(png: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

/// Only plain app identifiers (e.g. `wechat.exe` on Windows or `com.apple.safari` on macOS)
/// become cache file names — reject paths and traversal segments.
fn safe_name(exe: &str) -> bool {
    !exe.is_empty()
        && !exe.contains(['/', '\\', ':'])
        && !exe.starts_with('.')
        && !exe.contains("..")
}

pub struct IconCache {
    dir: PathBuf,
    /// exe → data URL; `None` remembers "this exe has no icon" for the session.
    mem: Mutex<HashMap<String, Option<String>>>,
}

impl IconCache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, mem: Mutex::new(HashMap::new()) }
    }

    fn file(&self, exe: &str) -> PathBuf {
        self.dir.join(format!("{exe}.png"))
    }

    pub fn store(&self, exe: &str, png: &[u8]) {
        if !safe_name(exe) {
            return;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(self.file(exe), png);
        self.mem.lock().unwrap().insert(exe.to_string(), Some(data_url(png)));
    }

    /// Cached icon only: memory, then disk. Never extracts.
    pub fn get(&self, exe: &str) -> Option<String> {
        if !safe_name(exe) {
            return None;
        }
        if let Some(hit) = self.mem.lock().unwrap().get(exe) {
            return hit.clone();
        }
        let url = std::fs::read(self.file(exe)).ok().map(|png| data_url(&png));
        if url.is_some() {
            self.mem.lock().unwrap().insert(exe.to_string(), url.clone());
        }
        url
    }

    /// Cached icon, or extract it from the exe at `path` and cache it.
    pub fn get_or_extract(&self, exe: &str, path: &str) -> Option<String> {
        if let Some(url) = self.get(exe) {
            return Some(url);
        }
        if !safe_name(exe) || self.mem.lock().unwrap().contains_key(exe) {
            return None;
        }
        match crate::platform::app_icon_png(path) {
            Some(png) => {
                self.store(exe, &png);
                Some(data_url(&png))
            }
            None => {
                self.mem.lock().unwrap().insert(exe.to_string(), None);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_becomes_rgba_and_keeps_alpha() {
        let mut px = vec![10, 20, 30, 128, 1, 2, 3, 0];
        bgra_to_rgba(&mut px);
        assert_eq!(px, vec![30, 20, 10, 128, 3, 2, 1, 0]);
    }

    #[test]
    fn icon_without_alpha_channel_becomes_opaque() {
        // Old icons leave every alpha byte at 0; showing them fully transparent hides them.
        let mut px = vec![10, 20, 30, 0, 1, 2, 3, 0];
        bgra_to_rgba(&mut px);
        assert_eq!(px, vec![30, 20, 10, 255, 3, 2, 1, 255]);
    }

    #[test]
    fn encodes_png() {
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 128]).expect("encode");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn data_url_is_base64_png() {
        assert_eq!(data_url(b"abc"), "data:image/png;base64,YWJj");
    }

    #[test]
    fn cache_reads_back_from_disk() {
        let dir = std::env::temp_dir().join(format!("neatsay-icons-{}", uuid::Uuid::new_v4()));
        let png = encode_png(1, 1, &[0, 0, 0, 255]).unwrap();
        IconCache::new(dir.clone()).store("wechat.exe", &png);
        // A fresh cache (as after a restart) finds it on disk.
        let fresh = IconCache::new(dir.clone());
        assert_eq!(fresh.get("wechat.exe"), Some(data_url(&png)));
        assert_eq!(fresh.get("code.exe"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cache_ignores_unsafe_names() {
        let dir = std::env::temp_dir().join(format!("neatsay-icons-{}", uuid::Uuid::new_v4()));
        let cache = IconCache::new(dir.clone());
        cache.store("..\\evil.exe", b"x");
        assert_eq!(cache.get("..\\evil.exe"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
