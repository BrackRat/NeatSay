//! Update payload: 8-byte little-endian uncompressed size + Brotli data,
//! the same format `scripts/build-installer.mjs` writes.

use super::manifest::PayloadInfo;
use sha2::{Digest, Sha256};
use std::io::Read;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks size and sha256 against the manifest, then decompresses.
pub fn verify_and_decode(br: &[u8], info: &PayloadInfo) -> Result<Vec<u8>, String> {
    if br.len() as u64 != info.size {
        return Err(format!("更新包大小不符（{} / {}）", br.len(), info.size));
    }
    if !sha256_hex(br).eq_ignore_ascii_case(info.sha256.trim()) {
        return Err("更新包校验失败".to_string());
    }
    // Same header as platform::windows::install::ops::parse_payload_header (kept local: that module is Windows-only).
    if br.len() < 8 {
        return Err("更新包文件头不完整".to_string());
    }
    let expected = u64::from_le_bytes(br[..8].try_into().unwrap());
    if expected == 0 {
        return Err("更新包大小为 0".to_string());
    }
    let mut out = Vec::with_capacity(expected as usize);
    brotli_decompressor::Decompressor::new(&br[8..], 64 * 1024)
        .read_to_end(&mut out)
        .map_err(|e| format!("更新包解压失败: {e}"))?;
    if out.len() as u64 != expected {
        return Err("更新包解压后大小不符".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // "hello neatsay" through zlib.brotliCompressSync, with the 8-byte header.
    const HELLO: [u8; 25] = [
        13, 0, 0, 0, 0, 0, 0, 0, 11, 6, 128, 104, 101, 108, 108, 111, 32, 110, 101, 97, 116, 115,
        97, 121, 3,
    ];
    const HELLO_SHA: &str = "2731d9ecf5454d8e14175460697600108dc2e66b2f4a6236c57aca7d3fc77c61";

    fn info(size: u64, sha: &str) -> PayloadInfo {
        PayloadInfo { url: String::new(), size, sha256: sha.into() }
    }

    #[test]
    fn payload_roundtrip() {
        let out = verify_and_decode(&HELLO, &info(25, HELLO_SHA)).unwrap();
        assert_eq!(out, b"hello neatsay");
    }

    #[test]
    fn payload_accepts_uppercase_sha() {
        assert!(verify_and_decode(&HELLO, &info(25, &HELLO_SHA.to_uppercase())).is_ok());
    }

    #[test]
    fn payload_rejects_sha_mismatch() {
        let mut bad = HELLO_SHA.to_string();
        bad.replace_range(0..1, "3");
        assert!(verify_and_decode(&HELLO, &info(25, &bad)).is_err());
    }

    #[test]
    fn payload_rejects_size_mismatch() {
        assert!(verify_and_decode(&HELLO, &info(24, HELLO_SHA)).is_err());
    }

    #[test]
    fn payload_rejects_truncated_header() {
        let short = &HELLO[..5];
        let sha = super::sha256_hex(short);
        assert!(verify_and_decode(short, &info(5, &sha)).is_err());
    }
}
