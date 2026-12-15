//! RDP sessions inside a FerryDeck tab, built on IronRDP's client library.
//!
//! The session runs on the Tauri async runtime. Screen updates are sent to
//! the UI as binary messages on a [`Channel`]; everything else (connected,
//! pointer shape, errors, end of session) as JSON. Mouse and keyboard input
//! comes back through [`rdp_input`].
//!
//! Binary frame layout (little endian):
//! `b'F'`, `x: u16`, `y: u16`, `w: u16`, `h: u16`, then `w * h` RGBA pixels.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferrydeck_core::model::Endpoint;
use ironrdp::input::{Database, MouseButton, MousePosition, Operation, Scancode, WheelRotations};
use ironrdp::pdu::rdp::capability_sets::MajorPlatformType;
use ironrdp_client::config::{ClipboardType, ConfigBuilder, Destination};
use ironrdp_client::output_channel::output_channel;
use ironrdp_client::rdp::{
    AutoReconnectDecision, RdpClient, RdpInputEvent, RdpInputSender, RdpOutputEvent,
};
use ironrdp_tls::CertificateValidation;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State};

use crate::connect::{load, resolve};
use crate::state::AppState;

/// A running embedded RDP session.
pub struct RdpSession {
    input: RdpInputSender,
    keys: Database,
}

/// Messages to the UI (everything except screen updates).
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum RdpEvent {
    Connected,
    /// The remote desktop has this size now (after connect or resize).
    Size {
        width: u16,
        height: u16,
    },
    /// Custom pointer shape as RGBA pixels (base64).
    Pointer {
        width: u16,
        height: u16,
        hotspot_x: u16,
        hotspot_y: u16,
        data: String,
    },
    PointerDefault,
    PointerHidden,
    Reconnecting,
    Error {
        message: String,
    },
    Closed {
        reason: String,
        /// The connection failed because the server certificate changed.
        certificate_changed: bool,
    },
}

/// Input from the UI.
#[derive(Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputEvent {
    Move {
        x: u16,
        y: u16,
    },
    Button {
        button: u8,
        down: bool,
    },
    Wheel {
        vertical: bool,
        delta: i16,
    },
    /// `code` is the DOM `KeyboardEvent.code`, i.e. the physical key.
    Key {
        code: String,
        down: bool,
    },
    /// Release everything that is still pressed (e.g. when the tab loses focus).
    ReleaseAll,
    CtrlAltDel,
}

fn send_json(channel: &Channel<InvokeResponseBody>, event: &RdpEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        let _ = channel.send(InvokeResponseBody::Json(json));
    }
}

/// Split `DOMAIN\user` for RDP; `user@domain` stays as it is.
fn split_domain(username: &str) -> (Option<String>, String) {
    match username.split_once('\\') {
        Some((domain, user)) if !domain.is_empty() => (Some(domain.to_owned()), user.to_owned()),
        _ => (None, username.to_owned()),
    }
}

/// Clamp a requested desktop size to what RDP allows (even width, 200..=8192).
fn desktop_size(width: u32, height: u32) -> (u16, u16) {
    let w = width.clamp(200, 8192) & !1;
    let h = height.clamp(200, 8192);
    (w as u16, h as u16)
}

/// Remembered certificates of RDP hosts (trust on first use), stored per user.
struct KnownCertificates {
    path: PathBuf,
}

