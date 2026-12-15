//! Tauri commands for workspaces, folders, connections and the vault.

use std::path::{Path, PathBuf};

use ferrydeck_core::vault::{self, KdfParams, Vault};
use ferrydeck_core::{Connection, Credential, Folder, FolderSettings, import, workspace};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::secrets;
use crate::state::AppState;

fn err(e: impl ToString) -> String {
    e.to_string()
}

/// Workspace folder given on the command line (`ferrydeck <folder>`), if any.
#[tauri::command]
pub fn initial_workspace() -> Option<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| p.is_dir())
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
}

/// Load a workspace directory and return its tree.
#[tauri::command]
pub fn load_workspace(path: PathBuf) -> Result<Folder, String> {
    workspace::load(&path).map_err(|e| e.to_string())
}

/// `"none"` (no vault yet), `"locked"` or `"unlocked"`.
#[tauri::command]
pub fn vault_status(
    workspace_path: PathBuf,
    state: State<AppState>,
) -> Result<&'static str, String> {
    if state.with_vault(&workspace_path, |_| ()).is_some() {
        return Ok("unlocked");
    }
    match vault::read(&workspace_path).map_err(|e| e.to_string())? {
        Some(_) => Ok("locked"),
        None => Ok("none"),
    }
}

/// Create the workspace vault with a new master password.
#[tauri::command]
pub fn create_vault(
    workspace_path: PathBuf,
    master_password: String,
    state: State<AppState>,
) -> Result<(), String> {
    if vault::read(&workspace_path)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err("this workspace already has a vault".into());
    }
    let master_password = zeroize::Zeroizing::new(master_password);
    let (v, file) =
        Vault::create(&master_password, KdfParams::default()).map_err(|e| e.to_string())?;
    vault::write(&workspace_path, &file).map_err(|e| e.to_string())?;
    state.set_vault(workspace_path, v);
    Ok(())
}

/// Unlock the workspace vault with the master password.
#[tauri::command]
pub fn unlock_vault(
    workspace_path: PathBuf,
    master_password: String,
    state: State<AppState>,
) -> Result<(), String> {
    let master_password = zeroize::Zeroizing::new(master_password);
    let file = vault::read(&workspace_path)
        .map_err(|e| e.to_string())?
        .ok_or("this workspace has no vault")?;
    let v = Vault::unlock(&file, &master_password).map_err(|e| e.to_string())?;
    state.set_vault(workspace_path, v);
    Ok(())
}

#[tauri::command]
pub fn lock_vault(state: State<AppState>) {
    state.lock_vault();
}

#[derive(Serialize)]
pub struct ImportSummary {
    connections: usize,
    passwords_imported: usize,
    passwords_failed: usize,
    warnings: Vec<String>,
}

/// Import an RDCMan `.rdg` file into a subfolder of the workspace.
///
/// Stored passwords are decrypted and re-encrypted with the workspace key, so
/// the vault must be unlocked if the file contains any.
#[tauri::command]
pub fn import_rdcman(
    rdg_path: PathBuf,
    workspace_path: PathBuf,
    state: State<AppState>,
) -> Result<ImportSummary, String> {
    let xml =
        std::fs::read_to_string(&rdg_path).map_err(|e| format!("{}: {e}", rdg_path.display()))?;
    let stem = rdg_path
        .file_stem()
        .map(|s| workspace::slug(&s.to_string_lossy()))
        .unwrap_or_else(|| "rdcman-import".into());
    let mut report =
        import::rdcman::import_str(&xml, Path::new(&stem)).map_err(|e| e.to_string())?;

    let found = report.secrets.len();
    let mut failed = 0;
    if found > 0 {
        let mut warnings = Vec::new();
        state
            .with_vault(&workspace_path, |v| {
                report.resolve_secrets(|s| {
                    let stored = secrets::unprotect(s)
                        .and_then(|pw| v.encrypt(&pw).map_err(|e| e.to_string()));
                    match stored {
                        Ok(password) => Some(Credential::Stored {
                            username: s.username.clone(),
                            password,
                        }),
                        Err(e) => {
                            failed += 1;
                            warnings.push(format!(
                                "password for {} not imported: {e}",
                                s.username.as_deref().unwrap_or("(no username)")
                            ));
                            None
                        }
                    }
                });
            })
            .ok_or(
                "This file contains saved passwords. Create or unlock the workspace vault first.",
            )?;
        report.warnings.extend(warnings);
    }

    workspace::write_tree(&workspace_path, &report.folder).map_err(|e| e.to_string())?;
    Ok(ImportSummary {
        connections: report.folder.connection_count(),
        passwords_imported: found - failed,
        passwords_failed: failed,
        warnings: report.warnings,
    })
}

