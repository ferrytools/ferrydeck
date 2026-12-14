import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Tree } from "./components/Tree";
import { Details } from "./components/Details";
import { VaultPanel, type VaultStatus } from "./components/VaultPanel";
import type { Entry, Folder, ImportSummary } from "./types";
import "./App.css";

export default function App() {
  const [workspacePath, setWorkspacePath] = useState<string>();
  const [tree, setTree] = useState<Folder>();
  const [selected, setSelected] = useState<Entry>();
  const [filter, setFilter] = useState("");
  const [message, setMessage] = useState<string>();
  const [vaultStatus, setVaultStatus] = useState<VaultStatus>("none");

  async function refreshVault(path: string) {
    setVaultStatus(await invoke<VaultStatus>("vault_status", { workspacePath: path }));
  }

  async function load(path: string) {
    try {
      setTree(await invoke<Folder>("load_workspace", { path }));
      setWorkspacePath(path);
      await refreshVault(path);
      setSelected(undefined);
      setMessage(undefined);
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function openWorkspace() {
    const path = await open({ directory: true, title: "Open workspace folder" });
    if (typeof path === "string") await load(path);
  }

  async function importRdcman() {
    if (!workspacePath) return;
    const rdgPath = await open({
      title: "Import RDCMan file",
      filters: [{ name: "RDCMan", extensions: ["rdg"] }],
    });
    if (typeof rdgPath !== "string") return;
    try {
      const s = await invoke<ImportSummary>("import_rdcman", { rdgPath, workspacePath });
      await load(workspacePath);
      const parts = [`Imported ${s.connections} connections.`];
      if (s.passwords_imported > 0) parts.push(`${s.passwords_imported} passwords stored encrypted in the workspace.`);
      if (s.passwords_failed > 0) parts.push(`${s.passwords_failed} passwords could not be imported; FerryDeck will ask for them.`);
      parts.push(...s.warnings);
      setMessage(parts.join(" "));
    } catch (e) {
      setMessage(String(e));
    }
  }

  return (
    <div className="layout">
      <aside className="sidebar">
        <header>
          <h1>FerryDeck</h1>
          <div className="actions">
            <button onClick={openWorkspace}>Open workspace</button>
            <button onClick={importRdcman} disabled={!workspacePath}>
              Import RDCMan
            </button>
          </div>
          {workspacePath && (
            <VaultPanel workspacePath={workspacePath} status={vaultStatus} onChange={() => refreshVault(workspacePath)} />
          )}
          {tree && (
            <input
              type="search"
              placeholder="Search connections"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
          )}
        </header>
        {tree ? (
          <Tree folder={tree} selectedId={selected?.connection.id} onSelect={setSelected} filter={filter} />
        ) : (
          <p className="hint">Open a folder to start. Any folder works; FerryDeck stores one file per connection.</p>
        )}
      </aside>
      <main>
        {message && <div className="message">{message}</div>}
        {selected ? <Details entry={selected} /> : <p className="hint">Select a connection.</p>}
      </main>
    </div>
  );
}
