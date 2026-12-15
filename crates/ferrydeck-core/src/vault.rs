//! Encrypted password storage inside a workspace.
//!
//! Passwords can be stored directly in connection files, encrypted with a
//! random 256-bit **workspace key**. The workspace key itself is stored in
//! `_vault.toml` at the workspace root, wrapped (encrypted) with a key derived
//! from the **master password** via Argon2id.
//!
//! ```text
//! master password --Argon2id(salt)--> wrapping key
//! wrapping key --XChaCha20-Poly1305--> workspace key   (stored in _vault.toml)
//! workspace key --XChaCha20-Poly1305--> each password   (stored in connection files)
//! ```
//!
//! This envelope design means the master password can be changed without
//! re-encrypting every password, and further ways to unlock the workspace key
//! (e.g. per-colleague public keys) can be added next to the master password
//! later without changing the connection files.

use std::fmt;
use std::fs;
use std::path::Path;

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::{Error, Result};

/// File at the workspace root that holds the wrapped workspace key.
pub const VAULT_FILE: &str = "_vault.toml";

/// Prefix of encrypted values, so the format can evolve.
const SECRET_PREFIX: &str = "fd1:";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const SALT_LEN: usize = 16;
/// Associated data binding ciphertexts to their purpose.
const AAD_KEY: &[u8] = b"ferrydeck/v1/workspace-key";
const AAD_SECRET: &[u8] = b"ferrydeck/v1/secret";

/// Contents of `_vault.toml`. Contains no plaintext secrets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VaultFile {
    pub version: u32,
    pub master_password: PasswordUnlock,
}

/// The workspace key, wrapped with a key derived from the master password.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasswordUnlock {
    pub kdf: String,
    /// Argon2 memory cost in KiB.
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    /// Base64.
    pub salt: String,
    /// Wrapped workspace key, `fd1:` + base64(nonce || ciphertext).
    pub wrapped_key: String,
}

/// An unlocked workspace key. Wiped from memory when dropped.
pub struct Vault {
    key: Zeroizing<[u8; KEY_LEN]>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vault { .. }")
    }
}

/// Argon2id parameters for new vaults (OWASP recommendation: 64 MiB, 3 passes).
#[derive(Debug, Clone, Copy)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 1,
        }
    }
}

impl Vault {
    /// Create a new workspace key protected by `master_password`.
    /// Returns the unlocked vault and the file contents to store.
    pub fn create(master_password: &str, params: KdfParams) -> Result<(Vault, VaultFile)> {
        if master_password.is_empty() {
            return Err(Error::Vault("master password must not be empty".into()));
        }
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        random(key.as_mut())?;
        let mut salt = [0u8; SALT_LEN];
        random(&mut salt)?;

        let wrapping = derive(master_password, &salt, params)?;
        let wrapped_key = seal(&wrapping, key.as_ref(), AAD_KEY)?;
        let file = VaultFile {
            version: 1,
            master_password: PasswordUnlock {
                kdf: "argon2id".into(),
                memory_kib: params.memory_kib,
                iterations: params.iterations,
                parallelism: params.parallelism,
                salt: B64.encode(salt),
                wrapped_key,
            },
        };
        Ok((Vault { key }, file))
    }

    /// Unlock with the master password.
    pub fn unlock(file: &VaultFile, master_password: &str) -> Result<Vault> {
        let p = &file.master_password;
        if file.version != 1 || p.kdf != "argon2id" {
            return Err(Error::Vault("unsupported vault format".into()));
        }
        let salt = B64
            .decode(&p.salt)
            .map_err(|_| Error::Vault("corrupt vault file".into()))?;
        let params = KdfParams {
            memory_kib: p.memory_kib,
            iterations: p.iterations,
            parallelism: p.parallelism,
        };
        let wrapping = derive(master_password, &salt, params)?;
        let mut plain = open(&wrapping, &p.wrapped_key, AAD_KEY)
            .map_err(|_| Error::Vault("wrong master password".into()))?;
        if plain.len() != KEY_LEN {
            plain.zeroize();
            return Err(Error::Vault("corrupt vault file".into()));
        }
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        key.copy_from_slice(&plain);
        plain.zeroize();
        Ok(Vault { key })
    }

    /// Re-wrap the workspace key with a new master password. Stored passwords
    /// stay valid.
    pub fn change_master_password(
        &self,
        new_password: &str,
        params: KdfParams,
    ) -> Result<VaultFile> {
        if new_password.is_empty() {
            return Err(Error::Vault("master password must not be empty".into()));
        }
        let mut salt = [0u8; SALT_LEN];
        random(&mut salt)?;
        let wrapping = derive(new_password, &salt, params)?;
        Ok(VaultFile {
            version: 1,
            master_password: PasswordUnlock {
                kdf: "argon2id".into(),
                memory_kib: params.memory_kib,
                iterations: params.iterations,
                parallelism: params.parallelism,
                salt: B64.encode(salt),
                wrapped_key: seal(&wrapping, self.key.as_ref(), AAD_KEY)?,
            },
        })
    }

    /// Encrypt a password for storage in a connection file.
    pub fn encrypt(&self, password: &str) -> Result<EncryptedSecret> {
        Ok(EncryptedSecret(seal(
            &self.key,
            password.as_bytes(),
            AAD_SECRET,
        )?))
    }

    /// Decrypt a stored password.
    pub fn decrypt(&self, secret: &EncryptedSecret) -> Result<Zeroizing<String>> {
        let bytes = open(&self.key, &secret.0, AAD_SECRET).map_err(|_| {
            Error::Vault("password was encrypted with another workspace key".into())
        })?;
        String::from_utf8(bytes)
            .map(Zeroizing::new)
            .map_err(|_| Error::Vault("stored password is not valid UTF-8".into()))
    }
}

