# Workspace format

A workspace is a directory. FerryDeck reads it recursively:

- Every subdirectory is a **folder** in the tree. Its name is the directory name.
- Every `*.toml` file except `_folder.toml` is a **connection**.
- `_folder.toml` holds **folder settings** that are inherited by everything below.
- Entries starting with `.` (for example `.git`) are ignored.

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

The `[credential]` table never contains a secret. It names a source:

| `source` | Extra fields | Meaning |
| --- | --- | --- |
| `inherit` | | Use the nearest parent folder's setting (default). |
| `none` | | No credentials. |
| `prompt` | `username` (optional) | Ask when connecting. |
| `current-user` | | Use the current OS login (Windows integrated auth, Kerberos). |
| `ssh-agent` | `username` (optional) | Use keys from the local SSH agent. |
| `keychain` | `entry` | Entry in the OS keychain of the person connecting. |
| `bitwarden` | `item` | Item in the person's Bitwarden or Vaultwarden vault. |
| `keepassxc` | `entry` | Entry in the person's KeePassXC database. |

If nothing up the folder chain defines a credential, FerryDeck asks on connect.

## Sharing safely

Because workspace files contain only host names and references, they can be committed to a Git repository. Keep in mind that host names, IP addresses and usernames can still be sensitive inside your organization: put real workspaces in a **private** repository or an internal share, not in a public one.

## Importing from RDCMan

`.rdg` groups become folders and servers become RDP connections. Display names, ports, comments, usernames and domains are kept. Smart groups are skipped with a warning.

Stored passwords are imported into the **OS keychain of the person running the import**, never into the workspace files:

1. RDCMan protects passwords with Windows DPAPI, bound to the Windows user who saved them. FerryDeck decrypts them on Windows as that same user.
2. Each password is stored in the Windows Credential Manager under the service `FerryDeck`, with an entry name such as `rdcman-<uuid>`.
3. The connection or folder gets `[credential] source = "keychain"` with that entry name and the username.

If a password cannot be decrypted (not on Windows, another user's file, or RDCMan certificate encryption), the credential falls back to `prompt` with the username kept, and the import reports a warning.

Colleagues who open a shared workspace do not get these passwords: the keychain is personal. They are asked on connect, or the team switches the folder to a shared source such as Bitwarden.
