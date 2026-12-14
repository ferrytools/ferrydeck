//! Moving imported passwords into the OS keychain.
//!
//! Importers return passwords still in their protected form
//! ([`ImportedSecret`]). This module decrypts them where the platform allows it
//! and stores them in the OS keychain under [`KEYCHAIN_SERVICE`], so the
//! workspace files only ever contain the keychain entry name.

use base64::Engine;
use ferrydeck_core::import::{ImportedSecret, Protection};
use ferrydeck_core::model::KEYCHAIN_SERVICE;

/// Decrypt `secret` and store it in the OS keychain.
pub fn store_in_keychain(secret: &ImportedSecret) -> Result<(), String> {
    let password = unprotect(secret)?;
    let entry = keyring::Entry::new(KEYCHAIN_SERVICE, &secret.entry).map_err(|e| e.to_string())?;
    entry.set_password(&password).map_err(|e| e.to_string())
}

fn unprotect(secret: &ImportedSecret) -> Result<String, String> {
    match secret.protection {
        Protection::WindowsDpapi => {
            let blob = base64::engine::general_purpose::STANDARD
                .decode(secret.protected.trim())
                .map_err(|e| format!("invalid password data: {e}"))?;
            let bytes = dpapi::unprotect(&blob)?;
            Ok(decode_utf16le(&bytes))
        }
    }
}

/// RDCMan protects the UTF-16LE bytes of the password.
fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_owned()
}

#[cfg(windows)]
mod dpapi {
    use std::ptr;

    use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    /// Decrypt a DPAPI blob for the current Windows user.
    pub fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: blob.len() as u32,
            pbData: blob.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: input points to `blob`, which outlives the call; output is
        // allocated by Windows and freed with LocalFree below.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(
                "could not decrypt (the password was saved by another Windows user or on another machine)".into(),
            );
        }
        Ok(take(output))
    }

    /// Encrypt with DPAPI for the current user. Used by tests.
    #[cfg(test)]
    pub fn protect(data: &[u8]) -> Vec<u8> {
        use windows_sys::Win32::Security::Cryptography::CryptProtectData;

        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: as above.
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        assert_ne!(ok, 0, "CryptProtectData failed");
        take(output)
    }

    fn take(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: Windows returned a valid buffer of `cbData` bytes.
        let data =
            unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
        unsafe { LocalFree(blob.pbData as HLOCAL) };
        data
    }
}

#[cfg(not(windows))]
mod dpapi {
    pub fn unprotect(_blob: &[u8]) -> Result<Vec<u8>, String> {
        Err("RDCMan passwords can only be decrypted on Windows by the user who saved them".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_with_terminator() {
        let bytes: Vec<u8> = "pässwörd\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode_utf16le(&bytes), "pässwörd");
    }

    fn secret(protected: String) -> ImportedSecret {
        ImportedSecret {
            entry: "test".into(),
            username: None,
            protection: Protection::WindowsDpapi,
            protected,
        }
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trip() {
        // Test value only, generated at runtime.
        let plain: Vec<u8> = "not-a-real-password"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let blob = dpapi::protect(&plain);
        let b64 = base64::engine::general_purpose::STANDARD.encode(blob);
        assert_eq!(unprotect(&secret(b64)).unwrap(), "not-a-real-password");
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(unprotect(&secret("not base64!".into())).is_err());
        let b64 = base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3]);
        assert!(unprotect(&secret(b64)).is_err());
    }
}
