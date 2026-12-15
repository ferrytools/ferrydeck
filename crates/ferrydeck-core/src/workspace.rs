//! Workspaces on disk.
//!
//! A workspace is a plain directory that can be shared through Git, a network
//! drive, SharePoint or OneDrive:
//!
//! ```text
//! my-workspace/
//!   _folder.toml            # optional settings inherited by everything below
//!   Datacenter/
//!     _folder.toml
//!     dc01.toml             # one connection per file
//!     web-admin.toml
//!   Customers/
//!     ...
//! ```
//!
//! One file per connection keeps diffs small and merge conflicts rare when
//! several colleagues edit the same workspace.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::model::{Connection, Credential, FolderSettings, resolve_credential};
use crate::{Error, Result};

/// File name for folder settings.
pub const FOLDER_FILE: &str = "_folder.toml";
const EXTENSION: &str = "toml";

/// A folder in the workspace tree.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Folder {
    pub name: String,
    /// Path relative to the workspace root (empty for the root itself).
    pub path: PathBuf,
    pub settings: FolderSettings,
    pub folders: Vec<Folder>,
    pub connections: Vec<Entry>,
}

/// A connection together with the file it was loaded from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// Path relative to the workspace root.
    pub file: PathBuf,
    pub connection: Connection,
}

impl Folder {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Total number of connections in this folder and all subfolders.
    pub fn connection_count(&self) -> usize {
        self.connections.len()
            + self
                .folders
                .iter()
                .map(Folder::connection_count)
                .sum::<usize>()
    }
}

/// Load the whole workspace below `root`.
///
/// Hidden entries (starting with `.`, e.g. `.git`) are skipped. Folders and
/// connections are sorted by name.
pub fn load(root: &Path) -> Result<Folder> {
    if !root.is_dir() {
        return Err(Error::NotADirectory(root.to_path_buf()));
    }
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    load_folder(root, Path::new(""), name)
}

fn load_folder(root: &Path, rel: &Path, name: String) -> Result<Folder> {
    let dir = root.join(rel);
    let mut folder = Folder {
        name,
        path: rel.to_path_buf(),
        ..Folder::default()
    };

    let mut entries = fs::read_dir(&dir)
        .map_err(|e| Error::io(&dir, e))?
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|e| Error::io(&dir, e))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with('.') {
            continue;
        }
        let is_reserved = file_name.starts_with('_');
        let path = entry.path();
        let child_rel = rel.join(&file_name);
        if path.is_dir() {
            folder
                .folders
                .push(load_folder(root, &child_rel, file_name)?);
        } else if file_name == FOLDER_FILE {
            folder.settings = read_toml(&path)?;
        } else if !is_reserved && path.extension().is_some_and(|e| e == EXTENSION) {
            let connection: Connection = read_toml(&path)?;
            folder.connections.push(Entry {
                file: child_rel,
                connection,
            });
        }
    }

    folder
        .connections
        .sort_by_key(|e| e.connection.name.to_lowercase());
    Ok(folder)
}

/// Write `folder` (and everything below it) into the workspace at `root`,
/// under `folder.path`. Existing files with the same names are overwritten;
/// other files are left untouched.
pub fn write_tree(root: &Path, folder: &Folder) -> Result<()> {
    let dir = root.join(&folder.path);
    fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
    if !folder.settings.is_empty() {
        write_toml(&dir.join(FOLDER_FILE), &folder.settings)?;
    }
    for entry in &folder.connections {
        write_toml(&root.join(&entry.file), &entry.connection)?;
    }
    for child in &folder.folders {
        write_tree(root, child)?;
    }
    Ok(())
}

/// Save a single connection into the folder `folder_rel` and return the path
/// of the file written, relative to `root`.
pub fn save_connection(root: &Path, folder_rel: &Path, connection: &Connection) -> Result<PathBuf> {
    let dir = root.join(folder_rel);
    fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
    let file_name = unique_file_name(&dir, connection)?;
    let rel = folder_rel.join(file_name);
    write_toml(&root.join(&rel), connection)?;
    Ok(rel)
}

