import type { Credential, CredentialSource, VaultStatus } from "../types";

const LABELS: Record<CredentialSource, string> = {
  inherit: "Inherit from folder",
  stored: "Password stored in workspace (encrypted)",
  prompt: "Ask when connecting",
  "current-user": "Current OS login",
  "ssh-agent": "SSH agent / SSH keys",
  keychain: "My OS keychain (personal)",
  bitwarden: "Bitwarden (not integrated yet, asks)",
  keepassxc: "KeePassXC (not integrated yet, asks)",
  none: "No credentials",
};

interface Props {
  value: Credential;
  onChange: (c: Credential) => void;
  newPassword: string;
  onNewPassword: (p: string) => void;
  vaultStatus: VaultStatus;
  /** Folders cannot inherit from themselves at the root. */
  allowInherit?: boolean;
}

function withUsername(c: Credential, username: string): Credential {
  const u = username || undefined;
  switch (c.source) {
    case "prompt":
    case "ssh-agent":
    case "stored":
    case "keychain":
      return { ...c, username: u };
    default:
      return c;
  }
}

function blank(source: CredentialSource, username?: string): Credential {
  switch (source) {
    case "stored":
      return { source, username, password: "" };
    case "keychain":
      return { source, entry: "", username };
    case "bitwarden":
      return { source, item: "" };
    case "keepassxc":
      return { source, entry: "" };
    case "prompt":
    case "ssh-agent":
      return { source, username };
    default:
      return { source } as Credential;
  }
}

export function CredentialEditor({ value, onChange, newPassword, onNewPassword, vaultStatus, allowInherit = true }: Props) {
  const username = "username" in value ? (value.username ?? "") : "";
  const hasUsername = ["prompt", "ssh-agent", "stored", "keychain"].includes(value.source);
  const hasSaved = value.source === "stored" && value.password !== "";
  const sources = (Object.keys(LABELS) as CredentialSource[]).filter((s) => allowInherit || s !== "inherit");

  return (
    <fieldset className="credential">
      <legend>Credentials</legend>
      <label>
        Source
        <select value={value.source} onChange={(e) => onChange(blank(e.target.value as CredentialSource, username || undefined))}>
          {sources.map((s) => (
            <option key={s} value={s}>
              {LABELS[s]}
            </option>
          ))}
        </select>
      </label>
      {hasUsername && (
        <label>
          Username
          <input value={username} placeholder="DOMAIN\user or user" onChange={(e) => onChange(withUsername(value, e.target.value))} />
        </label>
      )}
      {value.source === "stored" && (
        <label>
          Password
          {vaultStatus === "unlocked" ? (
            <input
              type="password"
              autoComplete="new-password"
              value={newPassword}
              placeholder={hasSaved ? "unchanged (type to replace)" : ""}
              onChange={(e) => onNewPassword(e.target.value)}
            />
          ) : (
            <span className="hint">Unlock or create the workspace vault to set a password.</span>
          )}
        </label>
      )}
      {value.source === "keychain" && (
        <>
          <label>
            Keychain entry
            <input value={value.entry} placeholder="generated automatically" onChange={(e) => onChange({ ...value, entry: e.target.value })} />
          </label>
          <label>
            Password
            <input
              type="password"
              autoComplete="new-password"
              value={newPassword}
              placeholder="unchanged (type to save in your keychain)"
              onChange={(e) => onNewPassword(e.target.value)}
            />
          </label>
        </>
      )}
      {value.source === "bitwarden" && (
        <label>
          Item
          <input value={value.item} onChange={(e) => onChange({ ...value, item: e.target.value })} />
        </label>
      )}
      {value.source === "keepassxc" && (
        <label>
          Entry
          <input value={value.entry} onChange={(e) => onChange({ ...value, entry: e.target.value })} />
        </label>
      )}
    </fieldset>
  );
}
