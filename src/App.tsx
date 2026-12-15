import { useCallback, useEffect, useState } from "react";
import { open, ask } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { Tree, type Selection } from "./components/Tree";
import { ConnectionDetails, FolderDetails } from "./components/Details";
import { ConnectionEditor } from "./components/ConnectionEditor";
import { FolderEditor } from "./components/FolderEditor";
import { PasswordPrompt } from "./components/PasswordPrompt";
import { TerminalView } from "./components/TerminalView";
import { VaultPanel } from "./components/VaultPanel";
import type { Entry, Folder, VaultStatus } from "./types";
import { findEntry, findFolder, parentOf } from "./types";
import "./App.css";

const LAST_WORKSPACE = "ferrydeck.lastWorkspace";

type Editor = { kind: "connection"; file?: string; folder: string } | { kind: "folder"; path: string };

interface SshTab {
  key: number;
  title: string;
  file: string;
  username?: string;
  password?: string;
  closed: boolean;
}

interface Prompt {
  entry: Entry;
  username?: string;
  askUsername: boolean;
  hint: string;
}

let tabCounter = 0;

export default function App() {
  const [workspacePath, setWorkspacePath] = useState<string>();
  const [tree, setTree] = useState<Folder>();
  const [selection, setSelection] = useState<Selection>();
  const [editor, setEditor] = useState<Editor>();
  const [filter, setFilter] = useState("");
  const [message, setMessage] = useState<{ text: string; error?: boolean }>();
  const [vaultStatus, setVaultStatus] = useState<VaultStatus>("none");
  const [tabs, setTabs] = useState<SshTab[]>([]);
  const [activeTab, setActiveTab] = useState<number>(0); // 0 = overview
  const [prompt, setPrompt] = useState<Prompt>();
  const [newFolderIn, setNewFolderIn] = useState<string>();

  const info = (text: string) => setMessage({ text });

  // Informational messages fade out on their own; errors stay until clicked.
  useEffect(() => {
    if (!message || message.error) return;
    const t = setTimeout(() => setMessage(undefined), 8000);
    return () => clearTimeout(t);
  }, [message]);
  const fail = (e: unknown) => setMessage({ text: String(e), error: true });

  const reload = useCallback(async (path = workspacePath) => {
    if (!path) return;
    setTree(await api.loadWorkspace(path));
    setVaultStatus(await api.vaultStatus(path));
  }, [workspacePath]);

  async function openWorkspace(path: string) {
    try {
      await api.lockVault();
      setTree(await api.loadWorkspace(path));
      setVaultStatus(await api.vaultStatus(path));
      setWorkspacePath(path);
      setSelection({ kind: "folder", path: "" });
      setEditor(undefined);
      setMessage(undefined);
      localStorage.setItem(LAST_WORKSPACE, path);
    } catch (e) {
      fail(e);
    }
  }

  useEffect(() => {
    api.initialWorkspace().then((fromArgs) => {
      const path = fromArgs ?? localStorage.getItem(LAST_WORKSPACE);
      if (path) openWorkspace(path);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function chooseWorkspace() {
    const path = await open({ directory: true, title: "Open or create a workspace folder" });
    if (typeof path === "string") await openWorkspace(path);
  }

  async function importRdcman() {
    if (!workspacePath) return;
    const rdgPath = await open({ title: "Import RDCMan file", filters: [{ name: "RDCMan", extensions: ["rdg"] }] });
    if (typeof rdgPath !== "string") return;
    try {
      const s = await api.importRdcman(workspacePath, rdgPath);
      await reload();
      const parts = [`Imported ${s.connections} connections.`];
      if (s.passwords_imported > 0) parts.push(`${s.passwords_imported} passwords stored encrypted in the workspace.`);
      if (s.passwords_failed > 0) parts.push(`${s.passwords_failed} passwords could not be imported; FerryDeck will ask for them.`);
      parts.push(...s.warnings);
      info(parts.join(" "));
    } catch (e) {
      fail(e);
    }
  }

  // --- connecting -------------------------------------------------------

  async function connect(entry: Entry, username?: string, password?: string) {
    if (!workspacePath) return;
    try {
      if (password === undefined) {
        const p = await api.prepareConnect(workspacePath, entry.file);
        if (p.needs_password) {
          setPrompt({
            entry,
            username: p.username,
            askUsername: p.needs_username,
            hint: p.source || `Connecting to ${entry.connection.name}`,
          });
          return;
        }
      }
      const c = entry.connection;
      if (c.protocol === "ssh") {
        const key = ++tabCounter;
        setTabs((t) => [...t, { key, title: c.name, file: entry.file, username, password, closed: false }]);
        setActiveTab(key);
      } else if (c.protocol === "rdp") {
        info(await api.openRdp(workspacePath, entry.file, username, password));
      } else {
        await api.openWeb(workspacePath, entry.file, true);
      }
    } catch (e) {
      fail(e);
    }
  }

  function closeTab(key: number) {
    setTabs((t) => t.filter((x) => x.key !== key));
    if (activeTab === key) setActiveTab(0);
  }

  // --- editing ----------------------------------------------------------

  async function deleteConnection(entry: Entry) {
    if (!workspacePath) return;
    if (!(await ask(`Delete "${entry.connection.name}"?`, { title: "Delete connection", kind: "warning" }))) return;
    try {
      await api.deleteConnection(workspacePath, entry.file);
      setSelection({ kind: "folder", path: parentOf(entry.file) });
      await reload();
    } catch (e) {
      fail(e);
    }
  }

  async function deleteFolder(folder: Folder) {
    if (!workspacePath) return;
    const ok = await ask(`Delete folder "${folder.name}" and everything in it?`, { title: "Delete folder", kind: "warning" });
    if (!ok) return;
    try {
      await api.deleteFolder(workspacePath, folder.path);
      setSelection({ kind: "folder", path: parentOf(folder.path) });
      await reload();
    } catch (e) {
      fail(e);
    }
  }

  async function createFolder(parent: string, name: string) {
    if (!workspacePath) return;
    try {
      const path = await api.createFolder(workspacePath, parent, name);
      setNewFolderIn(undefined);
      await reload();
      setSelection({ kind: "folder", path });
    } catch (e) {
      fail(e);
    }
  }

  const selectedEntry = tree && selection?.kind === "connection" ? findEntry(tree, selection.file) : undefined;
  const selectedFolder = tree && selection?.kind === "folder" ? findFolder(tree, selection.path) : undefined;
  const currentFolder = selection?.kind === "folder" ? selection.path : selection ? parentOf(selection.file) : "";

  function mainPane() {
    if (!workspacePath || !tree) {
      return (
        <section className="welcome">
          <h2>Welcome to FerryDeck</h2>
          <p>Open a folder to use as your workspace. An empty folder starts a new workspace; a shared folder (Git, network drive, OneDrive) lets your team use the same connections.</p>
          <button className="primary" onClick={chooseWorkspace}>
            Open workspace folder
          </button>
        </section>
      );
    }
    if (editor?.kind === "connection") {
      const entry = editor.file ? findEntry(tree, editor.file) : undefined;
      return (
        <ConnectionEditor
          key={editor.file ?? "new"}
          workspacePath={workspacePath}
          tree={tree}
          entry={entry}
          folder={editor.folder}
          vaultStatus={vaultStatus}
          onCancel={() => setEditor(undefined)}
          onSaved={async (file) => {
            setEditor(undefined);
            await reload();
            setSelection({ kind: "connection", file });
          }}
        />
      );
    }
    if (editor?.kind === "folder") {
      const folder = findFolder(tree, editor.path);
      if (folder)
        return (
          <FolderEditor
            key={folder.path}
            workspacePath={workspacePath}
            folder={folder}
            vaultStatus={vaultStatus}
            onCancel={() => setEditor(undefined)}
            onSaved={async (path) => {
              setEditor(undefined);
              await reload();
              setSelection({ kind: "folder", path });
            }}
          />
        );
    }
    if (selectedEntry) {
      return (
        <ConnectionDetails
          entry={selectedEntry}
          onConnect={() => connect(selectedEntry)}
          onOpenInBrowser={() => api.openWeb(workspacePath, selectedEntry.file, false).catch(fail)}
          onEdit={() => setEditor({ kind: "connection", file: selectedEntry.file, folder: parentOf(selectedEntry.file) })}
          onDuplicate={async () => {
            try {
              const file = await api.duplicateConnection(workspacePath, selectedEntry.file);
              await reload();
              setSelection({ kind: "connection", file });
            } catch (e) {
              fail(e);
            }
          }}
          onDelete={() => deleteConnection(selectedEntry)}
          onCopy={(field) =>
            api
              .copyCredential(workspacePath, selectedEntry.file, field)
              .then(() => info(field === "password" ? "Password copied. It is removed from the clipboard after 30 seconds." : "Username copied."))
              .catch(fail)
          }
        />
      );
    }
    if (selectedFolder) {
      return (
        <FolderDetails
          folder={selectedFolder}
          onNewConnection={() => setEditor({ kind: "connection", folder: selectedFolder.path })}
          onNewFolder={() => setNewFolderIn(selectedFolder.path)}
          onEdit={() => setEditor({ kind: "folder", path: selectedFolder.path })}
          onDelete={() => deleteFolder(selectedFolder)}
        />
      );
    }
    return <p className="hint">Select a connection or folder.</p>;
  }

  return (
    <div className="layout">
      <aside className="sidebar">
        <header>
          <h1>FerryDeck</h1>
          <div className="actions">
            <button onClick={chooseWorkspace} title="Open another workspace folder">
              Open…
            </button>
            <button onClick={importRdcman} disabled={!workspacePath}>
              Import RDCMan
            </button>
          </div>
          {workspacePath && (
            <>
              <VaultPanel workspacePath={workspacePath} status={vaultStatus} onChange={() => reload()} />
              <div className="actions">
                <button onClick={() => setEditor({ kind: "connection", folder: currentFolder })}>+ Connection</button>
                <button onClick={() => setNewFolderIn(currentFolder)}>+ Folder</button>
              </div>
              <input type="search" placeholder="Search" value={filter} onChange={(e) => setFilter(e.target.value)} />
            </>
          )}
        </header>
        {tree && (
          <Tree
            folder={tree}
            selection={selection}
            filter={filter}
            onSelect={(s) => {
              setSelection(s);
              setEditor(undefined);
              setMessage(undefined);
              setActiveTab(0);
            }}
            onOpen={(e) => connect(e)}
          />
        )}
      </aside>
      <main>
        <nav className="tabs">
          <button className={activeTab === 0 ? "active" : ""} onClick={() => setActiveTab(0)}>
            Overview
          </button>
          {tabs.map((t) => (
            <span key={t.key} className={`tab ${activeTab === t.key ? "active" : ""} ${t.closed ? "closed" : ""}`}>
              <button onClick={() => setActiveTab(t.key)}>{t.title}</button>
              <button className="close" title="Close" onClick={() => closeTab(t.key)}>
                ×
              </button>
            </span>
          ))}
        </nav>
        {message && (
          <div className={`message ${message.error ? "error" : ""}`} onClick={() => setMessage(undefined)}>
            {message.text}
          </div>
        )}
        <div className="pane" hidden={activeTab !== 0}>
          {mainPane()}
        </div>
        {workspacePath &&
          tabs.map((t) => (
            <div key={t.key} className="pane terminal-pane" hidden={activeTab !== t.key}>
              <TerminalView
                workspacePath={workspacePath}
                file={t.file}
                username={t.username}
                password={t.password}
                active={activeTab === t.key}
                onExit={() => setTabs((all) => all.map((x) => (x.key === t.key ? { ...x, closed: true } : x)))}
                onError={fail}
              />
            </div>
          ))}
      </main>
      {prompt && (
        <PasswordPrompt
          title={`Connect to ${prompt.entry.connection.name}`}
          hint={prompt.hint}
          username={prompt.username}
          askUsername={prompt.askUsername}
          onCancel={() => setPrompt(undefined)}
          onSubmit={(username, password) => {
            setPrompt(undefined);
            connect(prompt.entry, username ?? prompt.username, password);
          }}
        />
      )}
      {newFolderIn !== undefined && (
        <NewFolderDialog onCancel={() => setNewFolderIn(undefined)} onCreate={(name) => createFolder(newFolderIn, name)} />
      )}
    </div>
  );
}

function NewFolderDialog({ onCreate, onCancel }: { onCreate: (name: string) => void; onCancel: () => void }) {
  const [name, setName] = useState("");
  return (
    <div className="modal-backdrop" onKeyDown={(e) => e.key === "Escape" && onCancel()}>
      <form
        className="modal"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) onCreate(name.trim());
        }}
      >
        <h3>New folder</h3>
        <label>
          Name
          <input autoFocus value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="buttons">
          <button type="submit" className="primary">
            Create
          </button>
          <button type="button" onClick={onCancel}>
            Cancel
          </button>
        </div>
      </form>
    </div>
  );
}
