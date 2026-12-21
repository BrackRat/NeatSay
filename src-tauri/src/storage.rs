use crate::models::{AppConfig, DailyStat, HistoryItem, ProviderId, RecordStatus};
use chrono::{DateTime, Duration, Local, Timelike, Utc};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SAVED_RECORDINGS: usize = 30;
const ENC_MAGIC: &[u8] = b"NSENC1";
const ENTROPY_SECRETS: &[u8] = b"NeatSay.Secrets.v1";
const ENTROPY_HISTORY: &[u8] = b"NeatSay.History.v1";
const ENTROPY_DICTIONARY: &[u8] = b"NeatSay.Dictionary.v1";
const ENTROPY_AUDIO: &[u8] = b"NeatSay.Audio.v1";

#[derive(Debug, Clone)]
pub struct Storage {
    dir: PathBuf,
}

impl Storage {
    pub fn new(dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建数据目录: {e}"))?;
        Ok(Self { dir })
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.toml")
    }

    pub fn secrets_path(&self) -> PathBuf {
        self.dir.join("secrets.dat")
    }

    pub fn history_path(&self) -> PathBuf {
        self.dir.join("history.dat")
    }

    pub fn dictionary_path(&self) -> PathBuf {
        self.dir.join("dictionary.dat")
    }

    pub fn stats_path(&self) -> PathBuf {
        self.dir.join("daily_stats.toml")
    }

