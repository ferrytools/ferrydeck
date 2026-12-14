//! FerryDeck desktop app: thin Tauri layer over `ferrydeck-core`.

mod secrets;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ferrydeck_core::vault::{self, KdfParams, Vault};
use ferrydeck_core::{Credential, Folder, import, workspace};
use serde::Serialize;
use tauri::State;

/// The unlocked vault of the currently open workspace, if any.
#[derive(Default)]
struct AppState {
    vault: Mutex<Option<(PathBuf, Vault)>>,
}

impl AppState {
    fn with_vault<T>(&self, workspace: &Path, f: impl FnOnce(&Vault) -> T) -> Option<T> {
        let guard = self.vault.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_ref() {
            Some((path, v)) if path == workspace => Some(f(v)),
            _ => None,
        }
    }

    fn set(&self, workspace: PathBuf, v: Vault) {
        *self.vault.lock().unwrap_or_else(|e| e.into_inner()) = Some((workspace, v));
    }
}

/// Load a workspace directory and return its tree.
#[tauri::command]
fn load_workspace(path: PathBuf) -> Result<Folder, String> {
    workspace::load(&path).map_err(|e| e.to_string())
}

/// `"none"` (no vault yet), `"locked"` or `"unlocked"`.
#[tauri::command]
fn vault_status(workspace_path: PathBuf, state: State<AppState>) -> Result<&'static str, String> {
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
fn create_vault(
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
    state.set(workspace_path, v);
    Ok(())
}

/// Unlock the workspace vault with the master password.
#[tauri::command]
fn unlock_vault(
    workspace_path: PathBuf,
    master_password: String,
    state: State<AppState>,
) -> Result<(), String> {
    let master_password = zeroize::Zeroizing::new(master_password);
    let file = vault::read(&workspace_path)
        .map_err(|e| e.to_string())?
        .ok_or("this workspace has no vault")?;
    let v = Vault::unlock(&file, &master_password).map_err(|e| e.to_string())?;
    state.set(workspace_path, v);
    Ok(())
}

#[tauri::command]
fn lock_vault(state: State<AppState>) {
    *state.vault.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[derive(Serialize)]
struct ImportSummary {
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
fn import_rdcman(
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            load_workspace,
            vault_status,
            create_vault,
            unlock_vault,
            lock_vault,
            import_rdcman
        ])
        .run(tauri::generate_context!())
        .expect("error while running FerryDeck");
}
