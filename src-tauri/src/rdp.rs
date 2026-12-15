//! Launching RDP sessions with the platform's native client.
//!
//! - **Windows:** `mstsc.exe`. Username and password are handed over through a
//!   temporary entry in the Windows Credential Manager (`TERMSRV/<host>`),
//!   which is removed again 30 seconds later.
//! - **macOS:** a temporary `.rdp` file is opened with Microsoft's "Windows App"
//!   (or "Microsoft Remote Desktop"). Those cannot take a password from
//!   outside, so the password is put on the clipboard for 30 seconds.
//! - **Linux:** FreeRDP (`xfreerdp3`, `xfreerdp` or `sdl-freerdp3`). The
//!   password is passed on stdin (`/args-from:stdin`), never on the command line.
//!
//! Embedding RDP into a FerryDeck tab (IronRDP) is planned; see the roadmap.

use std::path::PathBuf;

use ferrydeck_core::model::RdpSettings;
use tauri::{AppHandle, Manager};

use crate::connect::Resolved;

pub fn launch(
    app: &AppHandle,
    name: &str,
    rdp: &RdpSettings,
    r: &Resolved,
    ignore_certificates: bool,
) -> Result<String, String> {
    platform::launch(app, name, rdp, r, ignore_certificates)
}

/// Contents of a `.rdp` file. Never contains a password.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn rdp_file(rdp: &RdpSettings, username: Option<&str>, ignore_certificates: bool) -> String {
    // authentication level 0: connect without warning if the server cannot
    // be authenticated; 2: warn (the client's default).
    let mut s = format!(
        "full address:s:{}:{}\r\nscreen mode id:i:1\r\ndynamic resolution:i:1\r\nauthentication level:i:{}\r\n",
        rdp.host,
        rdp.effective_port(),
        if ignore_certificates { 0 } else { 2 }
    );
    if let Some(u) = username {
        s.push_str(&format!("username:s:{u}\r\n"));
    }
    s
}

