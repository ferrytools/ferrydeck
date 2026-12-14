//! FerryDeck desktop app: thin Tauri layer over `ferrydeck-core`.

use std::path::{Path, PathBuf};

use ferrydeck_core::{Folder, import, workspace};
use serde::Serialize;

/// Load a workspace directory and return its tree.
#[tauri::command]
fn load_workspace(path: PathBuf) -> Result<Folder, String> {
    workspace::load(&path).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ImportSummary {
    connections: usize,
    passwords_skipped: usize,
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
    let report = import::rdcman::import_str(&xml, Path::new(&stem)).map_err(|e| e.to_string())?;
    workspace::write_tree(&workspace_path, &report.folder).map_err(|e| e.to_string())?;
    Ok(ImportSummary {
        connections: report.folder.connection_count(),
        passwords_skipped: report.passwords_skipped,
        warnings: report.warnings,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![load_workspace, import_rdcman])
        .run(tauri::generate_context!())
        .expect("error while running FerryDeck");
}
