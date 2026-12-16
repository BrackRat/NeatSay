//! OS-independent parts of finding and starting agent programs.

use std::path::{Path, PathBuf};

/// `first` then `then`, empty entries dropped, later duplicates (ignoring case
/// and a trailing separator) dropped.
pub fn merge_paths(first: &[&str], then: &[&str]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for entry in first.iter().chain(then.iter()) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let key = entry.trim_end_matches(['\\', '/']).to_lowercase();
        if seen.insert(key) {
            out.push(entry.to_string());
        }
    }
    out
}

/// Replaces `%NAME%` with `lookup(NAME)`; unknown names and lone `%` stay as written.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn expand_percent_vars(s: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match lookup(name) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The first `<dir>/<name><ext>` that is a file, trying dirs in order and, per
/// dir, the extensions in order. A name that already has an extension is
/// looked up as written.
pub fn find_in_dirs(name: &str, dirs: &[PathBuf], exts: &[&str]) -> Option<PathBuf> {
    let has_ext = Path::new(name).extension().is_some();
    for dir in dirs {
        if has_ext {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
            continue;
        }
        for ext in exts {
            let p = dir.join(format!("{name}{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn merge_paths_dedupes_case_insensitively_and_keeps_order() {
        let merged = merge_paths(
            &["C:\\Tools", "", "c:\\node\\"],
            &["C:\\tools", "D:\\bin", "C:\\Node"],
        );
        assert_eq!(merged, ["C:\\Tools", "c:\\node\\", "D:\\bin"]);
    }

    #[test]
    fn percent_vars_expand_from_lookup() {
        let lookup = |k: &str| match k.to_ascii_uppercase().as_str() {
            "USERPROFILE" => Some("C:\\Users\\a".to_string()),
            _ => None,
        };
        assert_eq!(expand_percent_vars("%UserProfile%\\bin;%NOPE%\\x", lookup), "C:\\Users\\a\\bin;%NOPE%\\x");
        assert_eq!(expand_percent_vars("100%", lookup), "100%");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neatsay-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn find_prefers_exe_over_cmd() {
        let d = temp_dir("exe");
        std::fs::write(d.join("pi.cmd"), "").unwrap();
        std::fs::write(d.join("pi.exe"), "").unwrap();
        let found = find_in_dirs("pi", &[d.clone()], &[".exe", ".cmd", ""]);
        assert_eq!(found, Some(d.join("pi.exe")));
        let only_cmd = find_in_dirs("pi", &[d.clone()], &[".cmd", ""]);
        assert_eq!(only_cmd, Some(d.join("pi.cmd")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn find_searches_dirs_in_order_and_skips_directories() {
        let a = temp_dir("a");
        let b = temp_dir("b");
        std::fs::create_dir_all(a.join("agy.exe")).unwrap(); // a directory, not a program
        std::fs::write(b.join("agy.exe"), "").unwrap();
        assert_eq!(find_in_dirs("agy", &[a.clone(), b.clone()], &[".exe"]), Some(b.join("agy.exe")));
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn find_returns_none_when_missing() {
        let d = temp_dir("none");
        assert_eq!(find_in_dirs("codex", &[d.clone()], &[".exe", ".cmd", ""]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn name_with_extension_is_taken_as_is() {
        let d = temp_dir("ext");
        std::fs::write(d.join("npm.cmd"), "").unwrap();
        assert_eq!(find_in_dirs("npm.cmd", &[d.clone()], &[".exe", ".cmd", ""]), Some(d.join("npm.cmd")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
