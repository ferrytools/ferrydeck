//! Importers for other connection managers.

pub mod rdcman;

use crate::model::Credential;
use crate::workspace::Folder;

/// Result of an import.
#[derive(Debug, Clone, Default)]
pub struct ImportReport {
    /// The imported tree. Paths are relative to the import target folder.
    pub folder: Folder,
    /// Stored passwords found during the import, still in the source tool's
    /// protected form. Until [`ImportReport::resolve_secrets`] is called, the
    /// tree refers to each one through a placeholder
    /// [`Credential::Keychain`] entry named [`ImportedSecret::entry`].
    pub secrets: Vec<ImportedSecret>,
    /// Human-readable notes about anything that could not be imported.
    pub warnings: Vec<String>,
}

impl ImportReport {
    /// Replace the placeholder credential of every imported secret with the
    /// credential returned by `resolve` (typically [`Credential::Stored`]).
    /// Where `resolve` returns `None`, the credential becomes a prompt that
    /// keeps the username.
    pub fn resolve_secrets(
        &mut self,
        mut resolve: impl FnMut(&ImportedSecret) -> Option<Credential>,
    ) {
        let resolved: Vec<(String, Credential)> = self
            .secrets
            .iter()
            .map(|s| {
                let c = resolve(s).unwrap_or_else(|| Credential::Prompt {
                    username: s.username.clone(),
                });
                (s.entry.clone(), c)
            })
            .collect();
        replace_in(&mut self.folder, &resolved);
        self.secrets.clear();
    }
}

fn replace_in(folder: &mut Folder, resolved: &[(String, Credential)]) {
    let fix = |c: &mut Credential| {
        if let Credential::Keychain { entry, .. } = c
            && let Some((_, new)) = resolved.iter().find(|(e, _)| e == entry)
        {
            *c = new.clone();
        }
    };
    fix(&mut folder.settings.credential);
    for e in &mut folder.connections {
        fix(&mut e.connection.credential);
    }
    for child in &mut folder.folders {
        replace_in(child, resolved);
    }
}

/// A password found during an import, not yet decrypted.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportedSecret {
    /// Keychain entry the tree refers to.
    pub entry: String,
    pub username: Option<String>,
    /// How the password is protected in the source file.
    pub protection: Protection,
    /// The protected password as found in the source file (base64).
    pub protected: String,
}

/// Do not print protected blobs in logs.
impl std::fmt::Debug for ImportedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportedSecret")
            .field("entry", &self.entry)
            .field("username", &self.username)
            .field("protection", &self.protection)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    /// Windows DPAPI, bound to the Windows user who saved it. Can only be
    /// decrypted on Windows by that same user.
    WindowsDpapi,
}
