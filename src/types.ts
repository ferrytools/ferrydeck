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

export type Endpoint =
  | { protocol: "rdp"; host: string; port?: number }
  | { protocol: "ssh"; host: string; port?: number }
  | { protocol: "web"; url: string };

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

export interface Folder {
  name: string;
  path: string;
  settings: { credential?: Credential };
  folders: Folder[];
  connections: Entry[];
}

export interface ImportSummary {
  connections: number;
  passwords_imported: number;
  passwords_failed: number;
  warnings: string[];
}