impl KnownCertificates {
    fn load(&self) -> HashMap<String, String> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Accept a certificate the system does not trust if it is the first one
    /// seen for this host or the same as last time.
    fn check(&self, endpoint: &str, certificate: &[u8]) -> bool {
        let fingerprint = hex(&Sha256::digest(certificate));
        let mut known = self.load();
        match known.get(endpoint) {
            Some(f) => *f == fingerprint,
            None => {
                known.insert(endpoint.to_owned(), fingerprint);
                if let Some(dir) = self.path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Ok(json) = serde_json::to_string_pretty(&known) {
                    let _ = std::fs::write(&self.path, json);
                }
                true
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn known_certificates_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("known_rdp_certificates.json"))
}

/// Open an RDP session for the connection in `file` and stream it to `on_event`.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn rdp_open(
    app: AppHandle,
    workspace_path: PathBuf,
    file: PathBuf,
    width: u32,
    height: u32,
    username: Option<String>,
    password: Option<String>,
    ignore_certificates: bool,
    on_event: Channel<InvokeResponseBody>,
    state: State<AppState>,
) -> Result<u32, String> {
    let (connection, credential) = load(&workspace_path, &file)?;
    let Endpoint::Rdp(rdp) = &connection.endpoint else {
        return Err("not an RDP connection".into());
    };
    let r = resolve(&state, &workspace_path, &credential, username, password)?;
    let (domain, user) = split_domain(r.username.as_deref().unwrap_or_default());
    let (w, h) = desktop_size(width, height);

    let mut builder = ConfigBuilder::new()
        .with_destination(Destination::from_parts(
            rdp.host.clone(),
            rdp.effective_port(),
        ))
        .with_username(user)
        .with_password(
            r.password
                .as_deref()
                .map(String::as_str)
                .unwrap_or_default(),
        )
        .with_desktop_width(w)
        .with_desktop_height(h)
        // Log on with the given password instead of showing the server's
        // own logon screen (like mstsc does with saved credentials).
        .with_autologon(r.password.is_some())
        .with_client_name("FerryDeck")
        .with_client_build(0)
        .with_client_dir("C:\\Windows\\System32\\mstscax.dll")
        .with_platform(platform())
        .with_server_pointer(true)
        .with_pointer_software_rendering(false)
        .with_clipboard(ClipboardType::Enable);
    if let Some(d) = domain {
        builder = builder.with_domain(d);
    }
    builder = if ignore_certificates {
        builder
            .with_certificate_validation(CertificateValidation::DangerouslyAcceptInvalidCertificate)
    } else {
        let known = KnownCertificates {
            path: known_certificates_path(&app)?,
        };
        builder
            .with_certificate_validation(CertificateValidation::Strict)
            .with_certificate_validation_callback(Arc::new(
                move |cert: &[u8], endpoint: &str, _error: &str| known.check(endpoint, cert),
            ))
    };
    let config = builder.build().map_err(|e| format!("{e:#}"))?;

    let (output_sender, mut output) = output_channel(64);
    let client = RdpClient::new(config, output_sender)
        .with_desktop_updates()
        .with_auto_reconnect(3);
    let input = client.input_sender();

    let id = state.new_session_id();
    state.rdp.lock().expect("rdp sessions").insert(
        id,
        RdpSession {
            input,
            keys: Database::new(),
        },
    );

    // The session future is not `Send` (clipboard backends), so it gets its
    // own thread with a single-threaded runtime.
    std::thread::Builder::new()
        .name(format!("rdp-{id}"))
        .spawn(move || {
            match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt.block_on(client.run()),
                Err(e) => eprintln!("could not start RDP runtime: {e}"),
            }
        })
        .map_err(|e| e.to_string())?;
    let host = rdp.host.clone();
    tauri::async_runtime::spawn(async move {
        let mut reason = String::from("Session ended.");
        let mut certificate_changed = false;
        // The UI needs the framebuffer size before the first update.
        let mut size = (0u16, 0u16);
        let debug = std::env::var_os("FERRYDECK_RDP_DEBUG").is_some();
        while let Some(event) = output.recv().await {
            if debug {
                if let RdpOutputEvent::Image { buffer, .. } = &event {
                    let lit = buffer.iter().filter(|p| **p & 0x00ff_ffff != 0).count();
                    eprintln!("rdp image: {} pixels, {lit} not black", buffer.len());
                } else {
                    eprintln!(
                        "rdp event: {}",
                        format!("{event:?}").chars().take(160).collect::<String>()
                    );
                }
            }
            match event {
                RdpOutputEvent::Connected => send_json(&on_event, &RdpEvent::Connected),
                RdpOutputEvent::DesktopSize(s) => {
                    size = (s.width, s.height);
                    send_json(
                        &on_event,
                        &RdpEvent::Size {
                            width: s.width,
                            height: s.height,
                        },
                    );
                }
                RdpOutputEvent::DesktopUpdate(update) => {
                    let full = (update.width().get(), update.height().get());
                    if full != size {
                        size = full;
                        send_json(
                            &on_event,
                            &RdpEvent::Size {
                                width: full.0,
                                height: full.1,
                            },
                        );
                    }
                    let region = update.region();
                    let (buffer, ..) = update.into_parts();
                    let w = region.right - region.left + 1;
                    let h = region.bottom - region.top + 1;
                    let mut bytes = Vec::with_capacity(9 + buffer.len() * 4);
                    bytes.push(b'F');
                    for v in [region.left, region.top, w, h] {
                        bytes.extend_from_slice(&v.to_le_bytes());
                    }
                    for px in buffer {
                        let [_, r, g, b] = px.to_be_bytes();
                        bytes.extend_from_slice(&[r, g, b, 255]);
                    }
                    let _ = on_event.send(InvokeResponseBody::Raw(bytes));
                }
                RdpOutputEvent::Image {
                    buffer,
                    width,
                    height,
                } => {
                    // Full frame (sent when desktop updates are not used).
                    let (w, h) = (width.get(), height.get());
                    if (w, h) != size {
                        size = (w, h);
                        send_json(
                            &on_event,
                            &RdpEvent::Size {
                                width: w,
                                height: h,
                            },
                        );
                    }
                    let mut bytes = Vec::with_capacity(9 + buffer.len() * 4);
                    bytes.push(b'F');
                    for v in [0, 0, w, h] {
                        bytes.extend_from_slice(&v.to_le_bytes());
                    }
                    for px in buffer {
                        let [_, r, g, b] = px.to_be_bytes();
                        bytes.extend_from_slice(&[r, g, b, 255]);
                    }
                    let _ = on_event.send(InvokeResponseBody::Raw(bytes));
                }
                RdpOutputEvent::PointerBitmap(p) => {
                    use base64::Engine as _;
                    send_json(
                        &on_event,
                        &RdpEvent::Pointer {
                            width: p.width,
                            height: p.height,
                            hotspot_x: p.hotspot_x,
                            hotspot_y: p.hotspot_y,
                            data: base64::engine::general_purpose::STANDARD.encode(&p.bitmap_data),
                        },
                    );
                }
                RdpOutputEvent::PointerDefault => send_json(&on_event, &RdpEvent::PointerDefault),
                RdpOutputEvent::PointerHidden => send_json(&on_event, &RdpEvent::PointerHidden),
                RdpOutputEvent::AutoReconnecting { response, .. } => {
                    let _ = response.send(AutoReconnectDecision::Continue);
                    send_json(&on_event, &RdpEvent::Reconnecting);
                }
                RdpOutputEvent::AutoReconnected => send_json(&on_event, &RdpEvent::Connected),
                RdpOutputEvent::ConnectionFailure(e) => {
                    let detail = format!("{e:#}");
                    certificate_changed |= is_certificate_error(&detail);
                    reason = connection_error(&host, &detail);
                }
                RdpOutputEvent::LogonError(e) => {
                    send_json(
                        &on_event,
                        &RdpEvent::Error {
                            message: format!(
                                "The server reported a logon error: {:?}",
                                e.error_data
                            ),
                        },
                    );
                }
                RdpOutputEvent::Terminated(result) => {
                    reason = match result {
                        Ok(r) => format!("Session ended: {r}."),
                        Err(e) => {
                            let detail = format!("{e:#}");
                            certificate_changed |= is_certificate_error(&detail);
                            connection_error(&host, &detail)
                        }
                    };
                    break;
                }
                _ => {}
            }
        }
        send_json(
            &on_event,
            &RdpEvent::Closed {
                reason,
                certificate_changed,
            },
        );
    });

