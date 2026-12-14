//! Importers for other connection managers.

pub mod rdcman;

use crate::workspace::Folder;

/// Result of an import.
#[derive(Debug, Clone, Default)]
pub struct ImportReport {
    /// The imported tree. Paths are relative to the import target folder.
    pub folder: Folder,
    /// Stored passwords found during the import, still in the source tool's
    /// protected form. The tree references each one as a
    /// [`Credential::Keychain`](crate::Credential::Keychain) entry; the caller is
    /// expected to decrypt them and put them into the OS keychain.
    /// They are never written to workspace files.
    pub secrets: Vec<ImportedSecret>,
    /// Human-readable notes about anything that could not be imported.
    pub warnings: Vec<String>,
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
