//! The connection model.
//!
//! A deliberate design rule: **no type in this module can hold a plaintext
//! password or private key.** A password is either stored encrypted with the
//! workspace key ([`Credential::Stored`], see [`crate::vault`]) or referenced
//! from an external source (keychain, password manager, prompt). This keeps
//! workspace files safe to share through Git, a network drive or any other
//! sync mechanism.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::EncryptedSecret;

/// A single saved connection (one `.toml` file in a workspace).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    /// Stable identifier, survives renames and moves.
    pub id: Uuid,
    /// Display name shown in the tree.
    pub name: String,
    /// Protocol and protocol-specific settings.
    #[serde(flatten)]
    pub endpoint: Endpoint,
    /// Where the secret for this connection comes from.
    #[serde(default, skip_serializing_if = "Credential::is_inherit")]
    pub credential: Credential,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

impl Connection {
    /// Check the connection before saving or connecting. Rejects values that
    /// could be misread by the native clients (whitespace or control
    /// characters in host names, hosts starting with `-`, non-http URLs).
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("name must not be empty".into());
        }
        match &self.endpoint {
            Endpoint::Rdp(RdpSettings { host, .. }) | Endpoint::Ssh(SshSettings { host, .. }) => {
                if host.is_empty() {
                    return Err("host must not be empty".into());
                }
                if host.starts_with('-')
                    || host.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err(format!("invalid host name: {host:?}"));
                }
            }
            Endpoint::Web(WebSettings { url }) => {
                let lower = url.to_ascii_lowercase();
                if !(lower.starts_with("https://") || lower.starts_with("http://"))
                    || url.chars().any(char::is_control)
                {
                    return Err("URL must start with https:// or http://".into());
                }
            }
        }
        let user_ok = |u: &Option<String>| {
            u.as_deref()
                .is_none_or(|u| !u.chars().any(char::is_control))
        };
        let ok = match &self.credential {
            Credential::Prompt { username } | Credential::SshAgent { username } => {
                user_ok(username)
            }
            Credential::Stored { username, .. } | Credential::Keychain { username, .. } => {
                user_ok(username)
            }
            _ => true,
        };
        if !ok {
            return Err("invalid username".into());
        }
        Ok(())
    }

    pub fn new(name: impl Into<String>, endpoint: Endpoint) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            endpoint,
            credential: Credential::Inherit,
            tags: Vec::new(),
            notes: String::new(),
        }
    }
}

/// The protocol of a connection together with its settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "protocol", rename_all = "lowercase")]
pub enum Endpoint {
    Rdp(RdpSettings),
    Ssh(SshSettings),
    Web(WebSettings),
}