/// Pick a file name from the connection's name. If a different connection
/// already uses that name, a short id suffix is added.
fn unique_file_name(dir: &Path, connection: &Connection) -> Result<String> {
    let base = slug(&connection.name);
    let candidate = format!("{base}.{EXTENSION}");
    let path = dir.join(&candidate);
    if !path.exists() {
        return Ok(candidate);
    }
    let existing: Connection = read_toml(&path)?;
    if existing.id == connection.id {
        return Ok(candidate);
    }
    let short = &connection.id.simple().to_string()[..8];
    Ok(format!("{base}-{short}.{EXTENSION}"))
}

/// Check that `rel` is a plain relative path inside the workspace (no `..`,
/// no absolute paths, no hidden or reserved components) and return it.
///
/// Every path that comes from the UI must go through this function.
pub fn safe_rel(rel: &Path) -> Result<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.starts_with('.') || (s.starts_with('_') && s != FOLDER_FILE) {
                    return Err(Error::InvalidPath(rel.to_path_buf()));
                }
                out.push(part);
            }
            Component::CurDir => {}
            _ => return Err(Error::InvalidPath(rel.to_path_buf())),
        }
    }
    Ok(out)
}

fn safe_connection_file(rel: &Path) -> Result<PathBuf> {
    let rel = safe_rel(rel)?;
    let ok = rel.extension().is_some_and(|e| e == EXTENSION)
        && rel.file_name().is_some_and(|n| n != FOLDER_FILE);
    if ok {
        Ok(rel)
    } else {
        Err(Error::InvalidPath(rel))
    }
}

/// Read a single connection file.
pub fn read_connection(root: &Path, file: &Path) -> Result<Connection> {
    read_toml(&root.join(safe_connection_file(file)?))
}

/// Read a folder's settings (default settings if it has no `_folder.toml`).
pub fn read_folder_settings(root: &Path, folder: &Path) -> Result<FolderSettings> {
    let path = root.join(safe_rel(folder)?).join(FOLDER_FILE);
    if path.exists() {
        read_toml(&path)
    } else {
        Ok(FolderSettings::default())
    }
}

/// Overwrite an existing connection file (or create it) at `file`.
pub fn write_connection(root: &Path, file: &Path, connection: &Connection) -> Result<()> {
    let rel = safe_connection_file(file)?;
    let path = root.join(&rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
    }
    write_toml(&path, connection)
}

/// Delete a connection file.
pub fn delete_connection(root: &Path, file: &Path) -> Result<()> {
    let path = root.join(safe_connection_file(file)?);
    fs::remove_file(&path).map_err(|e| Error::io(&path, e))
}

/// Move a connection into another folder. Returns the new relative path.
pub fn move_connection(root: &Path, file: &Path, to_folder: &Path) -> Result<PathBuf> {
    let from = safe_connection_file(file)?;
    let to_folder = safe_rel(to_folder)?;
    if from.parent() == Some(to_folder.as_path()) {
        return Ok(from);
    }
    let connection: Connection = read_toml(&root.join(&from))?;
    let new_rel = save_connection(root, &to_folder, &connection)?;
    let old = root.join(&from);
    fs::remove_file(&old).map_err(|e| Error::io(&old, e))?;
    Ok(new_rel)
}

/// Check a folder name typed by a user.
fn folder_name(name: &str) -> Result<String> {
    let name = name.trim();
    let bad = name.is_empty()
        || name.starts_with('.')
        || name.starts_with('_')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
    if bad {
        Err(Error::InvalidPath(PathBuf::from(name)))
    } else {
        Ok(name.to_owned())
    }
}

/// Create a subfolder. Returns its relative path.
pub fn create_folder(root: &Path, parent: &Path, name: &str) -> Result<PathBuf> {
    let rel = safe_rel(parent)?.join(folder_name(name)?);
    let path = root.join(&rel);
    if path.exists() {
        return Err(Error::AlreadyExists(rel));
    }
    fs::create_dir_all(&path).map_err(|e| Error::io(&path, e))?;
    Ok(rel)
}

/// Rename a folder. Returns its new relative path.
pub fn rename_folder(root: &Path, folder: &Path, new_name: &str) -> Result<PathBuf> {
    let rel = safe_rel(folder)?;
    if rel.as_os_str().is_empty() {
        return Err(Error::InvalidPath(rel));
    }
    let new_rel = rel.with_file_name(folder_name(new_name)?);
    let to = root.join(&new_rel);
    if to.exists() {
        return Err(Error::AlreadyExists(new_rel));
    }
    let from = root.join(&rel);
    fs::rename(&from, &to).map_err(|e| Error::io(&from, e))?;
    Ok(new_rel)
}

