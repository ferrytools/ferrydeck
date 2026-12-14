//! Embedded SSH terminals.
//!
//! FerryDeck runs the system's OpenSSH client (`ssh`, included in Windows 10+,
//! macOS and Linux) in a pseudo terminal and streams it to an xterm.js
//! terminal in a tab. Using the real OpenSSH keeps `~/.ssh/config`, keys,
//! the SSH agent, jump hosts and `known_hosts` working exactly as on the
//! command line. Host keys are accepted on first use and checked afterwards
//! (`StrictHostKeyChecking=accept-new`).
//!
//! A password from the vault is typed in automatically the first time the
//! server asks for one. It is never passed on the command line or in the
//! environment.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use base64::Engine;
use ferrydeck_core::Endpoint;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use zeroize::Zeroizing;

use crate::connect::{load, resolve};
use crate::state::AppState;

pub struct Session {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TermEvent {
    /// Output bytes, base64-encoded.
    Data {
        data: String,
    },
    Exit,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(2),
        cols: cols.max(2),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// The OpenSSH arguments for a connection.
fn ssh_args(host: &str, port: u16, username: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "-o".into(),
        "StrictHostKeyChecking=accept-new".into(),
        "-p".into(),
        port.to_string(),
    ];
    if let Some(u) = username {
        args.push("-l".into());
        args.push(u.into());
    }
    // `--` so that a host starting with "-" can never become an option.
    args.push("--".into());
    args.push(host.into());
    args
}

/// Does the terminal output end with a password prompt?
fn is_password_prompt(tail: &str) -> bool {
    let last_line = tail.rsplit(['\n', '\r']).next().unwrap_or("").trim_end();
    let lower = last_line.to_lowercase();
    lower.ends_with(':') && (lower.contains("password") || lower.contains("passwort"))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn ssh_open(
    app: AppHandle,
    workspace_path: PathBuf,
    file: PathBuf,
    username: Option<String>,
    password: Option<String>,
    cols: u16,
    rows: u16,
    on_event: Channel<TermEvent>,
    state: State<AppState>,
) -> Result<u32, String> {
    let (connection, credential) = load(&workspace_path, &file)?;
    let Endpoint::Ssh(ssh) = &connection.endpoint else {
        return Err("not an SSH connection".into());
    };
    let r = resolve(&state, &workspace_path, &credential, username, password)?;

    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(|e| e.to_string())?;
    let mut cmd = CommandBuilder::new("ssh");
    cmd.args(ssh_args(
        &ssh.host,
        ssh.effective_port(),
        r.username.as_deref(),
    ));
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        cmd.cwd(home);
    }
    let child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("could not start ssh (is OpenSSH installed?): {e}"))?;
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = Arc::new(Mutex::new(
        pair.master.take_writer().map_err(|e| e.to_string())?,
    ));
    let id = state.new_session_id();

    let thread_writer = writer.clone();
    let mut pending_password: Option<Zeroizing<String>> = r.password;
    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut tail = String::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let chunk = &buf[..n];
                    if pending_password.is_some() {
                        tail.push_str(&String::from_utf8_lossy(chunk));
                        if tail.len() > 512 {
                            tail = tail[tail.len() - 256..].to_owned();
                        }
                        if is_password_prompt(&tail)
                            && let Some(pw) = pending_password.take()
                        {
                            let mut w = thread_writer.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = w.write_all(pw.as_bytes());
                            let _ = w.write_all(b"\r");
                            let _ = w.flush();
                        }
                    }
                    let data = base64::engine::general_purpose::STANDARD.encode(chunk);
                    if on_event.send(TermEvent::Data { data }).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = on_event.send(TermEvent::Exit);
        if let Some(mut s) = app
            .state::<AppState>()
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id)
        {
            let _ = s.child.wait();
        }
    });

    state
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            id,
            Session {
                writer,
                master: pair.master,
                child,
            },
        );
    Ok(id)
}

#[tauri::command]
pub fn ssh_write(id: u32, data: String, state: State<AppState>) -> Result<(), String> {
    let sessions = state.sessions.lock().unwrap_or_else(|e| e.into_inner());
    let s = sessions.get(&id).ok_or("session closed")?;
    let mut w = s.writer.lock().unwrap_or_else(|e| e.into_inner());
    w.write_all(data.as_bytes())
        .and_then(|_| w.flush())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn ssh_resize(id: u32, cols: u16, rows: u16, state: State<AppState>) -> Result<(), String> {
    let sessions = state.sessions.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = sessions.get(&id) {
        s.master
            .resize(size(cols, rows))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn ssh_close(id: u32, state: State<AppState>) {
    let session = state
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    if let Some(mut s) = session {
        let _ = s.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_password_prompts() {
        assert!(is_password_prompt("admin@192.0.2.10's password: "));
        assert!(is_password_prompt(
            "Welcome\r\n(admin@host.example.com) Password:"
        ));
        assert!(is_password_prompt("Passwort für admin:"));
        assert!(!is_password_prompt("Last login: Mon\r\nadmin@host:~$ "));
        assert!(!is_password_prompt(
            "Your password will expire in 3 days\r\n$ "
        ));
    }

    #[test]
    fn host_cannot_inject_options() {
        let args = ssh_args("-oProxyCommand=evil", 22, Some("admin"));
        assert_eq!(args[args.len() - 2], "--");
        assert_eq!(args.last().unwrap(), "-oProxyCommand=evil");
    }
}
