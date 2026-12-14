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
4. **Reuse proven components.** RDP via [IronRDP](https://github.com/Devolutions/IronRDP) (MIT/Apache-2.0), SSH via [russh](https://github.com/Eugeny/russh), terminal via [xterm.js](https://xtermjs.org/), secrets via existing password managers rather than a home-grown vault.

## Planned components

| Component | Purpose | Milestone |
| --- | --- | --- |
| RDP session | IronRDP client rendering into a canvas in a tab; external `mstsc`/FreeRDP as fallback | 0.1 |
| SSH session | russh connection, xterm.js terminal in a tab | 0.1 |
| Web tab | Embedded webview for admin consoles | 0.1 |
| Secret providers | OS keychain (0.1), Bitwarden/Vaultwarden CLI and KeePassXC (0.2) | 0.1 / 0.2 |
| Workspace vault | Passwords encrypted in the workspace, unlocked by a master password | done |
| Per-colleague keys | Additional unlock of the workspace key with colleagues' public keys ([age](https://age-encryption.org/)), revocable per person | 0.2 |
| Sync server | Optional, self-hosted, end-to-end encrypted; users, groups, folder permissions, OIDC, audit log | 1.0 |

## Why not a web app?

A browser-based gateway (like Apache Guacamole) always needs a server, even for a single user, and every session is proxied through it. FerryDeck starts as a local app that works for one person with zero infrastructure and grows into team use through shared folders, with a server as an optional later step.