/// Write a temporary `.rdp` file into the app's cache directory.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn write_rdp_file(app: &AppHandle, name: &str, content: &str) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("rdp");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.rdp", ferrydeck_core::workspace::slug(name)));
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(windows)]
mod platform {
    use std::process::Command;
    use std::thread;
    use std::time::Duration;

    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_SESSION, CRED_TYPE_DOMAIN_PASSWORD, CREDENTIALW, CredDeleteW, CredWriteW,
    };

    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn cred_write(target: &str, user: &str, password: &str) -> Result<(), String> {
        let mut target_w = wide(target);
        let mut user_w = wide(user);
        let blob: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
        // SAFETY: all-zero is a valid CREDENTIALW; the pointers below stay
        // alive until CredWriteW returns.
        let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
        cred.Type = CRED_TYPE_DOMAIN_PASSWORD;
        cred.TargetName = target_w.as_mut_ptr();
        cred.UserName = user_w.as_mut_ptr();
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = blob.as_ptr() as *mut u8;
        cred.Persist = CRED_PERSIST_SESSION;
        let ok = unsafe { CredWriteW(&cred, 0) };
        let mut blob = blob;
        zeroize::Zeroize::zeroize(&mut blob);
        if ok == 0 {
            Err("could not hand the password to the Windows Credential Manager".into())
        } else {
            Ok(())
        }
    }

    fn cred_delete(target: &str) {
        let target_w = wide(target);
        unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_DOMAIN_PASSWORD, 0) };
    }

    pub fn launch(
        app: &AppHandle,
        name: &str,
        rdp: &RdpSettings,
        r: &Resolved,
        ignore_certificates: bool,
    ) -> Result<String, String> {
        let target = format!("TERMSRV/{}", rdp.host);
        let handed_over = match (&r.username, &r.password) {
            (Some(u), Some(p)) => {
                cred_write(&target, u, p)?;
                true
            }
            _ => false,
        };
        let path = write_rdp_file(
            app,
            name,
            &rdp_file(rdp, r.username.as_deref(), ignore_certificates),
        )?;
        Command::new("mstsc.exe")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("could not start mstsc.exe: {e}"))?;
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(30));
            if handed_over {
                cred_delete(&target);
            }
            let _ = std::fs::remove_file(path);
        });
        Ok("Remote Desktop started.".into())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use tauri_plugin_opener::OpenerExt;

    use super::*;

    pub fn launch(
        app: &AppHandle,
        name: &str,
        rdp: &RdpSettings,
        r: &Resolved,
        ignore_certificates: bool,
    ) -> Result<String, String> {
        let path = write_rdp_file(
            app,
            name,
            &rdp_file(rdp, r.username.as_deref(), ignore_certificates),
        )?;
        app.opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|e| {
                format!(
                    "could not open the .rdp file. Is Microsoft's \"Windows App\" installed? ({e})"
                )
            })?;
        match &r.password {
            Some(p) => {
                crate::connect::copy_secret_temporarily(app, p)?;
                Ok(
                    "Opened in Windows App. The password is on the clipboard for 30 seconds."
                        .into(),
                )
            }
            None => Ok("Opened in Windows App.".into()),
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use zeroize::Zeroizing;

    use super::*;

    const CLIENTS: [&str; 3] = ["xfreerdp3", "sdl-freerdp3", "xfreerdp"];

    fn find_client() -> Option<&'static str> {
        let path = std::env::var_os("PATH")?;
        CLIENTS
            .into_iter()
            .find(|c| std::env::split_paths(&path).any(|d| d.join(c).is_file()))
    }

    pub fn launch(
        _app: &AppHandle,
        name: &str,
        rdp: &RdpSettings,
        r: &Resolved,
        ignore_certificates: bool,
    ) -> Result<String, String> {
        let client = find_client().ok_or(
            "FreeRDP is not installed. Install the package \"freerdp3-x11\" or \"freerdp2-x11\".",
        )?;
        // FreeRDP 3 reads its whole command line from stdin with
        // `/args-from:stdin`, so the password never shows up in the process
        // list. FreeRDP 2 only has `/from-stdin`, which prompts for the
        // missing domain and password in that order.
        let legacy = client == "xfreerdp";
        let title: String = name.chars().filter(|c| !c.is_control()).collect();
        let mut args = vec![
            format!("/v:{}:{}", rdp.host, rdp.effective_port()),
            format!("/title:{title}"),
            "/dynamic-resolution".to_string(),
            match (legacy, ignore_certificates) {
                (true, true) => "/cert-ignore",
                (true, false) => "/cert-tofu",
                (false, true) => "/cert:ignore",
                (false, false) => "/cert:tofu",
            }
            .to_string(),
        ];
        if let Some(u) = &r.username {
            args.push(format!("/u:{u}"));
        }
        if let Some(p) = &r.password
            && p.contains(['\n', '\r'])
        {
            return Err("The password contains a line break, which FreeRDP cannot accept.".into());
        }
        let mut stdin_text = Zeroizing::new(String::new());
        let mut cmd = Command::new(client);
        if legacy {
            cmd.args(&args);
            if let Some(p) = &r.password {
                cmd.arg("/from-stdin");
                let has_domain = r.username.as_deref().is_some_and(|u| u.contains('\\'));
                if !has_domain {
                    stdin_text.push('\n');
                }
                stdin_text.push_str(p);
                stdin_text.push('\n');
            }
        } else {
            cmd.arg("/args-from:stdin");
            for a in &args {
                stdin_text.push_str(a);
                stdin_text.push('\n');
            }
            if let Some(p) = &r.password {
                stdin_text.push_str("/p:");
                stdin_text.push_str(p);
                stdin_text.push('\n');
            }
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start {client}: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(stdin_text.as_bytes());
        }
        // Reap the process when it ends so it does not linger as a zombie.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(format!("Started {client}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rdp_file_has_no_password() {
        let f = rdp_file(
            &RdpSettings {
                host: "dc01.example.com".into(),
                port: None,
            },
            Some("EXAMPLE\\admin"),
            true,
        );
        assert!(f.contains("full address:s:dc01.example.com:3389"));
        assert!(f.contains("username:s:EXAMPLE\\admin"));
        assert!(!f.to_lowercase().contains("password"));
        assert!(f.contains("authentication level:i:0"));
    }
}
