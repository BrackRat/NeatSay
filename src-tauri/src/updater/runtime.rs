//! Background update checks, downloads, status and the update commands.

use super::manifest::{is_newer, latest_release, verify_manifest, Manifest, Release};
use super::payload::verify_and_decode;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

pub const DEFAULT_MANIFEST_URL: &str = "https://dl.neatsay.app/releases.json";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    Idle,
    Checking,
    Available,
    Downloading,
    Ready,
    Error,
}

#[derive(Clone, Serialize, Debug)]
pub struct UpdateStatus {
    pub current_version: String,
    /// Only set when it is newer than the running version.
    pub latest_version: Option<String>,
    pub phase: UpdatePhase,
    pub progress: Option<u8>,
    pub error: Option<String>,
    pub whats_new_from: Option<String>,
}

pub struct UpdaterState {
    pub dir: PathBuf,
    pub status: Mutex<UpdateStatus>,
    pub manifest: Mutex<Option<Manifest>>,
    /// (version, path of the verified, decompressed exe).
    pub ready_exe: Mutex<Option<(String, PathBuf)>>,
    /// Failed apply attempts since start; auto-apply stops at 3.
    pub failures: AtomicU32,
    /// Serializes checks and downloads.
    pub work: tokio::sync::Mutex<()>,
}

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(60);
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const CHUNK_TIMEOUT: Duration = Duration::from_secs(60);

// ---- pure helpers -------------------------------------------------------

pub fn manifest_url() -> String {
    std::env::var("NEATSAY_UPDATE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_string())
}

pub fn with_cache_buster(url: &str, t: u128) -> String {
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}t={t}")
}

/// (latest_version, phase) once a manifest has been read.
pub fn status_after_check(current: &str, m: &Manifest) -> (Option<String>, UpdatePhase) {
    if is_newer(&m.latest, current) {
        (Some(m.latest.clone()), UpdatePhase::Available)
    } else {
        (None, UpdatePhase::Idle)
    }
}

/// A failed background check keeps what the user already sees; only a check
/// the user asked for shows the error.
pub fn background_error_phase(prev: UpdatePhase, user_initiated: bool) -> UpdatePhase {
    if user_initiated {
        UpdatePhase::Error
    } else if prev == UpdatePhase::Checking {
        UpdatePhase::Idle
    } else {
        prev
    }
}

// ---- state --------------------------------------------------------------

impl UpdaterState {
    pub fn new(dir: PathBuf, whats_new_from: Option<String>) -> Self {
        Self {
            dir,
            status: Mutex::new(UpdateStatus {
                current_version: CURRENT_VERSION.to_string(),
                latest_version: None,
                phase: UpdatePhase::Idle,
                progress: None,
                error: None,
                whats_new_from,
            }),
            manifest: Mutex::new(None),
            ready_exe: Mutex::new(None),
            failures: AtomicU32::new(0),
            work: tokio::sync::Mutex::new(()),
        }
    }

    fn manifest_cache(&self) -> (PathBuf, PathBuf) {
        (self.dir.join("releases.json"), self.dir.join("releases.json.sig"))
    }

    /// Loads the last verified manifest from disk and any update already
    /// downloaded for it, so notes and "ready" survive a restart offline.
    pub fn load_cache(&self) {
        let Some(key) = super::public_key() else { return };
        let (json_path, sig_path) = self.manifest_cache();
        let (Ok(bytes), Ok(sig)) = (std::fs::read(&json_path), std::fs::read_to_string(&sig_path)) else {
            return;
        };
        let Ok(m) = verify_manifest(&bytes, &sig, &key) else { return };
        let (latest, mut phase) = status_after_check(CURRENT_VERSION, &m);
        if let Some(v) = &latest {
            let exe = self.dir.join(format!("{v}.exe"));
            if exe.is_file() {
                *self.ready_exe.lock().unwrap() = Some((v.clone(), exe));
                phase = UpdatePhase::Ready;
            }
        }
        *self.manifest.lock().unwrap() = Some(m);
        let mut s = self.status.lock().unwrap();
        s.latest_version = latest;
        s.phase = phase;
    }

    pub fn snapshot(&self) -> UpdateStatus {
        self.status.lock().unwrap().clone()
    }
}