impl Endpoint {
    pub fn protocol_name(&self) -> &'static str {
        match self {
            Endpoint::Rdp(_) => "rdp",
            Endpoint::Ssh(_) => "ssh",
            Endpoint::Web(_) => "web",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RdpSettings {
    pub host: String,
    /// Defaults to 3389 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl RdpSettings {
    pub const DEFAULT_PORT: u16 = 3389;

    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or(Self::DEFAULT_PORT)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SshSettings {
    pub host: String,
    /// Defaults to 22 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl SshSettings {
    pub const DEFAULT_PORT: u16 = 22;

    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or(Self::DEFAULT_PORT)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebSettings {
    pub url: String,
}

/// Service name under which FerryDeck stores entries in the OS keychain.
pub const KEYCHAIN_SERVICE: &str = "FerryDeck";

/// Where the secret for a connection comes from.
///
/// Usernames are not secret and are stored in plain text; passwords only
/// encrypted ([`Credential::Stored`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "kebab-case")]
pub enum Credential {
    /// Use whatever the parent folder defines (the default).
    #[default]
    Inherit,
    /// No credentials (e.g. a public website).
    None,
    /// Ask the user when connecting.
    Prompt {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
    },
    /// Password stored in the workspace, encrypted with the workspace key
    /// (unlocked by the master password). Shared with everyone who has the
    /// workspace and the master password.
    Stored {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
        password: EncryptedSecret,
    },
    /// The current OS login (Windows integrated auth, Kerberos).
    CurrentUser,
    /// Keys from the local SSH agent.
    SshAgent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
    },
    /// An entry in the OS keychain (Windows Credential Manager, macOS
    /// Keychain, Secret Service), stored per user and never shared.
    /// `entry` is the account name under the service [`KEYCHAIN_SERVICE`].
    Keychain {
        entry: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        username: Option<String>,
    },
    /// An item in a Bitwarden or Vaultwarden vault.
    Bitwarden { item: String },
    /// An entry in a KeePassXC database.
    Keepassxc { entry: String },
}

impl Credential {
    pub fn is_inherit(&self) -> bool {
        matches!(self, Credential::Inherit)
    }
}

/// Settings stored in a folder's `_folder.toml` and inherited by its children.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FolderSettings {
    #[serde(default, skip_serializing_if = "Credential::is_inherit")]
    pub credential: Credential,
}

impl FolderSettings {
    pub fn is_empty(&self) -> bool {
        self == &FolderSettings::default()
    }
}

/// Used when no folder up the chain defines a credential.
static FALLBACK: Credential = Credential::Prompt { username: None };

/// Resolve [`Credential::Inherit`] by walking up the folder chain.
///
/// `ancestors` is ordered from the nearest folder to the workspace root.
pub fn resolve_credential<'a>(
    own: &'a Credential,
    ancestors: impl IntoIterator<Item = &'a FolderSettings>,
) -> &'a Credential {
    if !own.is_inherit() {
        return own;
    }
    ancestors
        .into_iter()
        .map(|f| &f.credential)
        .find(|c| !c.is_inherit())
        .unwrap_or(&FALLBACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_round_trip() {
        let mut c = Connection::new(
            "Jump host",
            Endpoint::Ssh(SshSettings {
                host: "jump.example.com".into(),
                port: Some(2222),
            }),
        );
        c.credential = Credential::SshAgent {
            username: Some("admin".into()),
        };
        c.tags = vec!["linux".into()];

        let text = toml::to_string(&c).unwrap();
        assert!(text.contains("protocol = \"ssh\""), "{text}");
        assert!(text.contains("source = \"ssh-agent\""), "{text}");
        let back: Connection = toml::from_str(&text).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn minimal_file_parses_with_defaults() {
        let c: Connection = toml::from_str(
            r#"
            id = "6f1c1f3e-2b7a-4d0e-9a51-0c4b5f0e9b11"
            name = "Intranet"
            protocol = "web"
            url = "https://intranet.example.com"
            "#,
        )
        .unwrap();
        assert_eq!(c.credential, Credential::Inherit);
        assert!(matches!(c.endpoint, Endpoint::Web(_)));
    }

    #[test]
    fn validate_rejects_dangerous_values() {
        let ssh = |h: &str| {
            Connection::new(
                "x",
                Endpoint::Ssh(SshSettings {
                    host: h.into(),
                    port: None,
                }),
            )
        };
        assert!(ssh("host.example.com").validate().is_ok());
        assert!(ssh("-oProxyCommand=x").validate().is_err());
        assert!(ssh("a b").validate().is_err());
        assert!(ssh("a\r\nusername:s:x").validate().is_err());
        assert!(ssh("").validate().is_err());
        let web = |u: &str| Connection::new("x", Endpoint::Web(WebSettings { url: u.into() }));
        assert!(web("https://x.example.com").validate().is_ok());
        assert!(web("javascript:alert(1)").validate().is_err());
        assert!(web("file:///etc/passwd").validate().is_err());
    }

    #[test]
    fn inherit_walks_up_to_first_concrete_credential() {
        let child = FolderSettings::default();
        let parent = FolderSettings {
            credential: Credential::Keychain {
                entry: "team-admin".into(),
                username: None,
            },
        };
        let own = Credential::Inherit;
        assert_eq!(
            resolve_credential(&own, [&child, &parent]),
            &Credential::Keychain {
                entry: "team-admin".into(),
                username: None,
            }
        );
        // Nothing defined anywhere: ask the user.
        assert_eq!(
            resolve_credential(&own, [&child]),
            &Credential::Prompt { username: None }
        );
    }
}
