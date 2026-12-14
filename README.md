# FerryDeck

**An open-source connection manager for RDP, SSH and web consoles, built to be shared with your team.**

FerryDeck keeps all the machines and admin pages you work with in one tree: Windows servers over RDP, Linux boxes over SSH, and web consoles such as firewalls, hypervisors or monitoring. The connection list is a plain folder of small text files, so a team can share it through Git, a network drive or any file sync. Passwords can be stored in the workspace itself, encrypted with a master password, or come from a password manager.

FerryDeck is part of the **ferrytools** family.

> **Status: early development (pre-0.1).** The workspace format, the RDCMan importer and the desktop shell work today. Embedded RDP and SSH sessions are the next milestone. See the [roadmap](#roadmap).

## Why another connection manager?

| | Cross-platform | RDP + SSH + Web | Team sharing with roles | Encrypted passwords in shared files | Open source |
| --- | --- | --- | --- | --- | --- |
| Microsoft RDCMan | Windows only | RDP only | File on a share | No | No |
| Devolutions RDM | Yes | Yes | Paid tiers | Yes | No |
| mRemoteNG | Windows only | Yes | File on a share, one master password | Partly | Yes |
| Apache Guacamole | Browser, needs a server | No web consoles | Yes | Server-side | Yes |
| **FerryDeck** | **Windows, macOS, Linux** | **Yes** | **Folder via Git or share; optional server later** | **Yes, by design** | **Yes** |

## Features

Available now:

- Workspaces as plain folders: one TOML file per connection, subfolders as groups.
- Passwords stored in the workspace, encrypted with a workspace key that is unlocked by a master password (Argon2id + XChaCha20-Poly1305).
- Alternatively credential references: ask on connect, current OS login, SSH agent, OS keychain, Bitwarden/Vaultwarden, KeePassXC.
- Folder-level settings that are inherited by everything below (like RDCMan groups).
- Import from Microsoft RDCMan (`.rdg`), including saved passwords: on Windows they are decrypted and re-encrypted into the workspace vault.
- Desktop shell with tree, search and connection details.

Planned for 0.1 and later: see [roadmap](#roadmap).

## How sharing works

```text
team-workspace/            <- a Git repo, network share or synced folder
  _folder.toml             <- defaults for everything below, e.g. which vault item to use
  Datacenter/
    dc01.toml
    hypervisor-web.toml
  Branch Office/
    fileserver.toml
```

A connection file looks like this:

```toml
id = "6f1c1f3e-2b7a-4d0e-9a51-0c4b5f0e9b11"
name = "DC 01"
protocol = "rdp"
host = "dc01.example.com"

[credential]
source = "bitwarden"
item = "Domain admin"
```

Everyone on the team sees the same tree. Passwords can be shared in two ways:

- **In the workspace** (`source = "stored"`): the password is encrypted with the workspace key and stored in the connection file. Everyone who knows the workspace's master password can use it.
- **From a password manager** (`bitwarden`, `keepassxc`, `keychain`): each person resolves the reference in their own vault, so access stays controlled there.

Details: [docs/workspace-format.md](docs/workspace-format.md). An example workspace lives in [examples/workspace](examples/workspace).

## Download

Installers for Windows (`.msi`, `-setup.exe`), macOS (`.dmg`, universal) and Linux (`.deb`, `.rpm`, `.AppImage`) are attached to each [release](https://github.com/ferrytools/ferrydeck/releases). Preview builds are not code-signed yet, so Windows SmartScreen and macOS Gatekeeper warn on first start.

## Getting started (development)

Prerequisites:

- [Rust](https://rustup.rs/) (stable, edition 2024)
- [Node.js](https://nodejs.org/) 20 or newer
- The [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS (on Linux: WebKitGTK 4.1 and friends)

```sh
npm install
npm run tauri dev       # start the desktop app with hot reload
cargo test --workspace  # run the Rust tests
```

Then click **Open workspace** and pick `examples/workspace`, or any empty folder.

## Project layout

| Path | What it is |
| --- | --- |
| `crates/ferrydeck-core` | Connection model, workspace storage, importers. No UI, fully unit-tested. |
| `src-tauri` | Desktop app (Tauri 2). Thin layer that exposes the core to the UI. |
| `src` | User interface (React + TypeScript). |
| `docs` | Architecture and file-format documentation. |
| `examples/workspace` | Example workspace with placeholder hosts. |

More in [docs/architecture.md](docs/architecture.md).

## Roadmap

1. **0.1, first usable release:** embedded RDP (via [IronRDP](https://github.com/Devolutions/IronRDP)) and SSH (via [russh](https://github.com/Eugeny/russh) + xterm.js) in tabs, web consoles in tabs, create and edit connections in the UI, OS keychain support.
2. **0.2, teams:** per-colleague keys for the workspace vault ([age](https://age-encryption.org/)), Bitwarden/Vaultwarden and KeePassXC integration, mRemoteNG import.
3. **0.3, more protocols:** VNC, SFTP, Telnet and serial, jump hosts.
4. **1.0, optional sync server:** self-hosted, end-to-end encrypted, users, groups and folder permissions, OIDC sign-in, audit log.

## Releasing

1. Set the new version in `src-tauri/tauri.conf.json`, `package.json` and the workspace `Cargo.toml`, merge to `main`.
2. Tag and push: `git tag v0.1.0 && git push origin v0.1.0`.
3. The [Release workflow](.github/workflows/release.yml) builds all installers and creates a **draft** release. Check it and publish.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first. Security issues: see [SECURITY.md](SECURITY.md).

## License

[Apache License 2.0](LICENSE).