    pub fn legacy_config_path(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    pub fn legacy_history_path(&self) -> PathBuf {
        self.dir.join("history.json")
    }

    pub fn legacy_dictionary_path(&self) -> PathBuf {
        self.dir.join("dictionary.json")
    }

    pub fn legacy_stats_path(&self) -> PathBuf {
        self.dir.join("daily_stats.json")
    }

    pub fn recordings_dir(&self) -> PathBuf {
        self.dir.join("recordings")
    }

    pub fn load_config(&self) -> Result<AppConfig, String> {
        let toml_path = self.config_path();
        let secrets = self.load_secrets_map()?;
        let legacy = self.legacy_config_path();
        let (mut cfg, migrating) = match read_toml::<AppConfig>(&toml_path)? {
            Some(cfg) => (cfg, false),
            None => match read_json::<AppConfig>(&legacy)? {
                Some(cfg) => (cfg, true),
                None => (AppConfig::default(), false),
            },
        };
        let inline_keys = cfg
            .credentials
            .values()
            .any(|cred| !cred.api_key.trim().is_empty());
        for (provider, key) in secrets.unwrap_or_default() {
            if !key.trim().is_empty() {
                let entry = cfg.credentials.entry(provider).or_default();
                if entry.api_key.trim().is_empty() {
                    entry.api_key = key;
                }
            }
        }
        let styles_changed = crate::styles::normalize(&mut cfg);
        if migrating || inline_keys || styles_changed {
            self.save_config(&cfg)?;
            if migrating {
                let _ = fs::remove_file(&legacy);
            }
        }
        Ok(cfg)
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), String> {
        let mut secrets: HashMap<ProviderId, String> = HashMap::new();
        let mut clean_cfg = config.clone();
        for (&provider, cred) in &mut clean_cfg.credentials {
            let key = cred.api_key.trim().to_string();
            if !key.is_empty() {
                secrets.insert(provider, key);
            }
            cred.api_key.clear();
        }

        self.save_secrets_map(&secrets)?;
        write_toml_atomic(&self.config_path(), &clean_cfg)
    }

    fn load_secrets_map(&self) -> Result<Option<HashMap<ProviderId, String>>, String> {
        read_encrypted_json(&self.secrets_path(), ENTROPY_SECRETS)
    }

    fn save_secrets_map(&self, secrets: &HashMap<ProviderId, String>) -> Result<(), String> {
        write_encrypted_json_atomic(&self.secrets_path(), secrets, ENTROPY_SECRETS)
    }

    pub fn load_history(&self) -> Result<Vec<HistoryItem>, String> {
        if let Some(data) = read_encrypted_json(&self.history_path(), ENTROPY_HISTORY)? {
            return Ok(data);
        }
        let legacy = self.legacy_history_path();
        if let Some(data) = read_json::<Vec<HistoryItem>>(&legacy)? {
            self.save_history(&data)?;
            let _ = fs::remove_file(&legacy);
            return Ok(data);
        }
        Ok(Default::default())
    }

    pub fn save_history(&self, items: &[HistoryItem]) -> Result<(), String> {
        write_encrypted_json_atomic(&self.history_path(), items, ENTROPY_HISTORY)
    }

    /// Publish a new snapshot only after the write succeeds. Audio belongs to
    /// the previous snapshot until then, even when retention removes a row.
    pub fn commit_history(
        &self,
        current: &mut Vec<HistoryItem>,
        next: Vec<HistoryItem>,
        removed: Vec<String>,
    ) -> Result<(), String> {
        self.save_history(&next)?;
        *current = next;
        for filename in removed {
            self.delete_recording(&filename);
        }
        Ok(())
    }

    pub fn store_item(
        &self,
        history: &mut Vec<HistoryItem>,
        mut item: HistoryItem,
        retry: bool,
        retention_days: u32,
    ) -> Result<HistoryItem, String> {
        let mut next = history.clone();
        let mut removed = Vec::new();
        if retry {
            let old = next
                .iter_mut()
                .find(|row| row.id == item.id)
                .ok_or("该记录已删除，重试结果已丢弃")?;
            if old.status != RecordStatus::Failed {
                return Err("该记录已处理".into());
            }
            item.created_at.clone_from(&old.created_at);
            if item.audio_file != old.audio_file {
                removed.extend(old.audio_file.take());
            }
            *old = item.clone();
        } else {
            next.insert(0, item.clone());
            removed = prune_history_by_retention(&mut next, retention_days, Utc::now());
        }
        self.commit_history(history, next, removed)?;
        Ok(item)
    }

    pub fn load_dictionary(&self) -> Result<Vec<String>, String> {
        if let Some(data) = read_encrypted_json(&self.dictionary_path(), ENTROPY_DICTIONARY)? {
            return Ok(data);
        }
        let legacy = self.legacy_dictionary_path();
        if let Some(data) = read_json::<Vec<String>>(&legacy)? {
            self.save_dictionary(&data)?;
            let _ = fs::remove_file(&legacy);
            return Ok(data);
        }
        Ok(Default::default())
    }

    pub fn save_dictionary(&self, words: &[String]) -> Result<(), String> {
        write_encrypted_json_atomic(&self.dictionary_path(), words, ENTROPY_DICTIONARY)
    }

    pub fn load_daily_stats(&self) -> Result<HashMap<String, DailyStat>, String> {
        if let Some(data) = read_toml(&self.stats_path())? {
            return Ok(data);
        }
        let legacy = self.legacy_stats_path();
        if let Some(data) = read_json::<HashMap<String, DailyStat>>(&legacy)? {
            self.save_daily_stats(&data)?;
            let _ = fs::remove_file(&legacy);
            return Ok(data);
        }
        Ok(Default::default())
    }

    pub fn save_daily_stats(&self, stats: &HashMap<String, DailyStat>) -> Result<(), String> {
        write_toml_atomic(&self.stats_path(), stats)
    }

    pub fn save_recording(&self, id: &str, wav_bytes: &[u8]) -> Result<String, String> {
        let safe_id: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if safe_id.is_empty() {
            return Err("无效的录音文件名".to_string());
        }
        let rec_dir = self.recordings_dir();
        fs::create_dir_all(&rec_dir).map_err(|e| format!("创建录音缓存目录失败: {e}"))?;
        let filename = format!("{safe_id}.wav.enc");
        let target = rec_dir.join(&filename);
        let encrypted = protect_payload(wav_bytes, ENTROPY_AUDIO)?;
        write_bytes_atomic(&target, &encrypted)?;
        prune_old_recordings(&rec_dir, MAX_SAVED_RECORDINGS);
        Ok(filename)
    }

    pub fn load_recording(&self, filename: &str) -> Result<Vec<u8>, String> {
        validate_recording_filename(filename)?;
        let path = self.recordings_dir().join(filename);
        let raw = fs::read(&path).map_err(|e| format!("读取本地录音失败: {e}"))?;
        if raw.starts_with(ENC_MAGIC) {
            unprotect_payload(&raw, ENTROPY_AUDIO)
        } else {
            Ok(raw)
        }
    }

    pub fn delete_recording(&self, filename: &str) {
        if validate_recording_filename(filename).is_ok() {
            let _ = fs::remove_file(self.recordings_dir().join(filename));
        }
    }
}

fn validate_recording_filename(filename: &str) -> Result<(), String> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return Err("非法录音路径".to_string());
    }
    Ok(())
}

