//! Import from Microsoft Remote Desktop Connection Manager (`.rdg` files).
//!
//! Groups become folders, servers become RDP connections. Usernames and
//! domains are kept. Stored passwords are returned separately in
//! [`ImportReport::secrets`] (still DPAPI-protected) and referenced from the
//! tree as OS keychain entries, so they never end up in shareable workspace
//! files.

use std::path::{Path, PathBuf};

use roxmltree::{Document, Node};

use uuid::Uuid;

use super::{ImportReport, ImportedSecret, Protection};
use crate::model::{Connection, Credential, Endpoint, FolderSettings, RdpSettings};
use crate::workspace::{Entry, Folder, slug};
use crate::{Error, Result};

/// Parse the contents of an `.rdg` file.
///
/// The top-level RDCMan "file" node becomes the returned folder, rooted at
/// `target` (a path relative to the workspace root).
pub fn import_str(xml: &str, target: &Path) -> Result<ImportReport> {
    let doc = Document::parse(xml).map_err(|e| Error::Import(format!("invalid XML: {e}")))?;
    let root = doc.root_element();
    if !root.has_tag_name("RDCMan") {
        return Err(Error::Import(
            "not an RDCMan file (missing <RDCMan>)".into(),
        ));
    }
    let file = child(root, "file")
        .ok_or_else(|| Error::Import("RDCMan file has no <file> element".into()))?;

    // Named credential profiles ("scope=File"), defined in <credentialsProfiles>
    // of the file or a group and referenced by name from <logonCredentials>.
    let profiles = doc
        .descendants()
        .filter(|n| n.has_tag_name("credentialsProfile"))
        .filter_map(|n| text_of(n, "profileName").map(|name| (name, n)))
        .collect();
    let mut ctx = Ctx {
        profiles,
        secrets: Vec::new(),
        warnings: Vec::new(),
    };
    let folder = read_group(file, target.to_path_buf(), &mut ctx);
    Ok(ImportReport {
        folder,
        secrets: ctx.secrets,
        warnings: ctx.warnings,
    })
}

struct Ctx<'a, 'i> {
    profiles: Vec<(String, Node<'a, 'i>)>,
    secrets: Vec<ImportedSecret>,
    warnings: Vec<String>,
}

fn read_group(node: Node, path: PathBuf, ctx: &mut Ctx) -> Folder {
    let name = property(node, "name").unwrap_or_else(|| "Imported".into());
    let mut folder = Folder {
        name,
        path,
        settings: FolderSettings {
            credential: read_credentials(node, ctx),
        },
        ..Folder::default()
    };

    for item in node.children().filter(Node::is_element) {
        match item.tag_name().name() {
            "group" => {
                let child_name = property(item, "name").unwrap_or_else(|| "Group".into());
                let child_path = folder.path.join(slug(&child_name));
                folder.folders.push(read_group(item, child_path, ctx));
            }
            "server" => match read_server(item, ctx) {
                Some(connection) => {
                    let file = folder
                        .path
                        .join(format!("{}.toml", unique_stem(&folder, &connection)));
                    folder.connections.push(Entry { file, connection });
                }
                None => ctx.warnings.push(format!(
                    "skipped a server without host name in '{}'",
                    folder.name
                )),
            },
            "smartGroup" => ctx.warnings.push(format!(
                "smart group '{}' skipped (dynamic groups are not supported yet)",
                property(item, "name").unwrap_or_default()
            )),
            _ => {}
        }
    }
    folder
}

fn read_server(node: Node, ctx: &mut Ctx) -> Option<Connection> {
    let host = property(node, "name").filter(|h| !h.is_empty())?;
    let name = property(node, "displayName")
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| host.clone());
    let port = child(node, "connectionSettings")
        .and_then(|s| text_of(s, "port"))
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|p| *p != RdpSettings::DEFAULT_PORT);
    let comment = property(node, "comment").unwrap_or_default();

    let mut connection = Connection::new(name, Endpoint::Rdp(RdpSettings { host, port }));
    connection.credential = read_credentials(node, ctx);
    connection.notes = comment;
    Some(connection)
}

