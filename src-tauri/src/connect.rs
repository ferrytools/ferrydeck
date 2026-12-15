//! Resolving credentials and opening RDP and web connections.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use ferrydeck_core::model::KEYCHAIN_SERVICE;
use ferrydeck_core::{Connection, Credential, Endpoint, workspace};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;
use zeroize::Zeroizing;

use crate::rdp;
use crate::state::AppState;

/// Username and password to use for one connection attempt.
pub struct Resolved {
    pub username: Option<String>,
    pub password: Option<Zeroizing<String>>,
    /// The credential source asks the user (prompt, or an integration that
    /// is not available yet).
    pub ask: bool,
}

pub fn load(root: &Path, file: &Path) -> Result<(Connection, Credential), String> {
    let connection = workspace::read_connection(root, file).map_err(|e| e.to_string())?;
    connection.validate()?;
    let credential =
        workspace::effective_credential(root, file, &connection).map_err(|e| e.to_string())?;
    Ok((connection, credential))
}

/// Resolve the effective credential to a username and password.
/// `username` / `password` are what the user typed into the prompt, if any.
pub fn resolve(
    state: &AppState,
    root: &Path,
    credential: &Credential,
    username: Option<String>,
    password: Option<String>,
) -> Result<Resolved, String> {
    let typed = password.filter(|p| !p.is_empty()).map(Zeroizing::new);
    let typed_user = username.filter(|u| !u.is_empty());
    let mut r = match credential {
        Credential::Stored { username, password } => Resolved {
            username: username.clone(),
            password: Some(
                state.require_vault(root, |v| v.decrypt(password).map_err(|e| e.to_string()))?,
            ),
            ask: false,
        },
        Credential::Keychain { entry, username } => {
            let stored = keyring::Entry::new(KEYCHAIN_SERVICE, entry)
                .and_then(|e| e.get_password())
                .ok()
                .map(Zeroizing::new);
            Resolved {
                username: username.clone(),
                ask: stored.is_none(),
                password: stored,
            }
        }
        Credential::Prompt { username } => Resolved {
            username: username.clone(),
            password: None,
            ask: true,
        },
        Credential::SshAgent { username } => Resolved {
            username: username.clone(),
            password: None,
            ask: false,
        },
        // Not integrated yet: ask instead.
        Credential::Bitwarden { .. } | Credential::Keepassxc { .. } => Resolved {
            username: None,
            password: None,
            ask: true,
        },
        Credential::CurrentUser | Credential::None | Credential::Inherit => Resolved {
            username: None,
            password: None,
            ask: false,
        },
    };
    if typed.is_some() {
        r.password = typed;
    }
    if typed_user.is_some() {
        r.username = typed_user;
    }
    Ok(r)
}

#[derive(Serialize)]
pub struct PrepareInfo {
    protocol: &'static str,
    username: Option<String>,
    /// Ask the user for a password before connecting.
    needs_password: bool,
    /// Ask the user for a username too.
    needs_username: bool,
    /// Human-readable source of the credential, for the prompt.
    source: String,
    /// A password is available without asking.
    has_password: bool,
    /// The credential is the current OS login (single sign-on), which only
    /// the system's own RDP client can use.
    current_user: bool,
}

/// Find out what the UI must ask before connecting.
#[tauri::command]
pub fn prepare_connect(
    workspace_path: PathBuf,
    file: PathBuf,
    state: State<AppState>,
) -> Result<PrepareInfo, String> {
    let (connection, credential) = load(&workspace_path, &file)?;
    let source = match &credential {
        Credential::Bitwarden { item } => {
            format!("Bitwarden item \"{item}\" (integration not available yet)")
        }
        Credential::Keepassxc { entry } => {
            format!("KeePassXC entry \"{entry}\" (integration not available yet)")
        }
        Credential::Keychain { .. } => "OS keychain (no password saved yet)".into(),
        _ => String::new(),
    };
    let r = resolve(&state, &workspace_path, &credential, None, None)?;
    let is_web = matches!(connection.endpoint, Endpoint::Web(_));
    Ok(PrepareInfo {
        protocol: connection.endpoint.protocol_name(),
        needs_password: r.ask && r.password.is_none() && !is_web,
        needs_username: r.ask && r.username.is_none() && !is_web,
        has_password: r.password.is_some(),
        current_user: matches!(credential, Credential::CurrentUser),
        username: r.username,
        source,
    })
}

/// Open an RDP connection with the platform's native client.
#[tauri::command]
pub fn open_rdp(
    app: AppHandle,
    workspace_path: PathBuf,
    file: PathBuf,
    username: Option<String>,
    password: Option<String>,
    ignore_certificates: bool,
    state: State<AppState>,
) -> Result<String, String> {
    let (connection, credential) = load(&workspace_path, &file)?;
    let Endpoint::Rdp(rdp) = &connection.endpoint else {
        return Err("not an RDP connection".into());
    };
    let r = resolve(&state, &workspace_path, &credential, username, password)?;
    rdp::launch(&app, &connection.name, rdp, &r, ignore_certificates)
}

/// Open a website in a FerryDeck window or the default browser.
#[tauri::command]
pub fn open_web(
    app: AppHandle,
    workspace_path: PathBuf,
    file: PathBuf,
    in_app: bool,
) -> Result<(), String> {
    let (connection, _) = load(&workspace_path, &file)?;
    let Endpoint::Web(web) = &connection.endpoint else {
        return Err("not a web connection".into());
    };
    let url: tauri::Url = web.url.parse().map_err(|e| format!("invalid URL: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only http and https URLs can be opened".into());
    }
    if !in_app {
        return app
            .opener()
            .open_url(url.as_str(), None::<&str>)
            .map_err(|e| e.to_string());
    }
    let label = format!("web-{}", connection.id.simple());
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(&app, label, WebviewUrl::External(url))
        .title(format!("{} - FerryDeck", connection.name))
        .inner_size(1200.0, 800.0)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Seconds after which a copied password is removed from the clipboard.
const CLIPBOARD_CLEAR_SECS: u64 = 30;

/// Copy the username or password of a connection to the clipboard.
/// Passwords never travel to the UI; they go straight to the clipboard and are
/// cleared again after 30 seconds.
#[tauri::command]
pub fn copy_credential(
    app: AppHandle,
    workspace_path: PathBuf,
    file: PathBuf,
    field: String,
    state: State<AppState>,
) -> Result<(), String> {
    let (_, credential) = load(&workspace_path, &file)?;
    let r = resolve(&state, &workspace_path, &credential, None, None)?;
    match field.as_str() {
        "username" => {
            let user = r.username.ok_or("no username stored for this connection")?;
            app.clipboard().write_text(user).map_err(|e| e.to_string())
        }
        "password" => {
            let pw = r.password.ok_or("no password stored for this connection")?;
            copy_secret_temporarily(&app, &pw)
        }
        _ => Err("unknown field".into()),
    }
}

/// Put a secret on the clipboard and clear it after a while, unless the user
/// copied something else in the meantime.
pub fn copy_secret_temporarily(app: &AppHandle, secret: &str) -> Result<(), String> {
    app.clipboard()
        .write_text(secret.to_owned())
        .map_err(|e| e.to_string())?;
    let app = app.clone();
    let secret = Zeroizing::new(secret.to_owned());
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(CLIPBOARD_CLEAR_SECS));
        if app.clipboard().read_text().ok().as_deref() == Some(secret.as_str()) {
            let _ = app.clipboard().write_text(String::new());
        }
    });
    Ok(())
}
