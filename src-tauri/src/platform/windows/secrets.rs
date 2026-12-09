//! Local data encryption with DPAPI, bound to the current Windows user.

pub fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let mut in_buf = plain.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(in_buf.len()).map_err(|_| "数据过大".to_string())?,
        pbData: if in_buf.is_empty() {
            null_mut()
        } else {
            in_buf.as_mut_ptr()
        },
    };
    let mut ent_buf = entropy.to_vec();
    let ent_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(ent_buf.len()).unwrap_or(0),
        pbData: ent_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            &ent_blob,
            null_mut(),
            null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("DPAPI 加密失败".to_string());
    }
    let out = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(out_blob.pbData as _);
        vec
    };
    Ok(out)
}

pub fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let mut in_buf = cipher.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(in_buf.len()).map_err(|_| "密文过大".to_string())?,
        pbData: if in_buf.is_empty() {
            null_mut()
        } else {
            in_buf.as_mut_ptr()
        },
    };
    let mut ent_buf = entropy.to_vec();
    let ent_blob = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(ent_buf.len()).unwrap_or(0),
        pbData: ent_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            null_mut(),
            &ent_blob,
            null_mut(),
            null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("DPAPI 解密失败".to_string());
    }
    let out = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(out_blob.pbData as _);
        vec
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn protect_roundtrip_and_entropy_mismatch() {
        let cipher = super::protect(b"hello", b"NeatSay.Secrets.v1").unwrap();
        assert_ne!(cipher, b"hello");
        assert_eq!(super::unprotect(&cipher, b"NeatSay.Secrets.v1").unwrap(), b"hello");
        assert!(super::unprotect(&cipher, b"NeatSay.History.v1").is_err());
    }
}