/// Map `<logonCredentials>` to a [`Credential`] reference.
fn read_credentials(node: Node, ctx: &mut Ctx) -> Credential {
    let Some(creds) = child(node, "logonCredentials") else {
        return Credential::Inherit;
    };
    if creds.attribute("inherit").unwrap_or("FromParent") == "FromParent" {
        return Credential::Inherit;
    }
    let profile = text_of(creds, "profileName").unwrap_or_default();
    let source = match profile.as_str() {
        "Windows credentials" => return Credential::CurrentUser,
        // Inline credentials. Older files have no profile name at all.
        "" | "Custom" => creds,
        name => match ctx.profiles.iter().find(|(n, _)| n == name) {
            Some((_, p)) => *p,
            None => {
                ctx.warnings.push(format!(
                    "credential profile '{name}' is stored in RDCMan's local settings, not in the file; \
                     FerryDeck will ask for the password"
                ));
                return Credential::Prompt { username: None };
            }
        },
    };
    credential_from(source, &mut ctx.secrets)
}

/// Read `<userName>`, `<domain>` and `<password>` of a logon credential or a
/// credential profile.
fn credential_from(node: Node, secrets: &mut Vec<ImportedSecret>) -> Credential {
    let user = text_of(node, "userName").filter(|u| !u.is_empty());
    let domain = text_of(node, "domain").filter(|d| !d.is_empty());
    let username = match (domain, user) {
        (Some(d), Some(u)) if !u.contains('\\') && !u.contains('@') => Some(format!("{d}\\{u}")),
        (_, u) => u,
    };
    match text_of(node, "password").filter(|p| !p.is_empty()) {
        Some(protected) => {
            let entry = format!("rdcman-{}", Uuid::new_v4());
            secrets.push(ImportedSecret {
                entry: entry.clone(),
                username: username.clone(),
                protection: Protection::WindowsDpapi,
                protected,
            });
            Credential::Keychain { entry, username }
        }
        None => Credential::Prompt { username },
    }
}

fn unique_stem(folder: &Folder, connection: &Connection) -> String {
    let base = slug(&connection.name);
    let taken = |stem: &str| {
        folder
            .connections
            .iter()
            .any(|e| e.file.file_stem().is_some_and(|s| s == stem))
    };
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|s| !taken(s))
        .expect("infinite iterator")
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.has_tag_name(name))
}

fn text_of(node: Node, name: &str) -> Option<String> {
    child(node, name).map(|n| n.text().unwrap_or("").trim().to_owned())
}