fn prune_old_recordings(dir: &Path, max_files: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension().and_then(|s| s.to_str());
            if ext != Some("enc") && ext != Some("wav") {
                return None;
            }
            let modified = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((path, modified))
        })
        .collect();

    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|(_, ts)| *ts);
    let to_remove = files.len() - max_files;
    for (path, _) in files.into_iter().take(to_remove) {
        let _ = fs::remove_file(path);
    }
}

pub fn prune_history_by_retention(
    items: &mut Vec<HistoryItem>,
    retention_days: u32,
    now: DateTime<Utc>,
) -> Vec<String> {
    if retention_days == 0 {
        return Vec::new();
    }
    let cutoff = now - Duration::days(retention_days as i64);
    let mut removed_audio = Vec::new();
    items.retain(|item| {
        let keep = DateTime::parse_from_rfc3339(&item.created_at)
            .map(|dt| dt.with_timezone(&Utc) >= cutoff)
            .unwrap_or(true);
        if !keep {
            if let Some(ref audio) = item.audio_file {
                removed_audio.push(audio.clone());
            }
        }
        keep
    });
    removed_audio
}

pub fn record_daily_stat(
    stats: &mut HashMap<String, DailyStat>,
    date_key: &str,
    hour: u32,
    chars: u64,
    duration_ms: u64,
) {
    let entry = stats.entry(date_key.to_string()).or_default();
    entry.count = entry.count.saturating_add(1);
    entry.chars = entry.chars.saturating_add(chars);
    entry.duration_ms = entry.duration_ms.saturating_add(duration_ms);
    bump_hour(entry, hour);
}

fn bump_hour(entry: &mut DailyStat, hour: u32) {
    if entry.hours.len() != 24 {
        entry.hours.resize(24, 0);
    }
    let slot = &mut entry.hours[(hour as usize).min(23)];
    *slot = slot.saturating_add(1);
}

/// Local date key and hour of a successful history item.
fn local_day_and_hour(item: &HistoryItem) -> Option<(String, u32)> {
    if item.status != RecordStatus::Success {
        return None;
    }
    let dt = DateTime::parse_from_rfc3339(&item.created_at)
        .ok()?
        .with_timezone(&Local);
    Some((dt.format("%Y-%m-%d").to_string(), dt.hour()))
}

/// One-time fill of hourly counts for stats recorded before they existed, from whatever
/// history is still kept. Totals are left alone, days without a stats entry are skipped,
/// and nothing happens once any day has hours. Returns whether anything changed.
pub fn backfill_hours_from_history(
    stats: &mut HashMap<String, DailyStat>,
    history: &[HistoryItem],
) -> bool {
    if stats.values().any(|s| !s.hours.is_empty()) {
        return false;
    }
    let mut changed = false;
    for item in history {
        let Some((key, hour)) = local_day_and_hour(item) else {
            continue;
        };
        if let Some(entry) = stats.get_mut(&key) {
            bump_hour(entry, hour);
            changed = true;
        }
    }
    changed
}

pub fn backfill_stats_from_history(history: &[HistoryItem]) -> HashMap<String, DailyStat> {
    let mut stats = HashMap::new();
    for item in history {
        let Some((date_key, hour)) = local_day_and_hour(item) else {
            continue;
        };
        let chars = item.polished_text.chars().count() as u64;
        record_daily_stat(&mut stats, &date_key, hour, chars, item.duration_ms);
    }
    stats
}

