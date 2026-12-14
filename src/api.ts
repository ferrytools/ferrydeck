import { invoke, Channel } from "@tauri-apps/api/core";
import type { Connection, Folder, FolderSettings, ImportSummary, PrepareInfo, VaultStatus } from "./types";

export type TermEvent = { kind: "data"; data: string } | { kind: "exit" };

export const api = {
  initialWorkspace: () => invoke<string | null>("initial_workspace"),
  loadWorkspace: (path: string) => invoke<Folder>("load_workspace", { path }),
  vaultStatus: (workspacePath: string) => invoke<VaultStatus>("vault_status", { workspacePath }),
  createVault: (workspacePath: string, masterPassword: string) =>
    invoke<void>("create_vault", { workspacePath, masterPassword }),
  unlockVault: (workspacePath: string, masterPassword: string) =>
    invoke<void>("unlock_vault", { workspacePath, masterPassword }),
  lockVault: () => invoke<void>("lock_vault"),
  importRdcman: (workspacePath: string, rdgPath: string) =>
    invoke<ImportSummary>("import_rdcman", { workspacePath, rdgPath }),

  saveConnection: (
    workspacePath: string,
    req: { folder: string; file?: string; connection: Connection; new_password?: string },
  ) => invoke<string>("save_connection", { workspacePath, req }),
  deleteConnection: (workspacePath: string, file: string) => invoke<void>("delete_connection", { workspacePath, file }),
  duplicateConnection: (workspacePath: string, file: string) =>
    invoke<string>("duplicate_connection", { workspacePath, file }),
  createFolder: (workspacePath: string, parent: string, name: string) =>
    invoke<string>("create_folder", { workspacePath, parent, name }),
  renameFolder: (workspacePath: string, folder: string, name: string) =>
    invoke<string>("rename_folder", { workspacePath, folder, name }),
  deleteFolder: (workspacePath: string, folder: string) => invoke<void>("delete_folder", { workspacePath, folder }),
  saveFolderSettings: (workspacePath: string, folder: string, settings: FolderSettings, newPassword?: string) =>
    invoke<void>("save_folder_settings", { workspacePath, folder, settings, newPassword }),

  prepareConnect: (workspacePath: string, file: string) =>
    invoke<PrepareInfo>("prepare_connect", { workspacePath, file }),
  openRdp: (workspacePath: string, file: string, username?: string, password?: string) =>
    invoke<string>("open_rdp", { workspacePath, file, username, password }),
  openWeb: (workspacePath: string, file: string, inApp: boolean) =>
    invoke<void>("open_web", { workspacePath, file, inApp }),
  copyCredential: (workspacePath: string, file: string, field: "username" | "password") =>
    invoke<void>("copy_credential", { workspacePath, file, field }),

  sshOpen: (
    workspacePath: string,
    file: string,
    cols: number,
    rows: number,
    onEvent: Channel<TermEvent>,
    username?: string,
    password?: string,
  ) => invoke<number>("ssh_open", { workspacePath, file, cols, rows, onEvent, username, password }),
  sshWrite: (id: number, data: string) => invoke<void>("ssh_write", { id, data }),
  sshResize: (id: number, cols: number, rows: number) => invoke<void>("ssh_resize", { id, cols, rows }),
  sshClose: (id: number) => invoke<void>("ssh_close", { id }),
};