pub fn log(state: &UpdaterState, msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(&state.dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(state.dir.join("updater.log"))
    {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

pub fn set_status(app: &AppHandle, f: impl FnOnce(&mut UpdateStatus)) {
    let state = app.state::<UpdaterState>();
    let snapshot = {
        let mut s = state.status.lock().unwrap();
        f(&mut s);
        s.clone()
    };
    let _ = app.emit("update-status", &snapshot);
}

// ---- network ------------------------------------------------------------

fn client() -> Result<reqwest::Client, String> {
    static CLIENT: std::sync::OnceLock<Result<reqwest::Client, String>> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(concat!("NeatSay/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(10))
                .build()
                .map_err(|e| format!("网络客户端初始化失败: {e}"))
        })
        .clone()
}

async fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = client()?
        .get(url)
        .header("Cache-Control", "no-cache")
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| format!("网络请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("服务器返回 {}", resp.status()));
    }
    resp.bytes().await.map(|b| b.to_vec()).map_err(|e| format!("读取失败: {e}"))
}

async fn fetch_manifest(url: &str, key: &[u8; 32]) -> Result<(Manifest, Vec<u8>, String), String> {
    let attempt = |url: String| async move {
        let bytes = get_bytes(&url).await?;
        let sig_url = match url.split_once('?') {
            Some((base, q)) => format!("{base}.sig?{q}"),
            None => format!("{url}.sig"),
        };
        let sig = String::from_utf8(get_bytes(&sig_url).await?).map_err(|_| "签名格式错误".to_string())?;
        let m = verify_manifest(&bytes, &sig, key)?;
        Ok::<_, String>((m, bytes, sig))
    };
    match attempt(url.to_string()).await {
        Ok(ok) => Ok(ok),
        // The manifest and its signature are cached separately; right after a
        // release one may be stale. Retry once past the cache.
        Err(_) => {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            attempt(with_cache_buster(url, t)).await
        }
    }
}

// ---- check & download ---------------------------------------------------

pub async fn check_now(app: &AppHandle, user_initiated: bool) -> UpdateStatus {
    let state = app.state::<UpdaterState>();
    let _guard = state.work.lock().await;
    let Some(key) = super::public_key() else {
        if user_initiated {
            set_status(app, |s| {
                s.phase = UpdatePhase::Error;
                s.error = Some("更新未配置".to_string());
            });
        }
        return state.snapshot();
    };
    let prev = state.snapshot().phase;
    set_status(app, |s| {
        s.phase = UpdatePhase::Checking;
        s.error = None;
    });
    match fetch_manifest(&manifest_url(), &key).await {
        Ok((m, bytes, sig)) => {
            let (json_path, sig_path) = state.manifest_cache();
            let _ = std::fs::create_dir_all(&state.dir);
            let _ = std::fs::write(json_path, &bytes);
            let _ = std::fs::write(sig_path, &sig);
            let (latest, mut phase) = status_after_check(CURRENT_VERSION, &m);
            let ready_matches = matches!(
                (&*state.ready_exe.lock().unwrap(), &latest),
                (Some((rv, p)), Some(l)) if rv == l && p.is_file()
            );
            if ready_matches {
                phase = UpdatePhase::Ready;
            }
            *state.manifest.lock().unwrap() = Some(m);
            set_status(app, |s| {
                s.latest_version = latest;
                s.phase = phase;
                s.progress = None;
            });
        }
        Err(e) => {
            log(&state, &format!("check failed: {e}"));
            set_status(app, |s| {
                s.phase = background_error_phase(prev, user_initiated);
                s.error = if user_initiated { Some(e) } else { None };
            });
        }
    }
    state.snapshot()
}

/// Downloads and verifies the latest release; returns the decompressed exe.
pub async fn download_latest(app: &AppHandle) -> Result<PathBuf, String> {
    let state = app.state::<UpdaterState>();
    let _guard = state.work.lock().await;
    let release: Release = {
        let m = state.manifest.lock().unwrap();
        let m = m.as_ref().ok_or("尚未获取更新信息")?;
        let r = latest_release(m).ok_or("更新清单中缺少最新版本")?;
        if !is_newer(&r.version, CURRENT_VERSION) {
            return Err("已是最新版本".to_string());
        }
        r.clone()
    };
    if let Some((v, p)) = state.ready_exe.lock().unwrap().clone() {
        if v == release.version && p.is_file() {
            return Ok(p);
        }
    }

    let br_path = state.dir.join(format!("{}.br", release.version));
    let exe_path = state.dir.join(format!("{}.exe", release.version));
    let result = download_and_verify(app, &release, &br_path, &exe_path).await;
    let _ = std::fs::remove_file(&br_path);
    match result {
        Ok(()) => {
            *state.ready_exe.lock().unwrap() = Some((release.version.clone(), exe_path.clone()));
            set_status(app, |s| {
                s.phase = UpdatePhase::Ready;
                s.progress = None;
            });
            log(&state, &format!("ready {}", release.version));
            Ok(exe_path)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&exe_path);
            log(&state, &format!("download failed: {e}"));
            set_status(app, |s| {
                s.phase = UpdatePhase::Available;
                s.progress = None;
            });
            Err(e)
        }
    }
}

async fn download_and_verify(
    app: &AppHandle,
    release: &Release,
    br_path: &std::path::Path,
    exe_path: &std::path::Path,
) -> Result<(), String> {
    std::fs::create_dir_all(br_path.parent().unwrap()).map_err(|e| format!("无法创建更新目录: {e}"))?;
    set_status(app, |s| {
        s.phase = UpdatePhase::Downloading;
        s.progress = Some(0);
        s.error = None;
    });
    let mut resp = client()?
        .get(&release.payload.url)
        .send()
        .await
        .map_err(|e| format!("下载失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("下载失败：服务器返回 {}", resp.status()));
    }
    let total = release.payload.size.max(1);
    let mut buf: Vec<u8> = Vec::with_capacity(release.payload.size as usize);
    let mut last_pct = 0u8;
    loop {
        let chunk = tokio::time::timeout(CHUNK_TIMEOUT, resp.chunk())
            .await
            .map_err(|_| "下载超时".to_string())?
            .map_err(|e| format!("下载中断: {e}"))?;
        let Some(chunk) = chunk else { break };
        buf.extend_from_slice(&chunk);
        if buf.len() as u64 > release.payload.size {
            return Err("更新包大小不符".to_string());
        }
        let pct = ((buf.len() as u64 * 100) / total).min(100) as u8;
        if pct > last_pct {
            last_pct = pct;
            set_status(app, |s| s.progress = Some(pct));
        }
    }
    std::fs::write(br_path, &buf).map_err(|e| format!("无法保存更新包: {e}"))?;
    let exe = verify_and_decode(&buf, &release.payload)?;
    std::fs::write(exe_path, exe).map_err(|e| format!("无法保存更新: {e}"))?;
    Ok(())
}

pub fn spawn_update_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            let status = check_now(&app, false).await;
            let auto = app.state::<Arc<crate::SharedState>>().config.lock().unwrap().auto_update;
            if auto && status.phase == UpdatePhase::Available {
                let _ = download_latest(&app).await;
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

// ---- commands -----------------------------------------------------------

#[tauri::command]
pub fn get_update_status(state: State<'_, UpdaterState>) -> UpdateStatus {
    state.snapshot()
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateStatus, String> {
    Ok(check_now(&app, true).await)
}

#[tauri::command]
pub fn get_release_notes(state: State<'_, UpdaterState>) -> Vec<Release> {
    state
        .manifest
        .lock()
        .unwrap()
        .as_ref()
        .map(|m| m.releases.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn ack_whats_new(app: AppHandle) {
    set_status(&app, |s| s.whats_new_from = None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::manifest::{PayloadInfo, ReleaseNotes};

    fn manifest(latest: &str) -> Manifest {
        Manifest {
            schema: 1,
            latest: latest.into(),
            releases: vec![Release {
                version: latest.into(),
                date: "2026-12-20".into(),
                notes: ReleaseNotes::default(),
                payload: PayloadInfo { url: String::new(), size: 0, sha256: String::new() },
            }],
        }
    }

    #[test]
    fn status_after_check_reports_newer_version() {
        assert_eq!(
            status_after_check("0.2.0", &manifest("0.3.0")),
            (Some("0.3.0".to_string()), UpdatePhase::Available)
        );
    }

    #[test]
    fn status_after_check_idle_when_current() {
        assert_eq!(status_after_check("0.3.0", &manifest("0.3.0")), (None, UpdatePhase::Idle));
        assert_eq!(status_after_check("0.4.0", &manifest("0.3.0")), (None, UpdatePhase::Idle));
    }

    #[test]
    fn check_failure_is_silent_when_background() {
        assert_eq!(background_error_phase(UpdatePhase::Available, false), UpdatePhase::Available);
        assert_eq!(background_error_phase(UpdatePhase::Ready, false), UpdatePhase::Ready);
        assert_eq!(background_error_phase(UpdatePhase::Checking, false), UpdatePhase::Idle);
        assert_eq!(background_error_phase(UpdatePhase::Idle, true), UpdatePhase::Error);
    }

    #[test]
    fn manifest_url_honors_env() {
        std::env::remove_var("NEATSAY_UPDATE_URL");
        assert_eq!(manifest_url(), DEFAULT_MANIFEST_URL);
        std::env::set_var("NEATSAY_UPDATE_URL", "http://127.0.0.1:8787/releases.json");
        assert_eq!(manifest_url(), "http://127.0.0.1:8787/releases.json");
        std::env::remove_var("NEATSAY_UPDATE_URL");
    }

    #[test]
    fn cache_busted_url_appends_query() {
        assert_eq!(with_cache_buster("https://x/releases.json", 42), "https://x/releases.json?t=42");
        assert_eq!(with_cache_buster("https://x/r.json?a=1", 42), "https://x/r.json?a=1&t=42");
    }
}
