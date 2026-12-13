//! Which agents can run on this computer, and the adapters NeatSay keeps for
//! them. Nothing here starts an agent; it only works out how one would start.

pub use crate::catalog::{AgentEntry, Launch};
use crate::catalog::expand_env;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AgentStatus {
    /// The agent itself is not installed.
    Missing,
    /// Its adapter needs Node.js, which was not found.
    NeedsNode,
    /// Its adapter is not prepared yet.
    AdapterMissing,
    Ready,
}

/// How to start an agent that speaks ACP on stdio.
#[derive(Debug, Clone, PartialEq)]
pub struct Launchable {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct Detected {
    pub status: AgentStatus,
    pub launch: Option<Launchable>,
    /// "user" (found on PATH) or "neatsay" (prepared by us), for adapters.
    pub adapter_source: Option<String>,
    pub requires_path: Option<PathBuf>,
}

/// Works out whether `entry` can run, given how to find a command by name.
pub fn detect(entry: &AgentEntry, root: &Path, find: impl Fn(&str) -> Option<PathBuf>) -> Detected {
    let missing = |requires_path| Detected { status: AgentStatus::Missing, launch: None, adapter_source: None, requires_path };
    let requires_path = match &entry.requires {
        Some(name) => match find(name) {
            Some(p) => Some(p),
            None => return missing(None),
        },
        None => None,
    };
    let env = expand_env(entry, requires_path.as_deref());
    let ready = |program: PathBuf, args: Vec<String>, source: Option<&str>| Detected {
        status: AgentStatus::Ready,
        launch: Some(Launchable { program, args, env: env.clone() }),
        adapter_source: source.map(str::to_string),
        requires_path: requires_path.clone(),
    };
    match &entry.launch {
        Launch::Command { program, args } => {
            let found = if entry.requires.as_deref() == Some(program.as_str()) {
                requires_path.clone()
            } else {
                find(program)
            };
            match found {
                Some(p) => ready(p, args.clone(), None),
                None => missing(requires_path.clone()),
            }
        }
        Launch::NpmAdapter { package, version, bin, args } => {
            if let Some(user_bin) = find(bin) {
                return ready(user_bin, args.clone(), Some("user"));
            }
            let not_ready = |status| Detected { status, launch: None, adapter_source: None, requires_path: requires_path.clone() };
            let Some(node) = find("node") else { return not_ready(AgentStatus::NeedsNode) };
            let pkg_dir = package_dir(root, &entry.id, package, version);
            match package_bin(&pkg_dir, bin).filter(|js| js.is_file()) {
                Some(js) => {
                    let mut all = vec![js.to_string_lossy().to_string()];
                    all.extend(args.iter().cloned());
                    ready(node, all, Some("neatsay"))
                }
                None => not_ready(AgentStatus::AdapterMissing),
            }
        }
    }
}

/// Where NeatSay installs one version of an agent's adapter.
pub fn install_dir(root: &Path, id: &str, version: &str) -> PathBuf {
    root.join(id).join(version)
}

fn package_dir(root: &Path, id: &str, package: &str, version: &str) -> PathBuf {
    let mut dir = install_dir(root, id, version).join("node_modules");
    for part in package.split('/') {
        dir.push(part);
    }
    dir
}

/// The script a package runs as `bin`, from its package.json.
pub fn package_bin(pkg_dir: &Path, bin: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(pkg_dir.join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let rel = match &json["bin"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Object(map) => map.get(bin)?.as_str()?.to_string(),
        _ => return None,
    };
    let mut path = pkg_dir.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        path.push(part);
    }
    Some(path)
}

/// The first non-empty line of `--version` output.
pub fn version_line(out: &str) -> Option<String> {
    out.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

/// Asks a program for its version; `None` if it does not answer within 3 s.
pub async fn probe_version(host: crate::ProcessHost, program: &Path) -> Option<String> {
    let mut cmd = (host.agent_command)(program, &["--version".to_string()]).ok()?;
    cmd.kill_on_drop(true).stdin(std::process::Stdio::null());
    let out = tokio::time::timeout(Duration::from_secs(3), cmd.output()).await.ok()?.ok()?;
    version_line(&String::from_utf8_lossy(&out.stdout))
}

/// Installs the adapter of `entry` under `root` with npm, then removes other
/// versions of it. `on_line` gets npm's output as it comes.
pub async fn prepare_adapter(
    host: crate::ProcessHost,
    root: &Path,
    entry: &AgentEntry,
    on_line: impl Fn(&str),
) -> Result<(), String> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let Launch::NpmAdapter { package, version, .. } = &entry.launch else {
        return Err("这个 Agent 不需要适配器".into());
    };
    let npm = (host.find_command)("npm").ok_or("没有找到 npm，请先安装 Node.js")?;
    let dir = install_dir(root, &entry.id, version);
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建目录: {e}"))?;
    let args: Vec<String> = [
        "install", "--prefix", &dir.to_string_lossy(), "--omit=optional", "--no-audit", "--no-fund",
        "--loglevel=error", &format!("{package}@{version}"),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut cmd = (host.agent_command)(&npm, &args)?;
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("无法运行 npm: {e}"))?;
    let _ = (host.adopt_child)(&child);
    let mut err_tail = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            on_line(&line);
            err_tail.push(line);
            if err_tail.len() > 5 {
                err_tail.remove(0);
            }
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("npm 安装失败：{}", err_tail.join(" ").trim()));
    }
    // Keep only this version.
    if let Ok(read) = std::fs::read_dir(root.join(&entry.id)) {
        for other in read.flatten() {
            if other.file_name().to_string_lossy() != version.as_str() {
                let _ = std::fs::remove_dir_all(other.path());
            }
        }
    }
    Ok(())
}

