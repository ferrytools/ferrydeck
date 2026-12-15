// Mirrors the serialized types of `ferrydeck-core` (see crates/ferrydeck-core/src/model.rs).

export type Credential =
  | { source: "inherit" }
  | { source: "none" }
  | { source: "prompt"; username?: string }
  | { source: "stored"; username?: string; password: string }
  | { source: "current-user" }
  | { source: "ssh-agent"; username?: string }
  | { source: "keychain"; entry: string; username?: string }
  | { source: "bitwarden"; item: string }
  | { source: "keepassxc"; entry: string };

export type CredentialSource = Credential["source"];

export type Endpoint =
  | { protocol: "rdp"; host: string; port?: number }
  | { protocol: "ssh"; host: string; port?: number }
  | { protocol: "web"; url: string };

export type Protocol = Endpoint["protocol"];

export type Connection = Endpoint & {
  id: string;
  name: string;
  credential?: Credential;
  tags?: string[];
  notes?: string;
};

export interface Entry {
  file: string;
  connection: Connection;
}

export interface FolderSettings {
  credential?: Credential;
}

export interface Folder {
  name: string;
  path: string;
  settings: FolderSettings;
  folders: Folder[];
  connections: Entry[];
}

export interface ImportSummary {
  connections: number;
  passwords_imported: number;
  passwords_failed: number;
  warnings: string[];
}

export interface PrepareInfo {
  protocol: Protocol;
  username?: string;
  needs_password: boolean;
  needs_username: boolean;
  source: string;
  has_password: boolean;
  current_user: boolean;
}

export type VaultStatus = "none" | "locked" | "unlocked";

export function parentOf(path: string): string {
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i < 0 ? "" : path.slice(0, i);
}

export function findFolder(root: Folder, path: string): Folder | undefined {
  if (root.path === path) return root;
  for (const f of root.folders) {
    const hit = findFolder(f, path);
    if (hit) return hit;
  }
  return undefined;
}

export function allFolders(root: Folder): Folder[] {
  return [root, ...root.folders.flatMap(allFolders)];
}

export function findEntry(root: Folder, file: string): Entry | undefined {
  return root.connections.find((e) => e.file === file) ?? root.folders.map((f) => findEntry(f, file)).find(Boolean);
}

/** The folder whose credentials a connection in `file` inherits, if any. */
export function inheritedCredential(root: Folder, file: string): { folder: Folder; credential: Credential } | undefined {
  let path = parentOf(file);
  for (;;) {
    const folder = findFolder(root, path);
    const credential = folder?.settings.credential;
    if (folder && credential && credential.source !== "inherit") return { folder, credential };
    if (path === "") return undefined;
    path = parentOf(path);
  }
}