// Only a missing file may be initialized with defaults. Never log file contents.
fn read_optional<T>(
    path: &Path,
    decode: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("读取 {} 失败: {e}", path.display())),
    };
    decode(&bytes).map(Some).map_err(|e| {
        format!(
            "无法加载 {}: {e}。原文件已保留，请检查文件或从备份恢复。",
            path.display()
        )
    })
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    read_optional(path, |bytes| {
        serde_json::from_slice(bytes).map_err(|_| "JSON 格式错误".into())
    })
}

fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    read_optional(path, |bytes| {
        let raw = std::str::from_utf8(bytes).map_err(|_| "无效的 UTF-8")?;
        toml::from_str(raw).map_err(|_| "TOML 格式错误".into())
    })
}

fn write_toml_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let content = toml::to_string_pretty(value).map_err(|e| format!("TOML 序列化失败: {e}"))?;
    write_bytes_atomic(path, content.as_bytes())
}

fn read_encrypted_json<T: DeserializeOwned>(
    path: &Path,
    entropy: &[u8],
) -> Result<Option<T>, String> {
    read_optional(path, |bytes| {
        let plain = unprotect_payload(bytes, entropy)?;
        serde_json::from_slice(&plain).map_err(|_| "数据格式错误".into())
    })
}

fn write_encrypted_json_atomic<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
    entropy: &[u8],
) -> Result<(), String> {
    let plain = serde_json::to_vec(value).map_err(|e| format!("序列化失败: {e}"))?;
    let cipher = protect_payload(&plain, entropy)?;
    write_bytes_atomic(path, &cipher)
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    write_replacing(path, bytes, |tmp, dest| fs::rename(tmp, dest))
}

fn write_replacing(
    path: &Path,
    bytes: &[u8],
    replace: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("创建临时文件失败: {e}"))?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| replace(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("保存 {} 失败: {e}", path.display()))
}

fn protect_payload(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    let encrypted = crate::platform::protect_secret(plain, entropy)?;
    let mut out = Vec::with_capacity(ENC_MAGIC.len() + encrypted.len());
    out.extend_from_slice(ENC_MAGIC);
    out.extend_from_slice(&encrypted);
    Ok(out)
}

