# Architecture

FerryDeck is a desktop application built with [Tauri 2](https://tauri.app/): a Rust backend and a web-technology UI rendered by the operating system's own webview. This keeps the app small and lets protocol code (RDP, SSH) run natively in Rust.

```text
┌──────────────────────────────────────────────┐
│ UI (React + TypeScript, src/)                │
│  tree, search, tabs, connection editor       │
└──────────────────┬───────────────────────────┘
                   │ Tauri commands (JSON)
┌──────────────────▼───────────────────────────┐
│ Desktop shell (src-tauri/)                   │
│  thin: maps commands to core functions       │
└──────────────────┬───────────────────────────┘
                   │ Rust API
┌──────────────────▼───────────────────────────┐
│ ferrydeck-core (crates/ferrydeck-core/)      │
│  model · workspace storage · vault · import  │
└──────────────────────────────────────────────┘
```

## Principles

1. **No plaintext secrets in shared data.** The model has no field that can hold a plaintext password or private key. A password is either encrypted with the workspace key (`vault` module) or referenced from an external source. This is enforced by the types, not by convention.
2. **Plain files first.** A workspace is a folder of TOML files, one per connection. It works with Git, network shares and file sync without any server. Small files mean small diffs and few merge conflicts.
3. **Thin UI layer.** Logic lives in `ferrydeck-core` so it can be tested without a GUI and reused by a future CLI or sync server.
4. **Reuse proven components.** RDP through the platform's own client, SSH through the system's OpenSSH, terminal via [xterm.js](https://xtermjs.org/), well-reviewed crypto crates (RustCrypto) instead of home-grown primitives.
5. **Passwords stay in Rust.** The UI never receives a stored password. The backend decrypts it right before it is handed to the RDP client, typed into the SSH session or put on the clipboard, and wipes it from memory afterwards (`zeroize`).

## Sessions

| Protocol | How it runs | How the password gets there |
| --- | --- | --- |
| SSH | System `ssh` in a pseudo-terminal (`portable-pty`), streamed to an xterm.js tab over a Tauri channel. `StrictHostKeyChecking=accept-new`; the host is passed after `--` so it cannot inject options. | Typed in when OpenSSH shows its password prompt. Keys and the SSH agent work unchanged. |
| RDP in a tab (default) | [IronRDP](https://github.com/Devolutions/IronRDP) client in Rust on its own thread; frames go to a `<canvas>` over a Tauri channel, input comes back as fast-path events. TLS server certificates are pinned on first use (SHA-256 in `known_rdp_certificates.json` in the app data folder) unless *Ignore RDP certificate warnings* is on. | Kept in Rust and passed to the RDP connector (CredSSP/NLA); the UI only sees what the user typed into a prompt. |
| RDP, Windows | `mstsc` with a temporary `.rdp` file | A `TERMSRV/<host>` entry in Windows Credential Manager, removed again after 30 seconds |
| RDP, macOS | `.rdp` file opened with Microsoft *Windows App* | Clipboard, cleared after 30 seconds (Windows App has no other way to receive it) |
| RDP, Linux | FreeRDP 3 (`xfreerdp3`/`sdl-freerdp3`), FreeRDP 2 as fallback | Whole command line on stdin (`/args-from:stdin`), so it never appears in the process list |
| Web | A separate FerryDeck window (system webview) or the default browser; only `http(s)` URLs | Copy buttons for username and password |

### Decision: embedded RDP by default, native clients as fallback

RDP opens in a FerryDeck tab via IronRDP, so all sessions live in one window like in RDCMan. Native clients still support things the embedded client does not yet (Kerberos and smart cards, multi-monitor, RD Gateway, audio, drive redirection), so every RDP tab and the details pane offer *Open in RDP client*, and a setting makes the native client the default. Connections that use the current Windows login always use the native client.

### Decision: system OpenSSH instead of an embedded SSH library

Using the installed `ssh` gives users their existing `~/.ssh/config`, keys, agent, `known_hosts`, jump hosts and hardware keys for free. FerryDeck only adds the terminal tab and password auto-fill.

## Components

| Component | Purpose | Milestone |
| --- | --- | --- |
| RDP session | Embedded tab (IronRDP) and native client (`mstsc`, Windows App, FreeRDP) | done |
| SSH session | System OpenSSH in a PTY, xterm.js terminal in a tab | done |
| Web console | Separate FerryDeck window or default browser | done |
| Web tabs, RDP extras | Web consoles as tabs; multi-monitor, drives and audio for embedded RDP | 0.3 |
| Secret providers | OS keychain (done), Bitwarden/Vaultwarden CLI and KeePassXC (0.2) | done / 0.2 |
| Workspace vault | Passwords encrypted in the workspace, unlocked by a master password | done |
| Per-colleague keys | Additional unlock of the workspace key with colleagues' public keys ([age](https://age-encryption.org/)), revocable per person | 0.2 |
| Sync server | Optional, self-hosted, end-to-end encrypted; users, groups, folder permissions, OIDC, audit log | 1.0 |

## Why not a web app?

A browser-based gateway (like Apache Guacamole) always needs a server, even for a single user, and every session is proxied through it. FerryDeck starts as a local app that works for one person with zero infrastructure and grows into team use through shared folders, with a server as an optional later step.
