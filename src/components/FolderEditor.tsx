import { useState } from "react";
import type { Credential, Folder, VaultStatus } from "../types";
import { CredentialEditor } from "./CredentialEditor";
import { api } from "../api";

interface Props {
  workspacePath: string;
  folder: Folder;
  vaultStatus: VaultStatus;
  onSaved: (path: string) => void;
  onCancel: () => void;
}

export function FolderEditor({ workspacePath, folder, vaultStatus, onSaved, onCancel }: Props) {
  const isRoot = folder.path === "";
  const [name, setName] = useState(folder.name);
  const [credential, setCredential] = useState<Credential>(folder.settings.credential ?? { source: "inherit" });
  const [newPassword, setNewPassword] = useState("");
  const [error, setError] = useState<string>();

  async function save() {
    try {
      let path = folder.path;
      if (!isRoot && name.trim() !== folder.name) {
        path = await api.renameFolder(workspacePath, folder.path, name);
      }
      const settings = credential.source === "inherit" ? {} : { credential };
      await api.saveFolderSettings(workspacePath, path, settings, newPassword || undefined);
      onSaved(path);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <form
      className="editor"
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <h2>{isRoot ? "Workspace settings" : "Edit folder"}</h2>
      {!isRoot && (
        <label>
          Name
          <input autoFocus value={name} onChange={(e) => setName(e.target.value)} required />
        </label>
      )}
      <p className="hint">Connections in this folder that use "Inherit from folder" get these credentials.</p>
      <CredentialEditor
        value={credential}
        onChange={setCredential}
        newPassword={newPassword}
        onNewPassword={setNewPassword}
        vaultStatus={vaultStatus}
      />
      {error && <div className="error">{error}</div>}
      <div className="buttons">
        <button type="submit" className="primary">
          Save
        </button>
        <button type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}