fn unprotect_payload(data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    let Some(cipher) = data.strip_prefix(ENC_MAGIC) else {
        return Err("无效的加密文件格式".to_string());
    };
    crate::platform::unprotect_secret(cipher, entropy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{PolishStyle, ProviderCredential, ProviderId};

    fn done_item(created_at: &str, text: &str, status: RecordStatus) -> HistoryItem {
        HistoryItem {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: created_at.to_string(),
            duration_ms: 1000,
            provider: ProviderId::Siliconflow,
            style: PolishStyle::Natural,
            raw_text: text.to_string(),
            polished_text: text.to_string(),
            status,
            audio_file: None,
            error_message: None,
            app_exe: None,
            app_name: None,
            style_name: None,
            rewrite_source: None,
            agent: None,
        }
    }

    fn test_storage() -> Storage {
        Storage::new(std::env::temp_dir().join(format!("neatsay_{}", uuid::Uuid::new_v4())))
            .unwrap()
    }

    #[test]
    fn failed_replace_keeps_previous_contents_and_removes_temp() {
        let storage = test_storage();
        let path = storage.config_path();
        fs::write(&path, "old").unwrap();
        let result = write_replacing(&path, b"new", |tmp, dest| {
            assert_eq!(fs::read(tmp).unwrap(), b"new");
            assert_eq!(fs::read(dest).unwrap(), b"old");
            Err(std::io::ErrorKind::PermissionDenied.into())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(path).unwrap(), b"old");
        assert_eq!(fs::read_dir(&storage.dir).unwrap().count(), 1);
        fs::remove_dir_all(storage.dir).unwrap();
    }

    #[test]
    fn invalid_legacy_data_is_never_migrated_or_deleted() {
        let storage = test_storage();
        let paths = [
            storage.legacy_history_path(),
            storage.legacy_config_path(),
            storage.legacy_dictionary_path(),
            storage.legacy_stats_path(),
        ];
        for path in &paths {
            fs::write(path, "{").unwrap();
        }
        assert!(storage.load_config().is_err());
        assert!(storage.load_history().is_err());
        assert!(storage.load_dictionary().is_err());
        assert!(storage.load_daily_stats().is_err());
        assert_eq!(fs::read_dir(&storage.dir).unwrap().count(), paths.len());
        for path in paths {
            assert_eq!(fs::read(path).unwrap(), b"{");
        }
        fs::remove_dir_all(storage.dir).unwrap();
    }

    #[test]
    fn corrupt_snapshots_are_distinct_from_missing_files() {
        let storage = test_storage();
        assert!(storage.load_history().unwrap().is_empty());
        fs::write(storage.history_path(), b"NSENC1").unwrap();
        fs::write(storage.config_path(), "[").unwrap();
        assert!(storage.load_history().is_err());
        assert!(storage.load_config().is_err());
        fs::write(storage.config_path(), "").unwrap();
        fs::write(storage.secrets_path(), "invalid").unwrap();
        assert!(storage.load_config().is_err());
        assert_eq!(fs::read(storage.secrets_path()).unwrap(), b"invalid");
        fs::remove_dir_all(storage.dir).unwrap();
    }

    #[test]
    fn deleted_retry_is_not_recreated_on_success_or_failure() {
        let storage = test_storage();
        let mut history = Vec::new();
        for status in [RecordStatus::Success, RecordStatus::Failed] {
            let item = done_item(&Utc::now().to_rfc3339(), "retry", status);
            assert!(storage.store_item(&mut history, item, true, 0).is_err());
            assert!(history.is_empty());
            assert!(!storage.history_path().exists());
        }
        fs::remove_dir_all(storage.dir).unwrap();
    }

    #[test]
    fn retry_keeps_audio_until_history_is_committed() {
        let storage = test_storage();
        let mut item = done_item(&Utc::now().to_rfc3339(), "retry", RecordStatus::Failed);
        let file = storage.save_recording(&item.id, b"audio").unwrap();
        item.audio_file = Some(file.clone());
        let mut history = vec![item.clone()];
        item.status = RecordStatus::Success;
        item.audio_file = None;
        // A directory at the destination forces replacement to fail.
        fs::create_dir(storage.history_path()).unwrap();
        assert!(storage
            .store_item(&mut history, item.clone(), true, 0)
            .is_err());
        assert_eq!(history[0].status, RecordStatus::Failed);
        assert_eq!(storage.load_recording(&file).unwrap(), b"audio");
        fs::remove_dir(storage.history_path()).unwrap();
        storage
            .store_item(&mut history, item.clone(), true, 0)
            .unwrap();
        assert_eq!(
            storage.load_history().unwrap()[0].status,
            RecordStatus::Success
        );
        assert!(storage.load_recording(&file).is_err());
        assert!(storage.store_item(&mut history, item, true, 0).is_err());
        fs::remove_dir_all(storage.dir).unwrap();
    }

    fn local_key_and_hour(rfc3339: &str) -> (String, usize) {
        let dt = DateTime::parse_from_rfc3339(rfc3339)
            .unwrap()
            .with_timezone(&Local);
        (dt.format("%Y-%m-%d").to_string(), dt.hour() as usize)
    }

    #[test]
    fn record_daily_stat_counts_the_hour() {
        let mut stats = HashMap::new();
        record_daily_stat(&mut stats, "2026-12-08", 14, 10, 1000);
        record_daily_stat(&mut stats, "2026-12-08", 14, 5, 500);
        record_daily_stat(&mut stats, "2026-12-08", 23, 1, 100);
        let day = &stats["2026-12-08"];
        assert_eq!((day.count, day.chars, day.duration_ms), (3, 16, 1600));
        assert_eq!(day.hours.len(), 24);
        assert_eq!(day.hours[14], 2);
        assert_eq!(day.hours[23], 1);
        assert_eq!(day.hours.iter().sum::<u32>(), 3);
    }

    #[test]
    fn backfill_from_history_includes_hours() {
        let at = "2026-12-06T08:30:00+08:00";
        let stats = backfill_stats_from_history(&[
            done_item(at, "你好", RecordStatus::Success),
            done_item(at, "x", RecordStatus::Failed),
        ]);
        let (key, hour) = local_key_and_hour(at);
        assert_eq!(stats[&key].count, 1);
        assert_eq!(stats[&key].hours[hour], 1);
    }

    #[test]
    fn hours_backfill_runs_once_and_leaves_totals_alone() {
        let a = "2026-12-06T08:30:00+08:00";
        let b = "2026-12-06T21:10:00+08:00";
        let (key, ha) = local_key_and_hour(a);
        let (_, hb) = local_key_and_hour(b);
        // Stats recorded before hours existed: totals only.
        let mut stats = HashMap::new();
        stats.insert(
            key.clone(),
            DailyStat {
                count: 5,
                chars: 99,
                duration_ms: 7,
                hours: Vec::new(),
            },
        );
        let history = vec![
            done_item(a, "一", RecordStatus::Success),
            done_item(b, "二", RecordStatus::Success),
            done_item(b, "三", RecordStatus::Failed),
            // A day with no stats entry gets no hours-only entry.
            done_item("2026-11-01T10:00:00+08:00", "四", RecordStatus::Success),
        ];

        assert!(backfill_hours_from_history(&mut stats, &history));
        let day = &stats[&key];
        assert_eq!(
            (day.count, day.chars, day.duration_ms),
            (5, 99, 7),
            "totals untouched"
        );
        assert_eq!(day.hours[ha] + if ha == hb { 0 } else { day.hours[hb] }, 2);
        assert_eq!(day.hours.iter().sum::<u32>(), 2);
        assert_eq!(stats.len(), 1, "no entry created for days without stats");

        // Once any hours exist, it never runs again (no double counting).
        assert!(!backfill_hours_from_history(&mut stats, &history));
        assert_eq!(stats[&key].hours.iter().sum::<u32>(), 2);
    }

    #[test]
    fn daily_stat_without_hours_still_loads() {
        let parsed: HashMap<String, DailyStat> =
            toml::from_str("[\"2026-12-01\"]\ncount = 2\nchars = 10\nduration_ms = 30\n").unwrap();
        assert!(parsed["2026-12-01"].hours.is_empty());
        let out = toml::to_string(&parsed).unwrap();
        assert!(!out.contains("hours"), "empty hours are not written: {out}");
    }

    #[test]
    fn old_config_loads_into_the_style_library_and_is_saved_back() {
        let dir = std::env::temp_dir().join(format!("neatsay_test_{}", uuid::Uuid::new_v4()));
        let storage = Storage::new(dir.clone()).expect("create temp storage");
        let mut old = toml::to_string(&AppConfig::default()).unwrap();
        old = old
            .lines()
            .filter(|l| !l.starts_with("polish_style"))
            .collect::<Vec<_>>()
            .join(
                "
",
            );
        // The library is the last table; old configs have none of it.
        let cut = old.find("[[styles]]").unwrap();
        old.truncate(cut);
        let old = format!(
            "polish_style = \"custom\"
custom_style_name = \"邮件\"
{old}
[custom_style_prompts]
custom = \"整理成邮件\"
"
        );
        fs::write(storage.config_path(), old).unwrap();

        let cfg = storage.load_config().unwrap();
        let ids: Vec<&str> = cfg.styles.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["light", "natural", "concise", "custom"]);
        assert_eq!(cfg.styles[3].name, "邮件");
        assert_eq!(cfg.polish_style, PolishStyle::Custom);

        let saved = fs::read_to_string(storage.config_path()).unwrap();
        assert!(
            saved.contains("[[styles]]"),
            "migrated library is written back"
        );
        assert!(!saved.contains("custom_style_prompts"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_storage_toml_and_encrypted_round_trip() {
        let dir = std::env::temp_dir().join(format!("neatsay_test_{}", uuid::Uuid::new_v4()));
        let storage = Storage::new(dir.clone()).expect("create temp storage");

        let mut cfg = AppConfig::default();
        cfg.active_provider = ProviderId::Siliconflow;
        cfg.credentials.insert(
            ProviderId::Siliconflow,
            ProviderCredential {
                api_key: "sk-super-secret-token-12345".to_string(),
                custom_base_url: None,
                custom_asr_model: None,
                custom_llm_model: None,
                ..Default::default()
            },
        );
        storage.save_config(&cfg).expect("save config");

        let raw_toml = fs::read_to_string(storage.config_path()).expect("read config.toml");
        assert!(!raw_toml.contains("sk-super-secret-token-12345"));
        let raw_secrets = fs::read(storage.secrets_path()).expect("read secrets.dat");
        assert!(raw_secrets.starts_with(ENC_MAGIC));
        assert!(!raw_secrets
            .windows("sk-super-secret-token-12345".len())
            .any(|w| w == b"sk-super-secret-token-12345"));

        let loaded_cfg = storage.load_config().unwrap();
        assert_eq!(loaded_cfg.active_provider, ProviderId::Siliconflow);
        assert_eq!(
            loaded_cfg.credential_for(ProviderId::Siliconflow).api_key,
            "sk-super-secret-token-12345"
        );

        let dict = vec!["NeatSay".to_string(), "SecretProject".to_string()];
        storage.save_dictionary(&dict).expect("save dictionary");
        let raw_dict = fs::read(storage.dictionary_path()).expect("read dictionary.dat");
        assert!(raw_dict.starts_with(ENC_MAGIC));
        assert!(!raw_dict
            .windows("SecretProject".len())
            .any(|w| w == b"SecretProject"));
        assert_eq!(storage.load_dictionary().unwrap(), dict);

        let items: Vec<HistoryItem> = (0..520)
            .map(|idx| HistoryItem {
                id: idx.to_string(),
                created_at: "2026-12-06T12:00:00Z".to_string(),
                duration_ms: 1200,
                provider: ProviderId::Gemini,
                style: PolishStyle::Natural,
                raw_text: format!("sensitive raw {idx}"),
                polished_text: format!("sensitive polished {idx}"),
                status: RecordStatus::Success,
                audio_file: None,
                error_message: None,
                app_exe: None,
                app_name: None,
                style_name: None,
                rewrite_source: None,
                agent: None,
            })
            .collect();
        storage.save_history(&items).expect("save history");
        let raw_hist = fs::read(storage.history_path()).expect("read history.dat");
        assert!(raw_hist.starts_with(ENC_MAGIC));
        assert!(!raw_hist
            .windows("sensitive polished 0".len())
            .any(|w| w == b"sensitive polished 0"));

        let loaded_history = storage.load_history().unwrap();
        assert_eq!(loaded_history.len(), 520);
        assert_eq!(loaded_history[0].id, "0");
        assert_eq!(loaded_history[0].polished_text, "sensitive polished 0");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_retention_prunes_old_items_and_respects_forever() {
        let now = DateTime::parse_from_rfc3339("2026-12-07T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mk = |id: &str, created_at: &str, audio: Option<&str>| HistoryItem {
            id: id.to_string(),
            created_at: created_at.to_string(),
            duration_ms: 1000,
            provider: ProviderId::Gemini,
            style: PolishStyle::Natural,
            raw_text: "raw".to_string(),
            polished_text: "polished".to_string(),
            status: RecordStatus::Success,
            audio_file: audio.map(|s| s.to_string()),
            error_message: None,
            app_exe: None,
            app_name: None,
            style_name: None,
            rewrite_source: None,
            agent: None,
        };

        let original = vec![
            mk("recent", "2026-12-01T12:00:00Z", None),
            mk("edge", "2026-11-07T12:00:00Z", None),
            mk("old", "2026-10-01T12:00:00Z", Some("old.wav.enc")),
            mk("bad-ts", "not-a-date", None),
        ];

        let mut forever = original.clone();
        assert!(prune_history_by_retention(&mut forever, 0, now).is_empty());
        assert_eq!(forever.len(), 4);

        let mut thirty = original;
        let orphaned = prune_history_by_retention(&mut thirty, 30, now);
        assert_eq!(orphaned, vec!["old.wav.enc".to_string()]);
        let ids: Vec<&str> = thirty.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["recent", "edge", "bad-ts"]);
    }

    #[test]
    fn legacy_json_migration_and_encrypted_recordings() {
        let dir = std::env::temp_dir().join(format!("neatsay_mig_{}", uuid::Uuid::new_v4()));
        let storage = Storage::new(dir.clone()).expect("create temp storage");

        // Seed legacy plaintext JSON files
        let mut legacy_cfg = AppConfig::default();
        legacy_cfg.active_provider = ProviderId::Openai;
        legacy_cfg.credentials.insert(
            ProviderId::Openai,
            ProviderCredential {
                api_key: "sk-legacy-key".to_string(),
                ..Default::default()
            },
        );
        fs::write(
            storage.legacy_config_path(),
            serde_json::to_string_pretty(&legacy_cfg).unwrap(),
        )
        .unwrap();
        fs::write(
            storage.legacy_dictionary_path(),
            serde_json::to_string(&vec!["AlphaTerm"]).unwrap(),
        )
        .unwrap();

        let items = vec![
            HistoryItem {
                id: "ok-1".to_string(),
                created_at: "2026-12-06T08:00:00+08:00".to_string(),
                duration_ms: 2500,
                provider: ProviderId::Siliconflow,
                style: PolishStyle::Natural,
                raw_text: "呃你好世界".to_string(),
                polished_text: "你好世界".to_string(),
                status: RecordStatus::Success,
                audio_file: None,
                error_message: None,
                app_exe: None,
                app_name: None,
                style_name: None,
                rewrite_source: None,
                agent: None,
            },
            HistoryItem {
                id: "fail-1".to_string(),
                created_at: "2026-12-06T09:00:00+08:00".to_string(),
                duration_ms: 1500,
                provider: ProviderId::Siliconflow,
                style: PolishStyle::Natural,
                raw_text: String::new(),
                polished_text: String::new(),
                status: RecordStatus::Failed,
                audio_file: Some("fail-1.wav.enc".to_string()),
                error_message: Some("timeout".to_string()),
                app_exe: None,
                app_name: None,
                style_name: None,
                rewrite_source: None,
                agent: None,
            },
        ];
        fs::write(
            storage.legacy_history_path(),
            serde_json::to_string(&items).unwrap(),
        )
        .unwrap();

        let stats = backfill_stats_from_history(&items);
        fs::write(
            storage.legacy_stats_path(),
            serde_json::to_string(&stats).unwrap(),
        )
        .unwrap();

        // Loading migrates to TOML + encrypted .dat and deletes legacy .json files
        let migrated_cfg = storage.load_config().unwrap();
        assert_eq!(migrated_cfg.active_provider, ProviderId::Openai);
        assert_eq!(
            migrated_cfg.credential_for(ProviderId::Openai).api_key,
            "sk-legacy-key"
        );
        assert!(!storage.legacy_config_path().exists());
        assert!(storage.config_path().exists());

        assert_eq!(
            storage.load_dictionary().unwrap(),
            vec!["AlphaTerm".to_string()]
        );
        assert!(!storage.legacy_dictionary_path().exists());

        let migrated_history = storage.load_history().unwrap();
        assert_eq!(migrated_history.len(), 2);
        assert!(!storage.legacy_history_path().exists());

        let loaded_stats = storage.load_daily_stats().unwrap();
        assert_eq!(loaded_stats.len(), 1);
        assert!(!storage.legacy_stats_path().exists());
        assert!(storage.stats_path().exists());

        // Encrypted recordings save / load / path guard / delete
        let fname = storage
            .save_recording("item_123", b"RIFFtestaudio")
            .expect("save recording");
        assert_eq!(fname, "item_123.wav.enc");
        let raw_rec = fs::read(storage.recordings_dir().join(&fname)).unwrap();
        assert!(raw_rec.starts_with(ENC_MAGIC));
        assert!(!raw_rec.windows(4).any(|w| w == b"RIFF"));
        assert_eq!(storage.load_recording(&fname).unwrap(), b"RIFFtestaudio");
        assert!(storage.load_recording("../evil.wav").is_err());
        storage.delete_recording(&fname);
        assert!(storage.load_recording(&fname).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