/// Delete a folder and everything in it. The workspace root cannot be deleted.
pub fn delete_folder(root: &Path, folder: &Path) -> Result<()> {
    let rel = safe_rel(folder)?;
    if rel.as_os_str().is_empty() {
        return Err(Error::InvalidPath(rel));
    }
    let path = root.join(rel);
    fs::remove_dir_all(&path).map_err(|e| Error::io(&path, e))
}

/// Write a folder's `_folder.toml` (removed again when the settings are empty).
pub fn write_folder_settings(root: &Path, folder: &Path, settings: &FolderSettings) -> Result<()> {
    let path = root.join(safe_rel(folder)?).join(FOLDER_FILE);
    if settings.is_empty() {
        if path.exists() {
            fs::remove_file(&path).map_err(|e| Error::io(&path, e))?;
        }
        Ok(())
    } else {
        write_toml(&path, settings)
    }
}

/// The credential that applies to the connection in `file`, after resolving
/// inheritance from `_folder.toml` files up to the workspace root.
pub fn effective_credential(
    root: &Path,
    file: &Path,
    connection: &Connection,
) -> Result<Credential> {
    let rel = safe_connection_file(file)?;
    let mut settings = Vec::new();
    let mut dir = rel.parent().map(Path::to_path_buf).unwrap_or_default();
    loop {
        let path = root.join(&dir).join(FOLDER_FILE);
        if path.exists() {
            settings.push(read_toml::<FolderSettings>(&path)?);
        } else {
            settings.push(FolderSettings::default());
        }
        if !dir.pop() {
            break;
        }
    }
    Ok(resolve_credential(&connection.credential, settings.iter()).clone())
}

