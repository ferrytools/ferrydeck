import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export type VaultStatus = "none" | "locked" | "unlocked";

interface Props {
  workspacePath: string;
  status: VaultStatus;
  onChange: () => void;
}

/** Create, unlock or lock the workspace's password vault. */
export function VaultPanel({ workspacePath, status, onChange }: Props) {
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string>();

  async function run(command: string, args: Record<string, unknown>) {
    try {
      await invoke(command, args);
      setPassword("");
      setConfirm("");
      setError(undefined);
      onChange();
    } catch (e) {
      setError(String(e));
    }
  }

  if (status === "unlocked") {
    return (
      <div className="vault">
        <span>Passwords unlocked</span>
        <button onClick={() => run("lock_vault", {})}>Lock</button>
      </div>
    );
  }

  const creating = status === "none";
  return (
    <form
      className="vault"
      onSubmit={(e) => {
        e.preventDefault();
        if (creating && password !== confirm) {
          setError("Passwords do not match.");
          return;
        }
        run(creating ? "create_vault" : "unlock_vault", { workspacePath, masterPassword: password });
      }}
    >
      <label>{creating ? "Set a master password to store passwords in this workspace" : "Master password"}</label>
      <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="off" />
      {creating && (
        <input
          type="password"
          placeholder="Repeat"
          value={confirm}
          onChange={(e) => setConfirm(e.target.value)}
          autoComplete="off"
        />
      )}
      <button type="submit" disabled={!password}>
        {creating ? "Create vault" : "Unlock"}
      </button>
      {error && <div className="error">{error}</div>}
    </form>
  );
}