/// Deletes every prepared version of one agent's adapter.
pub fn remove_adapter(root: &Path, id: &str) -> Result<(), String> {
    let safe = Path::new(id).components().all(|c| matches!(c, Component::Normal(_)));
    if id.is_empty() || !safe {
        return Err("无效的 Agent".into());
    }
    match std::fs::remove_dir_all(root.join(id)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("删除失败: {e}")),
    }
}

/// Bytes used by all prepared adapters.
pub fn adapters_size_bytes(root: &Path) -> u64 {
    fn walk(p: &Path) -> u64 {
        let Ok(read) = std::fs::read_dir(p) else { return 0 };
        read.flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
                Err(_) => 0,
            })
            .sum()
    }
    walk(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::builtin_entries;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn entry(id: &str) -> AgentEntry {
        builtin_entries().into_iter().find(|e| e.id == id).unwrap()
    }

    fn finder(found: &[(&str, &str)]) -> impl Fn(&str) -> Option<PathBuf> {
        let map: HashMap<String, PathBuf> =
            found.iter().map(|(k, v)| (k.to_string(), PathBuf::from(v))).collect();
        move |name| map.get(name).cloned()
    }

    fn temp_root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neatsay-detect-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Lays out an installed adapter the way npm would.
    fn fake_install(root: &Path, e: &AgentEntry) -> PathBuf {
        let Launch::NpmAdapter { package, version, bin, .. } = &e.launch else { panic!() };
        let mut pkg = root.join(&e.id).join(version).join("node_modules");
        for part in package.split('/') {
            pkg.push(part);
        }
        std::fs::create_dir_all(pkg.join("dist")).unwrap();
        std::fs::write(pkg.join("package.json"), format!(r#"{{"name":"{package}","bin":{{"{bin}":"dist/index.js"}}}}"#)).unwrap();
        std::fs::write(pkg.join("dist").join("index.js"), "// adapter").unwrap();
        pkg.join("dist").join("index.js")
    }

    #[test]
    fn missing_body_is_missing() {
        let root = temp_root("missing");
        let d = detect(&entry("claude"), &root, finder(&[("node", "C:\\node\\node.exe")]));
        assert_eq!(d.status, AgentStatus::Missing);
        assert!(d.launch.is_none());
    }

    #[test]
    fn user_adapter_on_path_wins_over_managed() {
        let root = temp_root("user");
        let claude = entry("claude");
        fake_install(&root, &claude);
        let d = detect(&claude, &root, finder(&[
            ("claude", "C:\\bin\\claude.exe"),
            ("claude-agent-acp", "C:\\npm\\claude-agent-acp.cmd"),
            ("node", "C:\\node\\node.exe"),
        ]));
        assert_eq!(d.status, AgentStatus::Ready);
        assert_eq!(d.adapter_source.as_deref(), Some("user"));
        let l = d.launch.unwrap();
        assert_eq!(l.program, PathBuf::from("C:\\npm\\claude-agent-acp.cmd"));
        assert!(l.args.is_empty());
    }

    #[test]
    fn managed_adapter_ready_runs_with_node() {
        let root = temp_root("managed");
        let claude = entry("claude");
        let js = fake_install(&root, &claude);
        let d = detect(&claude, &root, finder(&[("claude", "C:\\bin\\claude.exe"), ("node", "C:\\node\\node.exe")]));
        assert_eq!(d.status, AgentStatus::Ready);
        assert_eq!(d.adapter_source.as_deref(), Some("neatsay"));
        let l = d.launch.unwrap();
        assert_eq!(l.program, PathBuf::from("C:\\node\\node.exe"));
        assert_eq!(l.args, vec![js.to_string_lossy().to_string()]);
    }

    #[test]
    fn env_carries_claude_path() {
        let root = temp_root("env");
        let claude = entry("claude");
        fake_install(&root, &claude);
        let d = detect(&claude, &root, finder(&[("claude", "C:\\bin\\claude.exe"), ("node", "C:\\node\\node.exe")]));
        assert_eq!(
            d.launch.unwrap().env,
            vec![("CLAUDE_CODE_EXECUTABLE".to_string(), "C:\\bin\\claude.exe".to_string())]
        );
        assert_eq!(d.requires_path, Some(PathBuf::from("C:\\bin\\claude.exe")));
    }

    #[test]
    fn no_node_and_no_adapter_needs_node() {
        let root = temp_root("nonode");
        let d = detect(&entry("pi"), &root, finder(&[("pi", "C:\\pi\\pi.cmd")]));
        assert_eq!(d.status, AgentStatus::NeedsNode);
    }

    #[test]
    fn node_but_no_adapter_is_adapter_missing() {
        let root = temp_root("noadapter");
        let d = detect(&entry("pi"), &root, finder(&[("pi", "C:\\pi\\pi.cmd"), ("node", "C:\\node\\node.exe")]));
        assert_eq!(d.status, AgentStatus::AdapterMissing);
    }

    #[test]
    fn command_entry_ready_when_body_found() {
        let root = temp_root("cmd");
        let d = detect(&entry("antigravity"), &root, finder(&[("agy", "C:\\agy\\agy.exe")]));
        assert_eq!(d.status, AgentStatus::Ready);
        let l = d.launch.unwrap();
        assert_eq!(l.program, PathBuf::from("C:\\agy\\agy.exe"));
        assert_eq!(l.args, vec!["acp".to_string()]);
        assert!(d.adapter_source.is_none());
    }

    #[test]
    fn command_entry_without_requires_uses_program() {
        let root = temp_root("custom");
        let mut e = entry("antigravity");
        e.requires = None;
        e.launch = Launch::Command { program: "mine".into(), args: vec!["--acp".into()] };
        assert_eq!(detect(&e, &root, finder(&[])).status, AgentStatus::Missing);
        let d = detect(&e, &root, finder(&[("mine", "D:\\mine.exe")]));
        assert_eq!(d.status, AgentStatus::Ready);
        assert_eq!(d.launch.unwrap().program, PathBuf::from("D:\\mine.exe"));
    }

    #[test]
    fn remove_adapter_deletes_only_that_id() {
        let root = temp_root("remove");
        fake_install(&root, &entry("claude"));
        fake_install(&root, &entry("pi"));
        remove_adapter(&root, "claude").unwrap();
        assert!(!root.join("claude").exists());
        assert!(root.join("pi").exists());
        remove_adapter(&root, "claude").unwrap(); // already gone is fine
        assert!(remove_adapter(&root, "../x").is_err());
    }

    #[test]
    fn size_counts_all_files() {
        let root = temp_root("size");
        assert_eq!(adapters_size_bytes(&root), 0);
        fake_install(&root, &entry("pi"));
        let expected = "// adapter".len() as u64
            + std::fs::metadata(root.join("pi/0.0.36/node_modules/pi-acp/package.json")).unwrap().len();
        assert_eq!(adapters_size_bytes(&root), expected);
        assert_eq!(adapters_size_bytes(&root.join("nope")), 0);
    }

    #[test]
    fn bin_path_reads_string_or_map_package_bin() {
        let root = temp_root("bin");
        let dir = root.join("p");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"bin":"cli.js"}"#).unwrap();
        assert_eq!(package_bin(&dir, "anything"), Some(dir.join("cli.js")));
        std::fs::write(dir.join("package.json"), r#"{"bin":{"a":"x/a.js","b":"x/b.js"}}"#).unwrap();
        assert_eq!(package_bin(&dir, "b"), Some(dir.join("x").join("b.js")));
        assert_eq!(package_bin(&dir, "c"), None);
    }

    #[test]
    fn first_version_line_is_kept() {
        assert_eq!(version_line("\n2.1.332 (Claude Code)\nmore\n"), Some("2.1.332 (Claude Code)".to_string()));
        assert_eq!(version_line("  \n"), None);
    }
}