/// Fill in a password typed in the editor: encrypt it into the vault for
/// `stored`, write it to the OS keychain for `keychain`.
fn apply_new_password(
    state: &AppState,
    root: &Path,
    credential: &mut Credential,
    new_password: Option<String>,
    keychain_hint: &str,
) -> Result<(), String> {
    let new_password = new_password
        .filter(|p| !p.is_empty())
        .map(zeroize::Zeroizing::new);
    match credential {
        Credential::Stored { password, .. } => {
            if let Some(pw) = &new_password {
                *password = state.require_vault(root, |v| v.encrypt(pw).map_err(err))?;
            } else if password.is_empty() {
                return Err("Enter a password to store.".into());
            }
        }
        Credential::Keychain { entry, .. } => {
            if entry.trim().is_empty() {
                *entry = format!("ferrydeck-{keychain_hint}");
            }
            if let Some(pw) = &new_password {
                keyring::Entry::new(ferrydeck_core::model::KEYCHAIN_SERVICE, entry)
                    .and_then(|e| e.set_password(pw))
                    .map_err(|e| format!("could not save to the OS keychain: {e}"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct SaveConnection {
    /// Folder the connection should end up in.
    folder: PathBuf,
    /// Existing file when editing, `None` for a new connection.
    file: Option<PathBuf>,
    connection: Connection,
    new_password: Option<String>,
}

/// Create or update a connection. Returns its (possibly new) file path.
#[tauri::command]
pub fn save_connection(
    workspace_path: PathBuf,
    req: SaveConnection,
    state: State<AppState>,
) -> Result<PathBuf, String> {
    let SaveConnection {
        folder,
        file,
        mut connection,
        new_password,
    } = req;
    connection.name = connection.name.trim().to_owned();
    connection.validate()?;
    let hint = connection.id.simple().to_string();
    apply_new_password(
        &state,
        &workspace_path,
        &mut connection.credential,
        new_password,
        &hint,
    )?;
    match file {
        Some(file) => {
            workspace::write_connection(&workspace_path, &file, &connection).map_err(err)?;
            workspace::move_connection(&workspace_path, &file, &folder).map_err(err)
        }
        None => workspace::save_connection(
            &workspace_path,
            &workspace::safe_rel(&folder).map_err(err)?,
            &connection,
        )
        .map_err(err),
    }
}

#[tauri::command]
pub fn delete_connection(workspace_path: PathBuf, file: PathBuf) -> Result<(), String> {
    workspace::delete_connection(&workspace_path, &file).map_err(err)
}

/// Copy a connection (new id, name with " (copy)") into the same folder.
#[tauri::command]
pub fn duplicate_connection(workspace_path: PathBuf, file: PathBuf) -> Result<PathBuf, String> {
    let mut c = workspace::read_connection(&workspace_path, &file).map_err(err)?;
    c.id = uuid::Uuid::new_v4();
    c.name = format!("{} (copy)", c.name);
    let folder = workspace::safe_rel(file.parent().unwrap_or(Path::new(""))).map_err(err)?;
    workspace::save_connection(&workspace_path, &folder, &c).map_err(err)
}

#[tauri::command]
pub fn create_folder(
    workspace_path: PathBuf,
    parent: PathBuf,
    name: String,
) -> Result<PathBuf, String> {
    workspace::create_folder(&workspace_path, &parent, &name).map_err(err)
}

#[tauri::command]
pub fn rename_folder(
    workspace_path: PathBuf,
    folder: PathBuf,
    name: String,
) -> Result<PathBuf, String> {
    workspace::rename_folder(&workspace_path, &folder, &name).map_err(err)
}

#[tauri::command]
pub fn delete_folder(workspace_path: PathBuf, folder: PathBuf) -> Result<(), String> {
    workspace::delete_folder(&workspace_path, &folder).map_err(err)
}

#[tauri::command]
pub fn save_folder_settings(
    workspace_path: PathBuf,
    folder: PathBuf,
    mut settings: FolderSettings,
    new_password: Option<String>,
    state: State<AppState>,
) -> Result<(), String> {
    let hint = format!("folder-{}", workspace::slug(&folder.to_string_lossy()));
    apply_new_password(
        &state,
        &workspace_path,
        &mut settings.credential,
        new_password,
        &hint,
    )?;
    workspace::write_folder_settings(&workspace_path, &folder, &settings).map_err(err)
}