    Ok(id)
}

fn platform() -> MajorPlatformType {
    if cfg!(windows) {
        MajorPlatformType::WINDOWS
    } else if cfg!(target_os = "macos") {
        MajorPlatformType::MACINTOSH
    } else {
        MajorPlatformType::UNIX
    }
}

fn is_certificate_error(detail: &str) -> bool {
    let lower = detail.to_lowercase();
    lower.contains("certificate") || lower.contains("tls upgrade")
}

/// Turn library errors into something an admin can act on. Library errors
/// carry source locations; only the message is kept.
fn connection_error(host: &str, detail: &str) -> String {
    let lower = detail.to_lowercase();
    if is_certificate_error(detail) {
        format!(
            "The certificate of {host} is different from the one FerryDeck saw last time. \
             If the server was reinstalled or got a new certificate, trust the new one."
        )
    } else if lower.contains("logon")
        || lower.contains("credssp")
        || lower.contains("credential")
        || lower.contains("auth")
    {
        format!("Logon to {host} failed. Check username and password.")
    } else if lower.contains("refused")
        || lower.contains("timed out")
        || lower.contains("lookup")
        || lower.contains("resolve")
    {
        format!("{host} cannot be reached ({}).", short(detail))
    } else {
        format!("Connection to {host} failed: {}", short(detail))
    }
}

