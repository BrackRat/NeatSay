//! Local data encryption on macOS without Keychain password prompts.
//!
//! Derives a 256-bit AES-GCM key from:
//! - a 32-byte random secret stored in `~/Library/Application Support/com.neatsay.app/.local-key`
//!   (POSIX mode `0600`, owner-only),
//! - the Mac's hardware UUID (`gethostuuid`), and
//! - the current user's effective UID (`geteuid`).
//!
//! Each encrypted file (secrets, history, dictionary) is authenticated with its
//! `entropy` as AES-256-GCM AAD, matching Windows DPAPI's silent user-bound model.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use sha2::{Digest, Sha256};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Mutex;

const NONCE_LEN: usize = 12;
const KEY_FILE_NAME: &str = ".local-key";

static CACHED_KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);

extern "C" {
    fn gethostuuid(id: *mut u8, wait: *const libc::timespec) -> libc::c_int;
}

fn machine_uuid() -> [u8; 16] {
    let mut uuid = [0u8; 16];
    let ts = libc::timespec { tv_sec: 1, tv_nsec: 0 };
    let rc = unsafe { gethostuuid(uuid.as_mut_ptr(), &ts) };
    if rc == 0 {
        uuid
    } else {
        [0u8; 16]
    }
}

fn key_file_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "无法确定用户主目录".to_string())?;
    Ok(home
        .join("Library")
        .join("Application Support")
        .join("com.neatsay.app")
        .join(KEY_FILE_NAME))
}

fn load_or_create_local_secret() -> Result<[u8; 32], String> {
    let path = key_file_path()?;
    if let Ok(bytes) = std::fs::read(&path) {
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建密钥目录失败: {e}"))?;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }

    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| format!("生成本地密钥失败: {e}"))?;

    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("写入本地密钥失败: {e}"))?;
    f.write_all(&secret)
        .map_err(|e| format!("写入本地密钥失败: {e}"))?;
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    Ok(secret)
}

fn derive_master_key(local_secret: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"NeatSay.macOS.LocalKey.v1");
    hasher.update(machine_uuid());
    hasher.update(unsafe { libc::geteuid() }.to_le_bytes());
    hasher.update(local_secret);
    hasher.finalize().into()
}

fn load_or_create_master_key() -> Result<[u8; 32], String> {
    let mut guard = CACHED_KEY.lock().unwrap();
    if let Some(key) = *guard {
        return Ok(key);
    }
    let local_secret = load_or_create_local_secret()?;
    let key = derive_master_key(&local_secret);
    *guard = Some(key);
    Ok(key)
}

fn encrypt_with_key(key: &[u8; 32], plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "初始化加密器失败".to_string())?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes).map_err(|e| format!("生成随机数失败: {e}"))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: plain, aad: entropy })
        .map_err(|_| "AES-GCM 加密失败".to_string())?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn decrypt_with_key(key: &[u8; 32], data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < NONCE_LEN {
        return Err("密文格式无效".to_string());
    }
    let (nonce_bytes, ciphertext) = data.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "初始化解密器失败".to_string())?;
    let nonce = Nonce::from_slice(nonce_bytes);
    cipher
        .decrypt(nonce, Payload { msg: ciphertext, aad: entropy })
        .map_err(|_| "AES-GCM 解密失败".to_string())
}

pub fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    let key = load_or_create_master_key()?;
    encrypt_with_key(&key, plain, entropy)
}

pub fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    let key = load_or_create_master_key()?;
    decrypt_with_key(&key, cipher, entropy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_gcm_roundtrip_and_entropy_mismatch() {
        let key = [0x42u8; 32];
        let cipher = encrypt_with_key(&key, b"hello macos", b"NeatSay.Secrets.v1").unwrap();
        assert_ne!(cipher, b"hello macos");
        assert_eq!(
            decrypt_with_key(&key, &cipher, b"NeatSay.Secrets.v1").unwrap(),
            b"hello macos"
        );
        assert!(decrypt_with_key(&key, &cipher, b"NeatSay.History.v1").is_err());
        assert!(decrypt_with_key(&key, b"short", b"NeatSay.Secrets.v1").is_err());
    }

    #[test]
    fn local_protect_roundtrip_without_keychain() {
        let cipher = protect(b"secret-payload", b"NeatSay.Secrets.v1").unwrap();
        assert_ne!(cipher, b"secret-payload");
        assert_eq!(
            unprotect(&cipher, b"NeatSay.Secrets.v1").unwrap(),
            b"secret-payload"
        );
        assert!(unprotect(&cipher, b"NeatSay.History.v1").is_err());
    }
}
