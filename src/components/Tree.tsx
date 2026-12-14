import { useState } from "react";
import type { Entry, Folder } from "../types";

interface TreeProps {
  folder: Folder;
  selectedId?: string;
  onSelect: (entry: Entry) => void;
  filter: string;
}

function matches(entry: Entry, filter: string): boolean {
  if (!filter) return true;
  const c = entry.connection;
  const haystack = [c.name, "host" in c ? c.host : c.url, ...(c.tags ?? [])].join(" ").toLowerCase();
  return haystack.includes(filter.toLowerCase());
}

function hasMatch(folder: Folder, filter: string): boolean {
  return folder.connections.some((e) => matches(e, filter)) || folder.folders.some((f) => hasMatch(f, filter));
}

export function Tree({ folder, selectedId, onSelect, filter }: TreeProps) {
  return (
    <ul className="tree" role="tree">
      <FolderNode folder={folder} selectedId={selectedId} onSelect={onSelect} filter={filter} isRoot />
    </ul>
  );
}

function FolderNode({ folder, selectedId, onSelect, filter, isRoot = false }: TreeProps & { isRoot?: boolean }) {
  const [open, setOpen] = useState(true);
  if (filter && !hasMatch(folder, filter)) return null;
  const expanded = open || !!filter;

  const children = (
    <>
      {folder.folders.map((f) => (
        <FolderNode key={f.path} folder={f} selectedId={selectedId} onSelect={onSelect} filter={filter} />
      ))}
      {folder.connections
        .filter((e) => matches(e, filter))
        .map((e) => (
          <li
            key={e.connection.id}
            role="treeitem"
            aria-selected={e.connection.id === selectedId}
            className={`connection ${e.connection.id === selectedId ? "selected" : ""}`}
            onClick={() => onSelect(e)}
          >
            <span className={`badge badge-${e.connection.protocol}`}>{e.connection.protocol}</span>
            {e.connection.name}
          </li>
        ))}
    </>
  );

  if (isRoot) return children;

  return (
    <li role="treeitem" aria-expanded={expanded} className="folder">
      <button className="folder-toggle" onClick={() => setOpen(!open)}>
        {expanded ? "▾" : "▸"} {folder.name}
      </button>
      {expanded && <ul role="group">{children}</ul>}
    </li>
  );
}