/// An encrypted password as stored in a connection file (`fd1:...`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EncryptedSecret(String);

impl EncryptedSecret {
    /// True for a placeholder without any ciphertext (e.g. a new, unsaved
    /// credential coming from the UI).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for EncryptedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EncryptedSecret(..)")
    }
}

/// Read `_vault.toml` from a workspace, if it has one.
pub fn read(root: &Path) -> Result<Option<VaultFile>> {
    let path = root.join(VAULT_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
    toml::from_str(&text).map(Some).map_err(|e| Error::Parse {
        path: path.clone(),
        message: e.to_string(),
    })
}

/// Write `_vault.toml` into a workspace.
pub fn write(root: &Path, file: &VaultFile) -> Result<()> {
    let path = root.join(VAULT_FILE);
    let mut text = String::from(
        "# FerryDeck workspace key, encrypted with the master password.\n\
         # Contains no plaintext secrets. Deleting this file makes all stored passwords unreadable.\n",
    );
    text.push_str(&toml::to_string_pretty(file).map_err(|e| Error::Vault(e.to_string()))?);
    fs::write(&path, text).map_err(|e| Error::io(&path, e))
}

fn random(buf: &mut [u8]) -> Result<()> {
    getrandom::fill(buf).map_err(|e| Error::Vault(format!("no secure random source: {e}")))
}

fn derive(password: &str, salt: &[u8], p: KdfParams) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let params = Params::new(p.memory_kib, p.iterations, p.parallelism, Some(KEY_LEN))
        .map_err(|e| Error::Vault(format!("invalid KDF parameters: {e}")))?;
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, out.as_mut())
        .map_err(|e| Error::Vault(format!("key derivation failed: {e}")))?;
    Ok(out)
}

fn seal(key: &[u8; KEY_LEN], plain: &[u8], aad: &[u8]) -> Result<String> {
    let cipher = XChaCha20Poly1305::new(&Key::from(*key));
    let mut nonce = [0u8; NONCE_LEN];
    random(&mut nonce)?;
    let ct = cipher
        .encrypt(&XNonce::from(nonce), Payload { msg: plain, aad })
        .map_err(|_| Error::Vault("encryption failed".into()))?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ct);
    Ok(format!("{SECRET_PREFIX}{}", B64.encode(out)))
}

fn open(key: &[u8; KEY_LEN], value: &str, aad: &[u8]) -> std::result::Result<Vec<u8>, ()> {
    let data = value
        .strip_prefix(SECRET_PREFIX)
        .and_then(|b| B64.decode(b).ok())
        .ok_or(())?;
    if data.len() < NONCE_LEN {
        return Err(());
    }
    let (nonce, ct) = data.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| ())?;
    XChaCha20Poly1305::new(&Key::from(*key))
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad })
        .map_err(|_| ())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Cheap parameters so tests stay fast. Never use these for real vaults.
    pub(crate) const TEST_PARAMS: KdfParams = KdfParams {
        memory_kib: 256,
        iterations: 1,
        parallelism: 1,
    };

    #[test]
    fn create_unlock_encrypt_decrypt() {
        let (vault, file) = Vault::create("correct horse", TEST_PARAMS).unwrap();
        let secret = vault.encrypt("example-only").unwrap();
        assert!(secret.0.starts_with("fd1:"));
        assert!(!format!("{secret:?}").contains("fd1:"));

        let again = Vault::unlock(&file, "correct horse").unwrap();
        assert_eq!(again.decrypt(&secret).unwrap().as_str(), "example-only");
    }

    #[test]
    fn wrong_password_is_rejected() {
        let (_, file) = Vault::create("correct horse", TEST_PARAMS).unwrap();
        let err = Vault::unlock(&file, "battery staple").unwrap_err();
        assert!(err.to_string().contains("wrong master password"));
    }

    #[test]
    fn secret_from_other_workspace_is_rejected() {
        let (a, _) = Vault::create("a", TEST_PARAMS).unwrap();
        let (b, _) = Vault::create("a", TEST_PARAMS).unwrap();
        let s = a.encrypt("x").unwrap();
        assert!(b.decrypt(&s).is_err());
    }

    #[test]
    fn tampering_is_detected() {
        let (vault, _) = Vault::create("pw", TEST_PARAMS).unwrap();
        let s = vault.encrypt("example-only").unwrap();
        let mut raw = B64.decode(&s.0[4..]).unwrap();
        *raw.last_mut().unwrap() ^= 1;
        let tampered = EncryptedSecret(format!("fd1:{}", B64.encode(raw)));
        assert!(vault.decrypt(&tampered).is_err());
    }

    #[test]
    fn change_master_password_keeps_secrets() {
        let (vault, _) = Vault::create("old", TEST_PARAMS).unwrap();
        let s = vault.encrypt("example-only").unwrap();
        let file = vault.change_master_password("new", TEST_PARAMS).unwrap();
        assert!(Vault::unlock(&file, "old").is_err());
        let v2 = Vault::unlock(&file, "new").unwrap();
        assert_eq!(v2.decrypt(&s).unwrap().as_str(), "example-only");
    }

    #[test]
    fn vault_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(dir.path()).unwrap().is_none());
        let (_, file) = Vault::create("pw", TEST_PARAMS).unwrap();
        write(dir.path(), &file).unwrap();
        assert_eq!(read(dir.path()).unwrap(), Some(file));
    }

    #[test]
    fn default_params_are_strong() {
        let p = KdfParams::default();
        assert!(p.memory_kib >= 19 * 1024 && p.iterations >= 2);
    }
}