fn property(node: Node, name: &str) -> Option<String> {
    child(node, "properties").and_then(|p| text_of(p, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../tests/fixtures/sample.rdg");

    #[test]
    fn imports_groups_servers_and_credentials() {
        let report = import_str(SAMPLE, Path::new("Imported")).unwrap();
        let root = &report.folder;
        assert_eq!(root.name, "Example Lab");
        assert_eq!(root.path, Path::new("Imported"));
        // The folder's stored password becomes a keychain reference ...
        assert_eq!(report.secrets.len(), 1);
        let secret = &report.secrets[0];
        assert_eq!(secret.username.as_deref(), Some("EXAMPLE\\admin"));
        assert_eq!(secret.protection, Protection::WindowsDpapi);
        assert!(secret.protected.starts_with("AQAAANCMnd8BFdERjHoAwE"));
        assert_eq!(
            root.settings.credential,
            Credential::Keychain {
                entry: secret.entry.clone(),
                username: Some("EXAMPLE\\admin".into())
            }
        );
        // ... and is not printed by Debug.
        assert!(!format!("{secret:?}").contains("AQAAANCMnd8"));
        assert_eq!(root.connection_count(), 4);

        let dc = &root.folders[0];
        assert_eq!(dc.name, "Datacenter");
        assert_eq!(dc.path, Path::new("Imported").join("datacenter"));

        let first = &dc.connections[0];
        assert_eq!(first.connection.name, "DC 01");
        assert_eq!(
            first.file,
            Path::new("Imported").join("datacenter").join("dc-01.toml")
        );
        assert_eq!(
            first.connection.endpoint,
            Endpoint::Rdp(RdpSettings {
                host: "dc01.example.com".into(),
                port: None
            })
        );
        assert_eq!(first.connection.credential, Credential::Inherit);

        // Custom port and display name fallback to host.
        let second = &dc.connections[1];
        assert_eq!(second.connection.name, "192.0.2.20");
        assert_eq!(
            second.connection.endpoint,
            Endpoint::Rdp(RdpSettings {
                host: "192.0.2.20".into(),
                port: Some(3390)
            })
        );
        assert_eq!(second.connection.credential, Credential::CurrentUser);

        // Nested group.
        assert_eq!(dc.folders[0].name, "Backup");
        assert_eq!(dc.folders[0].connections.len(), 1);

        assert_eq!(report.warnings.len(), 1, "smart group warning");
    }

    #[test]
    fn imported_tree_contains_no_password() {
        let report = import_str(SAMPLE, Path::new("")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        crate::workspace::write_tree(dir.path(), &report.folder).unwrap();
        let loaded = crate::workspace::load(dir.path()).unwrap();
        assert_eq!(loaded.connection_count(), 4);

        fn all_text(dir: &Path, out: &mut String) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    all_text(&p, out);
                } else {
                    out.push_str(&std::fs::read_to_string(p).unwrap());
                }
            }
        }
        let mut text = String::new();
        all_text(dir.path(), &mut text);
        assert!(
            !text.contains("AQAAANCMnd8BFdERjHoAwE"),
            "encrypted password leaked into workspace"
        );
        assert!(!text.to_lowercase().contains("password"));
    }

    #[test]
    fn resolved_secrets_are_stored_encrypted_in_workspace() {
        use crate::vault::{self, Vault, tests::TEST_PARAMS};

        let dir = tempfile::tempdir().unwrap();
        let (v, file) = Vault::create("master", TEST_PARAMS).unwrap();
        vault::write(dir.path(), &file).unwrap();

        let mut report = import_str(SAMPLE, Path::new("")).unwrap();
        // Stand-in for DPAPI decryption, which only works on Windows.
        report.resolve_secrets(|s| {
            Some(Credential::Stored {
                username: s.username.clone(),
                password: v.encrypt("example-only").unwrap(),
            })
        });
        assert!(report.secrets.is_empty());
        crate::workspace::write_tree(dir.path(), &report.folder).unwrap();

        // _vault.toml is not mistaken for a connection.
        let loaded = crate::workspace::load(dir.path()).unwrap();
        assert_eq!(loaded.connection_count(), 4);
        let Credential::Stored { username, password } = &loaded.settings.credential else {
            panic!(
                "expected stored credential, got {:?}",
                loaded.settings.credential
            );
        };
        assert_eq!(username.as_deref(), Some("EXAMPLE\\admin"));

        let unlocked = Vault::unlock(&vault::read(dir.path()).unwrap().unwrap(), "master").unwrap();
        assert_eq!(unlocked.decrypt(password).unwrap().as_str(), "example-only");

        let text = std::fs::read_to_string(dir.path().join("_folder.toml")).unwrap();
        assert!(text.contains("source = \"stored\""), "{text}");
        assert!(!text.contains("example-only"));
    }

    #[test]
    fn group_credential_profiles_are_inherited_by_servers() {
        const PROFILES: &str = include_str!("../../tests/fixtures/profiles.rdg");
        use crate::vault::{Vault, tests::TEST_PARAMS};
        let dir = tempfile::tempdir().unwrap();
        let (v, _) = Vault::create("master", TEST_PARAMS).unwrap();
        let mut report = import_str(PROFILES, Path::new("lab")).unwrap();
        assert_eq!(report.secrets.len(), 1);
        assert!(
            report.warnings.iter().any(|w| w.contains("Only on my PC")),
            "{:?}",
            report.warnings
        );
        report.resolve_secrets(|s| {
            Some(Credential::Stored {
                username: s.username.clone(),
                password: v.encrypt("example-only").unwrap(),
            })
        });
        crate::workspace::write_tree(dir.path(), &report.folder).unwrap();

        // The server inherits the group's profile two folders up.
        let file = Path::new("lab/servers/inner/app01.example.com.toml");
        let conn = crate::workspace::read_connection(dir.path(), file).unwrap();
        let effective = crate::workspace::effective_credential(dir.path(), file, &conn).unwrap();
        let Credential::Stored { username, .. } = effective else {
            panic!("expected stored credential, got {effective:?}");
        };
        assert_eq!(username.as_deref(), Some("EXAMPLE\\labadmin"));

        // A profile that only exists on the original PC becomes a prompt.
        let file = Path::new("lab/local-profile/web01.example.com.toml");
        let conn = crate::workspace::read_connection(dir.path(), file).unwrap();
        let effective = crate::workspace::effective_credential(dir.path(), file, &conn).unwrap();
        assert!(
            matches!(effective, Credential::Prompt { .. }),
            "{effective:?}"
        );
    }

    #[test]
    fn unresolved_secrets_fall_back_to_prompt() {
        let mut report = import_str(SAMPLE, Path::new("")).unwrap();
        report.resolve_secrets(|_| None);
        assert_eq!(
            report.folder.settings.credential,
            Credential::Prompt {
                username: Some("EXAMPLE\\admin".into())
            }
        );
    }

    #[test]
    fn rejects_non_rdcman_xml() {
        assert!(import_str("<foo/>", Path::new("")).is_err());
        assert!(import_str("not xml", Path::new("")).is_err());
    }
}
