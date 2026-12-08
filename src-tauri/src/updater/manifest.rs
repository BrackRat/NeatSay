//! The signed release manifest (`releases.json`) published to dl.neatsay.app.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub schema: u32,
    pub latest: String,
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub notes: ReleaseNotes,
    pub payload: PayloadInfo,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ReleaseNotes {
    #[serde(default)]
    pub new: Vec<String>,
    #[serde(default)]
    pub improved: Vec<String>,
    #[serde(default)]
    pub fixed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PayloadInfo {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// Checks the Ed25519 signature over the raw manifest bytes, then parses them.
pub fn verify_manifest(bytes: &[u8], sig_b64: &str, pubkey: &[u8; 32]) -> Result<Manifest, String> {
    use base64::Engine;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|_| "签名格式错误".to_string())?;
    let sig_arr: [u8; 64] = sig_bytes
        .as_slice()
        .try_into()
        .map_err(|_| "签名长度错误".to_string())?;
    let key = VerifyingKey::from_bytes(pubkey).map_err(|_| "更新公钥无效".to_string())?;
    key.verify(bytes, &Signature::from_bytes(&sig_arr))
        .map_err(|_| "更新清单签名校验失败".to_string())?;
    serde_json::from_slice(bytes).map_err(|e| format!("更新清单格式错误: {e}"))
}

fn parse(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.trim()).ok()
}

/// True only when both versions parse and `candidate` is strictly newer.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse(candidate), parse(current)) {
        (Some(c), Some(cur)) => c > cur,
        _ => false,
    }
}

pub fn latest_release(m: &Manifest) -> Option<&Release> {
    m.releases.iter().find(|r| r.version == m.latest)
}

/// Releases in `(from_exclusive, to_inclusive]`, newest first.
pub fn notes_between(m: &Manifest, from_exclusive: &str, to_inclusive: &str) -> Vec<Release> {
    let (Some(from), Some(to)) = (parse(from_exclusive), parse(to_inclusive)) else {
        return Vec::new();
    };
    let mut out: Vec<(semver::Version, Release)> = m
        .releases
        .iter()
        .filter_map(|r| parse(&r.version).map(|v| (v, r.clone())))
        .filter(|(v, _)| *v > from && *v <= to)
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    // Shared with scripts/release/sign.test.mjs (Node signs, Rust verifies).
    const VECTOR_PUB: &str = "y9R7MnZqmtf7fJ9GsDpV0XT8/0SbsrzPshfUC0Cn2K8=";
    const VECTOR_SIG: &str =
        "EI0M8suCZZuGos3VOqyqdN2H09RaBKzB94JctzvgW2VOe/7VSAU+Z7zL8oE8LPJm5Z83gmlSGqzee+dDd8R0Cg==";
    const VECTOR_MSG: &str = r#"{"schema":1,"latest":"0.2.0","releases":[]}"#;

    fn vector_key() -> [u8; 32] {
        base64::engine::general_purpose::STANDARD
            .decode(VECTOR_PUB)
            .unwrap()
            .try_into()
            .unwrap()
    }

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            date: "2026-12-20".into(),
            notes: ReleaseNotes { new: vec![format!("note {version}")], ..Default::default() },
            payload: PayloadInfo { url: format!("https://x/{version}"), size: 1, sha256: "00".into() },
        }
    }

    #[test]
    fn verify_manifest_accepts_node_signature() {
        let m = verify_manifest(VECTOR_MSG.as_bytes(), VECTOR_SIG, &vector_key()).unwrap();
        assert_eq!(m.latest, "0.2.0");
        assert!(m.releases.is_empty());
    }

    #[test]
    fn verify_manifest_rejects_tampered() {
        let tampered = VECTOR_MSG.replace("0.2.0", "0.2.1");
        assert!(verify_manifest(tampered.as_bytes(), VECTOR_SIG, &vector_key()).is_err());
    }

    #[test]
    fn verify_manifest_rejects_wrong_key() {
        let mut key = vector_key();
        key[0] ^= 1;
        assert!(verify_manifest(VECTOR_MSG.as_bytes(), VECTOR_SIG, &key).is_err());
    }

    #[test]
    fn verify_manifest_rejects_bad_base64() {
        assert!(verify_manifest(VECTOR_MSG.as_bytes(), "not base64!!", &vector_key()).is_err());
    }

    #[test]
    fn is_newer_compares_numerically() {
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }

    #[test]
    fn is_newer_rejects_malformed() {
        assert!(!is_newer("1.2", "0.1.0"));
        assert!(!is_newer("", "0.1.0"));
        assert!(!is_newer("0.2.0", "garbage"));
    }

    #[test]
    fn notes_between_spans_skipped_versions() {
        let m = Manifest {
            schema: 1,
            latest: "0.4.0".into(),
            releases: vec![release("0.4.0"), release("0.3.0"), release("0.2.0")],
        };
        let got: Vec<_> = notes_between(&m, "0.2.0", "0.4.0").into_iter().map(|r| r.version).collect();
        assert_eq!(got, vec!["0.4.0", "0.3.0"]);
        assert_eq!(latest_release(&m).unwrap().version, "0.4.0");
    }
}
