import { useState } from "react";
import type { Connection, Credential, Entry, Folder, Protocol, VaultStatus } from "../types";
import { allFolders, parentOf } from "../types";
import { CredentialEditor } from "./CredentialEditor";
import { api } from "../api";

interface Props {
  workspacePath: string;
  tree: Folder;
  /** Existing connection, or undefined for a new one. */
  entry?: Entry;
  folder: string;
  vaultStatus: VaultStatus;
  onSaved: (file: string) => void;
  onCancel: () => void;
}

function newConnection(): Connection {
  return { id: crypto.randomUUID(), name: "", protocol: "rdp", host: "", credential: { source: "inherit" } };
}

export function ConnectionEditor({ workspacePath, tree, entry, folder: initialFolder, vaultStatus, onSaved, onCancel }: Props) {
  const [c, setC] = useState<Connection>(() => (entry ? structuredClone(entry.connection) : newConnection()));
  const [folder, setFolder] = useState(entry ? parentOf(entry.file) : initialFolder);
  const [newPassword, setNewPassword] = useState("");
  const [tags, setTags] = useState((entry?.connection.tags ?? []).join(", "));
  const [error, setError] = useState<string>();
  const [saving, setSaving] = useState(false);

  function setProtocol(p: Protocol) {
    const base = { id: c.id, name: c.name, credential: c.credential, notes: c.notes, tags: c.tags };
    const host = "host" in c ? c.host : "";
    setC(p === "web" ? { ...base, protocol: "web", url: "url" in c ? c.url : "https://" } : { ...base, protocol: p, host });
  }

  async function save() {
    setSaving(true);
    try {
      const connection: Connection = {
        ...c,
        tags: tags.split(",").map((t) => t.trim()).filter(Boolean),
      };
      if (connection.credential?.source === "inherit") delete connection.credential;
      const file = await api.saveConnection(workspacePath, {
        folder,
        file: entry?.file,
        connection,
        new_password: newPassword || undefined,
      });
      onSaved(file);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }

  const defaultPort = c.protocol === "rdp" ? 3389 : 22;

  return (
    <form
      className="editor"
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <h2>{entry ? "Edit connection" : "New connection"}</h2>
      <label>
        Name
        <input autoFocus value={c.name} onChange={(e) => setC({ ...c, name: e.target.value })} required />
      </label>
      <label>
        Protocol
        <select value={c.protocol} onChange={(e) => setProtocol(e.target.value as Protocol)}>
          <option value="rdp">RDP (Remote Desktop)</option>
          <option value="ssh">SSH</option>
          <option value="web">Website</option>
        </select>
      </label>
      {c.protocol === "web" ? (
        <label>
          URL
          <input value={c.url} onChange={(e) => setC({ ...c, url: e.target.value })} placeholder="https://" required />
        </label>
      ) : (
        <div className="row">
          <label className="grow">
            Host
            <input
              value={c.host}
              onChange={(e) => setC({ ...c, host: e.target.value.trim() } as Connection)}
              placeholder="server.example.com or 192.0.2.10"
              required
            />
          </label>
          <label className="port">
            Port
            <input
              type="number"
              min={1}
              max={65535}
              value={c.port ?? ""}
              placeholder={String(defaultPort)}
              onChange={(e) => setC({ ...c, port: e.target.value ? Number(e.target.value) : undefined } as Connection)}
            />
          </label>
        </div>
      )}
      <label>
        Folder
        <select value={folder} onChange={(e) => setFolder(e.target.value)}>
          {allFolders(tree).map((f) => (
            <option key={f.path} value={f.path}>
              {f.path || `${tree.name} (top level)`}
            </option>
          ))}
        </select>
      </label>
      <CredentialEditor
        value={c.credential ?? { source: "inherit" }}
        onChange={(credential: Credential) => setC({ ...c, credential })}
        newPassword={newPassword}
        onNewPassword={setNewPassword}
        vaultStatus={vaultStatus}
      />
      <label>
        Tags
        <input value={tags} onChange={(e) => setTags(e.target.value)} placeholder="comma separated" />
      </label>
      <label>
        Notes
        <textarea value={c.notes ?? ""} rows={4} onChange={(e) => setC({ ...c, notes: e.target.value })} />
      </label>
      {error && <div className="error">{error}</div>}
      <div className="buttons">
        <button type="submit" className="primary" disabled={saving}>
          Save
        </button>
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}
