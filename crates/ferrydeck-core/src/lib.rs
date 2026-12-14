//! Core library of FerryDeck: the connection model, workspace storage and
//! importers. It has no UI and no network code, so it can be tested and
//! reused on its own (e.g. by a future CLI or sync server).

pub mod import;
pub mod model;
pub mod vault;
pub mod workspace;

use std::path::{Path, PathBuf};

pub use model::{Connection, Credential, Endpoint, FolderSettings};
pub use workspace::{Entry, Folder};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} is not a directory")]
    NotADirectory(PathBuf),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("invalid path: {0}")]
    InvalidPath(PathBuf),
    #[error("already exists: {0}")]
    AlreadyExists(PathBuf),
    #[error("vault: {0}")]
    Vault(String),
    #[error("import failed: {0}")]
    Import(String),
}

impl Error {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Error::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
