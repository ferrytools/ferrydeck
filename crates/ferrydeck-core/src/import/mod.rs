//! Importers for other connection managers.

pub mod rdcman;

use crate::workspace::Folder;

/// Result of an import.
#[derive(Debug, Clone, Default)]
pub struct ImportReport {
    /// The imported tree. Paths are relative to the import target folder.
    pub folder: Folder,
    /// Number of stored passwords that were found and deliberately dropped.
    /// FerryDeck never imports secrets into workspace files.
    pub passwords_skipped: usize,
    /// Human-readable notes about anything that could not be imported.
    pub warnings: Vec<String>,
}
