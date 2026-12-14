import { useState } from "react";
import type { Entry, Folder } from "../types";

export type Selection = { kind: "connection"; file: string } | { kind: "folder"; path: string };

interface TreeProps {
  folder: Folder;
  selection?: Selection;
  onSelect: (s: Selection) => void;
  onOpen: (entry: Entry) => void;
  filter: string;
}

function matches(entry: Entry, filter: string): boolean {
  if (!filter) return true;
  const c = entry.connection;
  const haystack = [c.name, "host" in c ? c.host : c.url, ...(c.tags ?? []), c.notes ?? ""].join(" ").toLowerCase();
  return filter
    .toLowerCase()
    .split(/\s+/)
    .every((word) => haystack.includes(word));
}

function hasMatch(folder: Folder, filter: string): boolean {
  return folder.connections.some((e) => matches(e, filter)) || folder.folders.some((f) => hasMatch(f, filter));
}

export function Tree(props: TreeProps) {
  const { folder, selection, onSelect } = props;
  const rootSelected = selection?.kind === "folder" && selection.path === "";
  return (
    <ul className="tree" role="tree">
      <li role="treeitem" aria-selected={rootSelected} className="folder">
        <button className={`folder-toggle root ${rootSelected ? "selected" : ""}`} onClick={() => onSelect({ kind: "folder", path: "" })}>
          {folder.name}
        </button>
        <ul role="group">
          <Children {...props} />
        </ul>
      </li>
    </ul>
  );
}

function Children({ folder, selection, onSelect, onOpen, filter }: TreeProps) {
  return (
    <>
      {folder.folders.map((f) => (
        <FolderNode key={f.path} folder={f} selection={selection} onSelect={onSelect} onOpen={onOpen} filter={filter} />
      ))}
      {folder.connections
        .filter((e) => matches(e, filter))
        .map((e) => {
          const selected = selection?.kind === "connection" && selection.file === e.file;
          return (
            <li
              key={e.file}
              role="treeitem"
              aria-selected={selected}
              className={`connection ${selected ? "selected" : ""}`}
              title={"host" in e.connection ? e.connection.host : e.connection.url}
              onClick={() => onSelect({ kind: "connection", file: e.file })}
              onDoubleClick={() => onOpen(e)}
            >
              <span className={`badge badge-${e.connection.protocol}`}>{e.connection.protocol}</span>
              <span className="label">{e.connection.name}</span>
            </li>
          );
        })}
    </>
  );
}

function FolderNode(props: TreeProps) {
  const { folder, selection, onSelect, filter } = props;
  const [open, setOpen] = useState(true);
  if (filter && !hasMatch(folder, filter)) return null;
  const expanded = open || !!filter;
  const selected = selection?.kind === "folder" && selection.path === folder.path;

  return (
    <li role="treeitem" aria-expanded={expanded} aria-selected={selected} className="folder">
      <button
        className={`folder-toggle ${selected ? "selected" : ""}`}
        onClick={() => onSelect({ kind: "folder", path: folder.path })}
        onDoubleClick={() => setOpen(!open)}
      >
        <span
          className="caret"
          onClick={(e) => {
            e.stopPropagation();
            setOpen(!open);
          }}
        >
          {expanded ? "▾" : "▸"}
        </span>
        {folder.name}
      </button>
      {expanded && (
        <ul role="group">
          <Children {...props} />
        </ul>
      )}
    </li>
  );
}
