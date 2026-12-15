//! FerryDeck desktop app: thin Tauri layer over `ferrydeck-core`.

mod connect;
mod rdp;
mod rdp_embedded;
mod secrets;
mod state;
mod terminal;
mod workspace_cmds;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            workspace_cmds::initial_workspace,
            workspace_cmds::load_workspace,
            workspace_cmds::vault_status,
            workspace_cmds::create_vault,
            workspace_cmds::unlock_vault,
            workspace_cmds::lock_vault,
            workspace_cmds::import_rdcman,
            workspace_cmds::save_connection,
            workspace_cmds::delete_connection,
            workspace_cmds::duplicate_connection,
            workspace_cmds::create_folder,
            workspace_cmds::rename_folder,
            workspace_cmds::delete_folder,
            workspace_cmds::save_folder_settings,
            connect::prepare_connect,
            connect::open_rdp,
            connect::open_web,
            connect::copy_credential,
            rdp_embedded::rdp_open,
            rdp_embedded::rdp_input,
            rdp_embedded::rdp_resize,
            rdp_embedded::rdp_close,
            rdp_embedded::rdp_forget_certificate,
            terminal::ssh_open,
            terminal::ssh_write,
            terminal::ssh_resize,
            terminal::ssh_close,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FerryDeck");
}