/// Turn a display name into a portable file name stem.
pub fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = true;
    for ch in name.chars() {
        let mapped = match ch {
            'ä' | 'Ä' => Some("ae"),
            'ö' | 'Ö' => Some("oe"),
            'ü' | 'Ü' => Some("ue"),
            'ß' => Some("ss"),
            _ => None,
        };
        if let Some(s) = mapped {
            out.push_str(s);
            last_dash = false;
        } else if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '.');
    if trimmed.is_empty() {
        "connection".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    toml::from_str(&text).map_err(|e| Error::Parse {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

fn write_toml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = toml::to_string_pretty(value).map_err(|e| Error::Parse {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    fs::write(path, text).map_err(|e| Error::io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Credential, Endpoint, RdpSettings, WebSettings};

    #[test]
    fn slug_is_portable() {
        assert_eq!(slug("DC 01 (Frankfurt)"), "dc-01-frankfurt");
        assert_eq!(slug("Büro-Drucker"), "buero-drucker");
        assert_eq!(slug("../../etc"), "etc");
        assert_eq!(slug("???"), "connection");
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        let rdp = Connection::new(
            "DC 01",
            Endpoint::Rdp(RdpSettings {
                host: "dc01.example.com".into(),
                port: None,
            }),
        );
        let web = Connection::new(
            "Intranet",
            Endpoint::Web(WebSettings {
                url: "https://intranet.example.com".into(),
            }),
        );
        save_connection(root, Path::new("Datacenter"), &rdp).unwrap();
        save_connection(root, Path::new(""), &web).unwrap();
        fs::create_dir(root.join(".git")).unwrap();

        let tree = load(root).unwrap();
        assert_eq!(tree.connection_count(), 2);
        assert_eq!(tree.folders.len(), 1, "hidden .git must be skipped");
        assert_eq!(tree.folders[0].name, "Datacenter");
        assert_eq!(tree.folders[0].connections[0].connection, rdp);
        assert_eq!(
            tree.folders[0].connections[0].file,
            Path::new("Datacenter").join("dc-01.toml")
        );
        assert_eq!(tree.connections[0].connection, web);
    }

    #[test]
    fn same_name_different_connection_gets_suffix() {
        let dir = tempfile::tempdir().unwrap();
        let a = Connection::new(
            "Server",
            Endpoint::Web(WebSettings {
                url: "https://a.example.com".into(),
            }),
        );
        let b = Connection::new(
            "Server",
            Endpoint::Web(WebSettings {
                url: "https://b.example.com".into(),
            }),
        );
        let pa = save_connection(dir.path(), Path::new(""), &a).unwrap();
        let pb = save_connection(dir.path(), Path::new(""), &b).unwrap();
        // Saving `a` again keeps its file.
        let pa2 = save_connection(dir.path(), Path::new(""), &a).unwrap();
        assert_eq!(pa, Path::new("server.toml"));
        assert_ne!(pa, pb);
        assert_eq!(pa, pa2);
    }

    #[test]
    fn safe_rel_rejects_escapes() {
        assert!(safe_rel(Path::new("../x")).is_err());
        assert!(safe_rel(Path::new("a/../../x")).is_err());
        assert!(safe_rel(Path::new("/etc/passwd")).is_err());
        assert!(safe_rel(Path::new(".git/config")).is_err());
        assert!(safe_rel(Path::new("_vault.toml")).is_err());
        assert_eq!(
            safe_rel(Path::new("./a/b.toml")).unwrap(),
            Path::new("a/b.toml")
        );
        assert!(
            write_connection(
                Path::new("/tmp"),
                Path::new("x/_folder.toml"),
                &Connection::new("x", Endpoint::Web(WebSettings { url: String::new() }))
            )
            .is_err()
        );
    }

    #[test]
    fn edit_move_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut c = Connection::new(
            "Box",
            Endpoint::Web(WebSettings {
                url: "https://a.example.com".into(),
            }),
        );
        let file = save_connection(root, Path::new(""), &c).unwrap();

        c.notes = "changed".into();
        write_connection(root, &file, &c).unwrap();
        assert_eq!(
            load(root).unwrap().connections[0].connection.notes,
            "changed"
        );

        let team = create_folder(root, Path::new(""), "Team A").unwrap();
        assert!(create_folder(root, Path::new(""), "Team A").is_err());
        assert!(create_folder(root, Path::new(""), "../evil").is_err());
        let moved = move_connection(root, &file, &team).unwrap();
        assert_eq!(moved, Path::new("Team A").join("box.toml"));
        let tree = load(root).unwrap();
        assert!(tree.connections.is_empty());
        assert_eq!(tree.folders[0].connections[0].connection, c);

        let renamed = rename_folder(root, &team, "Team B").unwrap();
        assert_eq!(load(root).unwrap().folders[0].name, "Team B");

        delete_connection(root, &renamed.join("box.toml")).unwrap();
        assert_eq!(load(root).unwrap().connection_count(), 0);
        assert!(delete_folder(root, Path::new("")).is_err());
        delete_folder(root, &renamed).unwrap();
        assert!(load(root).unwrap().folders.is_empty());
    }

    #[test]
    fn effective_credential_reads_parent_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shared = Credential::Bitwarden {
            item: "Admin".into(),
        };
        write_folder_settings(
            root,
            Path::new(""),
            &FolderSettings {
                credential: shared.clone(),
            },
        )
        .unwrap();
        let sub = create_folder(root, Path::new(""), "Sub").unwrap();
        let c = Connection::new(
            "X",
            Endpoint::Web(WebSettings {
                url: "https://x.example.com".into(),
            }),
        );
        let file = save_connection(root, &sub, &c).unwrap();
        assert_eq!(effective_credential(root, &file, &c).unwrap(), shared);

        // Empty settings remove the file again.
        write_folder_settings(root, Path::new(""), &FolderSettings::default()).unwrap();
        assert!(!root.join(FOLDER_FILE).exists());
        assert_eq!(
            effective_credential(root, &file, &c).unwrap(),
            Credential::Prompt { username: None }
        );
    }

    #[test]
    fn folder_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = Folder::new("ws");
        let mut team = Folder::new("Team");
        team.path = PathBuf::from("Team");
        team.settings.credential = Credential::Bitwarden {
            item: "team-admin".into(),
        };
        root.folders.push(team);
        write_tree(dir.path(), &root).unwrap();

        let loaded = load(dir.path()).unwrap();
        assert_eq!(
            loaded.folders[0].settings.credential,
            Credential::Bitwarden {
                item: "team-admin".into()
            }
        );
    }
}
