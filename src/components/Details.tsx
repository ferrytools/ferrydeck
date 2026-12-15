import type { Credential, Entry, Folder } from "../types";
import { inheritedCredential } from "../types";

export function describeCredential(c?: Credential): string {
  switch (c?.source ?? "inherit") {
    case "inherit":
      return "Inherited from folder";
    case "none":
      return "None";
    case "prompt":
      return withUser("Ask on connect", c);
    case "stored":
      return withUser("Stored in workspace (encrypted)", c);
    case "current-user":
      return "Current OS login";
    case "ssh-agent":
      return withUser("SSH agent / keys", c);
    case "keychain":
      return withUser("My OS keychain", c);
    case "bitwarden":
      return `Bitwarden: ${(c as { item: string }).item}`;
    case "keepassxc":
      return `KeePassXC: ${(c as { entry: string }).entry}`;
  }
}

function describeEffective(tree: Folder, entry: Entry): string {
  const own = entry.connection.credential;
  if (own && own.source !== "inherit") return describeCredential(own);
  const inherited = inheritedCredential(tree, entry.file);
  if (!inherited) return "Ask on connect (nothing set on any folder)";
  return `${describeCredential(inherited.credential)}, from folder "${inherited.folder.name}"`;
}

function withUser(text: string, c?: Credential): string {
  return c && "username" in c && c.username ? `${text} (${c.username})` : text;
}

interface ConnectionProps {
  entry: Entry;
  tree: Folder;
  onConnect: () => void;
  onOpenInBrowser: () => void;
  onOpenExternal: () => void;
  onEdit: () => void;
  onDuplicate: () => void;
  onDelete: () => void;
  onCopy: (field: "username" | "password") => void;
}

export function ConnectionDetails({ entry, tree, onConnect, onOpenInBrowser, onOpenExternal, onEdit, onDuplicate, onDelete, onCopy }: ConnectionProps) {
  const c = entry.connection;
  const target = c.protocol === "web" ? c.url : `${c.host}:${c.port ?? (c.protocol === "rdp" ? 3389 : 22)}`;

  return (
    <section className="details">
      <h2>
        <span className={`badge badge-${c.protocol}`}>{c.protocol}</span> {c.name}
      </h2>
      <div className="buttons">
        <button className="primary" onClick={onConnect}>
          {c.protocol === "web" ? "Open" : "Connect"}
        </button>
        {c.protocol === "web" && <button onClick={onOpenInBrowser}>Open in browser</button>}
        {c.protocol === "rdp" && <button onClick={onOpenExternal}>Open in RDP client</button>}
        <button onClick={() => onCopy("username")}>Copy username</button>
        <button onClick={() => onCopy("password")}>Copy password</button>
      </div>
      <dl>
        <dt>Target</dt>
        <dd>{target}</dd>
        <dt>Credentials</dt>
        <dd>{describeEffective(tree, entry)}</dd>
        {c.tags && c.tags.length > 0 && (
          <>
            <dt>Tags</dt>
            <dd>{c.tags.join(", ")}</dd>
          </>
        )}
        <dt>File</dt>
        <dd>
          <code>{entry.file}</code>
        </dd>
      </dl>
      {c.notes && <p className="notes">{c.notes}</p>}
      <div className="buttons secondary">
        <button onClick={onEdit}>Edit</button>
        <button onClick={onDuplicate}>Duplicate</button>
        <button className="danger" onClick={onDelete}>
          Delete
        </button>
      </div>
    </section>
  );
}

interface FolderProps {
  folder: Folder;
  onNewConnection: () => void;
  onNewFolder: () => void;
  onEdit: () => void;
  onDelete: () => void;
}

export function FolderDetails({ folder, onNewConnection, onNewFolder, onEdit, onDelete }: FolderProps) {
  const isRoot = folder.path === "";
  const count = (f: Folder): number => f.connections.length + f.folders.reduce((n, c) => n + count(c), 0);
  return (
    <section className="details">
      <h2>{isRoot ? `Workspace "${folder.name}"` : folder.name}</h2>
      <div className="buttons">
        <button className="primary" onClick={onNewConnection}>
          New connection here
        </button>
        <button onClick={onNewFolder}>New subfolder</button>
      </div>
      <dl>
        <dt>Connections</dt>
        <dd>{count(folder)}</dd>
        <dt>Default credentials</dt>
        <dd>{describeCredential(folder.settings.credential)}</dd>
      </dl>
      <div className="buttons secondary">
        <button onClick={onEdit}>{isRoot ? "Workspace settings" : "Edit folder"}</button>
        {!isRoot && (
          <button className="danger" onClick={onDelete}>
            Delete folder
          </button>
        )}
      </div>
    </section>
  );
}