/// Drop `[context @ path/to/file.rs:123]` prefixes from library errors.
fn short(detail: &str) -> String {
    let mut out = String::new();
    let mut rest = detail;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        match rest[start..].find(']') {
            Some(end) => {
                let inner = &rest[start + 1..start + end];
                out.push_str(inner.split(" @ ").next().unwrap_or(inner));
                rest = &rest[start + end + 1..];
            }
            None => {
                rest = &rest[start..];
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

/// Forget the remembered certificate of the server in `file`, so the next
/// connection accepts the one it has now.
#[tauri::command]
pub fn rdp_forget_certificate(
    app: AppHandle,
    workspace_path: PathBuf,
    file: PathBuf,
) -> Result<(), String> {
    let (connection, _) = load(&workspace_path, &file)?;
    let Endpoint::Rdp(rdp) = &connection.endpoint else {
        return Err("not an RDP connection".into());
    };
    forget_certificate(
        &known_certificates_path(&app)?,
        &format!("{}:{}", rdp.host, rdp.effective_port()),
    );
    Ok(())
}

/// Send mouse and keyboard input to a session.
#[tauri::command]
pub fn rdp_input(id: u32, events: Vec<InputEvent>, state: State<AppState>) -> Result<(), String> {
    let mut sessions = state.rdp.lock().expect("rdp sessions");
    let session = sessions.get_mut(&id).ok_or("session not found")?;
    for event in events {
        let fast_path = match event {
            InputEvent::Move { x, y } => session
                .keys
                .apply([Operation::MouseMove(MousePosition { x, y })]),
            InputEvent::Button { button, down } => {
                let Some(b) = MouseButton::from_web_button(button) else {
                    continue;
                };
                session.keys.apply([if down {
                    Operation::MouseButtonPressed(b)
                } else {
                    Operation::MouseButtonReleased(b)
                }])
            }
            InputEvent::Wheel { vertical, delta } => {
                session
                    .keys
                    .apply([Operation::WheelRotations(WheelRotations {
                        is_vertical: vertical,
                        rotation_units: delta,
                    })])
            }
            InputEvent::Key { code, down } => {
                let Some(sc) = scancode(&code) else {
                    continue;
                };
                session.keys.apply([if down {
                    Operation::KeyPressed(sc)
                } else {
                    Operation::KeyReleased(sc)
                }])
            }
            InputEvent::ReleaseAll => session.keys.release_all(),
            InputEvent::CtrlAltDel => {
                let keys = [
                    Scancode::from_u8(false, 0x1D),
                    Scancode::from_u8(false, 0x38),
                    Scancode::from_u8(true, 0x53),
                ];
                let mut events = session.keys.apply(keys.map(Operation::KeyPressed));
                events.extend(session.keys.apply(keys.map(Operation::KeyReleased)));
                events
            }
        };
        if !fast_path.is_empty() {
            session
                .input
                .try_send(RdpInputEvent::FastPath(fast_path))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Ask the server to change the desktop size (e.g. when the tab was resized).
#[tauri::command]
pub fn rdp_resize(id: u32, width: u32, height: u32, state: State<AppState>) -> Result<(), String> {
    let sessions = state.rdp.lock().expect("rdp sessions");
    let session = sessions.get(&id).ok_or("session not found")?;
    let (width, height) = desktop_size(width, height);
    session
        .input
        .try_send(RdpInputEvent::Resize {
            width,
            height,
            scale_factor: 100,
            physical_size: None,
        })
        .map_err(|e| e.to_string())
}

/// Disconnect a session.
#[tauri::command]
pub fn rdp_close(id: u32, state: State<AppState>) {
    if let Some(session) = state.rdp.lock().expect("rdp sessions").remove(&id) {
        session.input.request_graceful_close();
    }
}

/// Forget the remembered certificate of an endpoint (`host:port`).
pub fn forget_certificate(path: &Path, endpoint: &str) {
    let store = KnownCertificates {
        path: path.to_path_buf(),
    };
    let mut known = store.load();
    if known.remove(endpoint).is_some()
        && let Ok(json) = serde_json::to_string_pretty(&known)
    {
        let _ = std::fs::write(path, json);
    }
}

/// Map a DOM `KeyboardEvent.code` to a PC/AT set 1 scancode.
pub fn scancode(code: &str) -> Option<Scancode> {
    let (ext, sc): (bool, u8) = match code {
        "Escape" => (false, 0x01),
        "Digit1" => (false, 0x02),
        "Digit2" => (false, 0x03),
        "Digit3" => (false, 0x04),
        "Digit4" => (false, 0x05),
        "Digit5" => (false, 0x06),
        "Digit6" => (false, 0x07),
        "Digit7" => (false, 0x08),
        "Digit8" => (false, 0x09),
        "Digit9" => (false, 0x0A),
        "Digit0" => (false, 0x0B),
        "Minus" => (false, 0x0C),
        "Equal" => (false, 0x0D),
        "Backspace" => (false, 0x0E),
        "Tab" => (false, 0x0F),
        "KeyQ" => (false, 0x10),
        "KeyW" => (false, 0x11),
        "KeyE" => (false, 0x12),
        "KeyR" => (false, 0x13),
        "KeyT" => (false, 0x14),
        "KeyY" => (false, 0x15),
        "KeyU" => (false, 0x16),
        "KeyI" => (false, 0x17),
        "KeyO" => (false, 0x18),
        "KeyP" => (false, 0x19),
        "BracketLeft" => (false, 0x1A),
        "BracketRight" => (false, 0x1B),
        "Enter" => (false, 0x1C),
        "ControlLeft" => (false, 0x1D),
        "KeyA" => (false, 0x1E),
        "KeyS" => (false, 0x1F),
        "KeyD" => (false, 0x20),
        "KeyF" => (false, 0x21),
        "KeyG" => (false, 0x22),
        "KeyH" => (false, 0x23),
        "KeyJ" => (false, 0x24),
        "KeyK" => (false, 0x25),
        "KeyL" => (false, 0x26),
        "Semicolon" => (false, 0x27),
        "Quote" => (false, 0x28),
        "Backquote" => (false, 0x29),
        "ShiftLeft" => (false, 0x2A),
        "Backslash" => (false, 0x2B),
        "KeyZ" => (false, 0x2C),
        "KeyX" => (false, 0x2D),
        "KeyC" => (false, 0x2E),
        "KeyV" => (false, 0x2F),
        "KeyB" => (false, 0x30),
        "KeyN" => (false, 0x31),
        "KeyM" => (false, 0x32),
        "Comma" => (false, 0x33),
        "Period" => (false, 0x34),
        "Slash" => (false, 0x35),
        "ShiftRight" => (false, 0x36),
        "NumpadMultiply" => (false, 0x37),
        "AltLeft" => (false, 0x38),
        "Space" => (false, 0x39),
        "CapsLock" => (false, 0x3A),
        "F1" => (false, 0x3B),
        "F2" => (false, 0x3C),
        "F3" => (false, 0x3D),
        "F4" => (false, 0x3E),
        "F5" => (false, 0x3F),
        "F6" => (false, 0x40),
        "F7" => (false, 0x41),
        "F8" => (false, 0x42),
        "F9" => (false, 0x43),
        "F10" => (false, 0x44),
        "NumLock" => (false, 0x45),
        "ScrollLock" => (false, 0x46),
        "Numpad7" => (false, 0x47),
        "Numpad8" => (false, 0x48),
        "Numpad9" => (false, 0x49),
        "NumpadSubtract" => (false, 0x4A),
        "Numpad4" => (false, 0x4B),
        "Numpad5" => (false, 0x4C),
        "Numpad6" => (false, 0x4D),
        "NumpadAdd" => (false, 0x4E),
        "Numpad1" => (false, 0x4F),
        "Numpad2" => (false, 0x50),
        "Numpad3" => (false, 0x51),
        "Numpad0" => (false, 0x52),
        "NumpadDecimal" => (false, 0x53),
        "IntlBackslash" => (false, 0x56),
        "F11" => (false, 0x57),
        "F12" => (false, 0x58),
        "IntlRo" => (false, 0x73),
        "IntlYen" => (false, 0x7D),
        "NumpadEnter" => (true, 0x1C),
        "ControlRight" => (true, 0x1D),
        "NumpadDivide" => (true, 0x35),
        "PrintScreen" => (true, 0x37),
        "AltRight" => (true, 0x38),
        "Home" => (true, 0x47),
        "ArrowUp" => (true, 0x48),
        "PageUp" => (true, 0x49),
        "ArrowLeft" => (true, 0x4B),
        "ArrowRight" => (true, 0x4D),
        "End" => (true, 0x4F),
        "ArrowDown" => (true, 0x50),
        "PageDown" => (true, 0x51),
        "Insert" => (true, 0x52),
        "Delete" => (true, 0x53),
        "MetaLeft" => (true, 0x5B),
        "MetaRight" => (true, 0x5C),
        "ContextMenu" => (true, 0x5D),
        _ => return None,
    };
    Some(Scancode::from_u8(ext, sc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_domain_from_username() {
        assert_eq!(
            split_domain("EXAMPLE\\admin"),
            (Some("EXAMPLE".into()), "admin".into())
        );
        assert_eq!(
            split_domain("admin@example.com"),
            (None, "admin@example.com".into())
        );
        assert_eq!(split_domain("admin"), (None, "admin".into()));
    }

    #[test]
    fn desktop_size_is_valid_for_rdp() {
        assert_eq!(desktop_size(1001, 50), (1000, 200));
        assert_eq!(desktop_size(10_000, 10_000), (8192, 8192));
    }

    #[test]
    fn library_errors_are_shortened() {
        assert_eq!(
            short("[TLS upgrade @ /src/rdp.rs:4056] custom error"),
            "TLS upgrade custom error"
        );
        assert!(
            connection_error("dc01.example.com", "[TLS upgrade @ x.rs:1] custom error")
                .contains("certificate")
        );
    }

    #[test]
    fn maps_common_keys() {
        assert_eq!(scancode("KeyA").map(Scancode::as_u16), Some(0x1E));
        assert_eq!(scancode("Delete").map(Scancode::as_u16), Some(0xE053));
        assert!(scancode("Fn").is_none());
    }

    #[test]
    fn trusts_first_certificate_and_rejects_a_changed_one() {
        let dir = tempfile_dir();
        let store = KnownCertificates {
            path: dir.join("known.json"),
        };
        assert!(store.check("dc01.example.com", b"cert-a"));
        assert!(store.check("dc01.example.com", b"cert-a"));
        assert!(!store.check("dc01.example.com", b"cert-b"));
        assert!(store.check("dc02.example.com", b"cert-b"));
        forget_certificate(&store.path, "dc01.example.com");
        assert!(store.check("dc01.example.com", b"cert-b"));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ferrydeck-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
