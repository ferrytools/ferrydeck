//! Shared application state.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use ferrydeck_core::vault::Vault;

use crate::rdp_embedded::RdpSession;
use crate::terminal::Session;

#[derive(Default)]
pub struct AppState {
    /// The unlocked vault and the workspace it belongs to.
    vault: Mutex<Option<(PathBuf, Vault)>>,
    pub sessions: Mutex<HashMap<u32, Session>>,
    /// Embedded RDP sessions.
    pub rdp: Mutex<HashMap<u32, RdpSession>>,
    next_session: AtomicU32,
}

impl AppState {
    pub fn with_vault<T>(&self, workspace: &Path, f: impl FnOnce(&Vault) -> T) -> Option<T> {
        let guard = self.vault.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_ref() {
            Some((path, v)) if path == workspace => Some(f(v)),
            _ => None,
        }
    }

    /// Like [`Self::with_vault`], but with a user-facing error when locked.
    pub fn require_vault<T>(
        &self,
        workspace: &Path,
        f: impl FnOnce(&Vault) -> Result<T, String>,
    ) -> Result<T, String> {
        self.with_vault(workspace, f).unwrap_or_else(|| {
            Err("The workspace vault is locked. Unlock it with the master password first.".into())
        })
    }

    pub fn set_vault(&self, workspace: PathBuf, v: Vault) {
        *self.vault.lock().unwrap_or_else(|e| e.into_inner()) = Some((workspace, v));
    }

    pub fn lock_vault(&self) {
        *self.vault.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn new_session_id(&self) -> u32 {
        self.next_session.fetch_add(1, Ordering::Relaxed) + 1
    }
}
