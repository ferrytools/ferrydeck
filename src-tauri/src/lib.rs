//! FerryDeck desktop app: thin Tauri layer over `ferrydeck-core`.

mod secrets;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ferrydeck_core::{Credential, Folder, import, workspace};
use serde::Serialize;

/// Load a workspace directory and return its tree.
#[tauri::command]
fn load_workspace(path: PathBuf) -> Result<Folder, String> {
    workspace::load(&path).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ImportSummary {
    connections: usize,
    passwords_imported: usize,
    passwords_failed: usize,
    warnings: Vec<String>,
}

/// Import an RDCMan `.rdg` file into a subfolder of the workspace.
#[tauri::command]
fn import_rdcman(rdg_path: PathBuf, workspace_path: PathBuf) -> Result<ImportSummary, String> {
    let xml =
        std::fs::read_to_string(&rdg_path).map_err(|e| format!("{}: {e}", rdg_path.display()))?;
    let stem = rdg_path
        .file_stem()
        .map(|s| workspace::slug(&s.to_string_lossy()))
        .unwrap_or_else(|| "rdcman-import".into());
    let mut report =
        import::rdcman::import_str(&xml, Path::new(&stem)).map_err(|e| e.to_string())?;

    // Move stored passwords into the OS keychain. Where that fails (e.g. not on
    // Windows, or saved by another user), fall back to asking on connect.
    let mut failed = HashSet::new();
    for secret in &report.secrets {
        if let Err(e) = secrets::store_in_keychain(secret) {
            report.warnings.push(format!(
                "password for {} not imported: {e}",
                secret.username.as_deref().unwrap_or("(no username)")
            ));
            failed.insert(secret.entry.clone());
        }
    }
    if !failed.is_empty() {
        replace_failed_keychain_refs(&mut report.folder, &failed);
    }

    workspace::write_tree(&workspace_path, &report.folder).map_err(|e| e.to_string())?;
    Ok(ImportSummary {
        connections: report.folder.connection_count(),
        passwords_imported: report.secrets.len() - failed.len(),
        passwords_failed: failed.len(),
        warnings: report.warnings,
    })
}

/// Turn keychain references whose secret could not be stored into prompts.
fn replace_failed_keychain_refs(folder: &mut Folder, failed: &HashSet<String>) {
    fn fix(credential: &mut Credential, failed: &HashSet<String>) {
        if let Credential::Keychain { entry, username } = credential
            && failed.contains(entry)
        {
            *credential = Credential::Prompt {
                username: username.take(),
            };
        }
    }
    fix(&mut folder.settings.credential, failed);
    for e in &mut folder.connections {
        fix(&mut e.connection.credential, failed);
    }
    for child in &mut folder.folders {
        replace_failed_keychain_refs(child, failed);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![load_workspace, import_rdcman])
        .run(tauri::generate_context!())
        .expect("error while running FerryDeck");
}
