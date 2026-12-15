# Workspace format

A workspace is a directory. FerryDeck reads it recursively:

- Every subdirectory is a **folder** in the tree. Its name is the directory name.
- Every `*.toml` file except `_folder.toml` is a **connection**.
- `_folder.toml` holds **folder settings** that are inherited by everything below.
- Entries starting with `.` (for example `.git`) are ignored. Files starting with `_` are reserved for FerryDeck.
- `_vault.toml` at the root holds the encrypted workspace key (see [Stored passwords](#stored-passwords)).

See [examples/workspace](../examples/workspace) for a complete example.

## Connection files

Common fields:

| Field | Required | Description |
| --- | --- | --- |
| `id` | yes | UUID. Stays stable when the file is renamed or moved. |
| `name` | yes | Display name. |
| `protocol` | yes | `rdp`, `ssh` or `web`. |
| `tags` | no | List of strings, used by search. |
| `notes` | no | Free text. |
| `[credential]` | no | Where the secret comes from. Defaults to `inherit`. |

Protocol fields:

| Protocol | Fields |
| --- | --- |
| `rdp` | `host`, optional `port` (default 3389) |
| `ssh` | `host`, optional `port` (default 22) |
| `web` | `url` |

## Credentials

The `[credential]` table never contains a plaintext secret. It names a source:

| `source` | Extra fields | Meaning |
| --- | --- | --- |
| `inherit` | | Use the nearest parent folder's setting (default). |
| `none` | | No credentials. |
| `prompt` | `username` (optional) | Ask when connecting. |
| `stored` | `username` (optional), `password` (encrypted) | Password stored in the workspace, encrypted with the workspace key. |
| `current-user` | | Use the current OS login (Windows integrated auth, Kerberos). |
| `ssh-agent` | `username` (optional) | Use keys from the local SSH agent. |
| `keychain` | `entry` | Entry in the OS keychain of the person connecting. |
| `bitwarden` | `item` | Item in the person's Bitwarden or Vaultwarden vault. |
| `keepassxc` | `entry` | Entry in the person's KeePassXC database. |

If nothing up the folder chain defines a credential, FerryDeck asks on connect.

## Stored passwords

Passwords stored in a workspace are protected by an envelope scheme:

```text
master password --Argon2id (64 MiB, 3 passes, random salt)--> wrapping key
wrapping key    --XChaCha20-Poly1305--> workspace key (random, 256 bit)  -> _vault.toml
workspace key   --XChaCha20-Poly1305--> each password                    -> connection files
```

A stored credential looks like this:

```toml
[credential]
source = "stored"
username = "EXAMPLE\\admin"
password = "fd1:..."   # base64 of nonce + ciphertext
```

- Everyone with the workspace files **and** the master password can read the passwords. Share the master password through a secure channel, never in the same place as the workspace.
- Changing the master password only rewrites `_vault.toml`; connection files stay the same.
- Deleting `_vault.toml` or forgetting the master password makes all stored passwords unreadable. There is no recovery.
- Per-colleague keys (so access can be revoked for a single person) are planned and can be added next to the master password without changing connection files.

## Sharing safely

Because workspace files contain only host names and references, they can be committed to a Git repository. Keep in mind that host names, IP addresses and usernames can still be sensitive inside your organization: put real workspaces in a **private** repository or an internal share, not in a public one.

## Importing from RDCMan

`.rdg` groups become folders and servers become RDP connections. Display names, ports, comments, usernames and domains are kept. Smart groups are skipped with a warning.

Saved passwords are imported into the **workspace vault**, so the workspace must have a master password and be unlocked before importing:

1. RDCMan protects passwords with Windows DPAPI, bound to the Windows user who saved them. FerryDeck decrypts them on Windows as that same user.
2. Each password is re-encrypted with the workspace key and stored as `source = "stored"` together with the username.

If a password cannot be decrypted (not on Windows, another user's file, or RDCMan certificate encryption), the credential falls back to `prompt` with the username kept, and the import reports a warning.

Group logins are kept: a group's credentials go into its folder's `_folder.toml`, and servers set to *Inherit from parent* inherit them. Credential profiles defined in the `.rdg` file (*File* scope) are resolved for every server and group that uses them. Profiles stored only in RDCMan's local settings on one PC (*Local* scope) are not part of the file; those connections fall back to `prompt` with a warning.
