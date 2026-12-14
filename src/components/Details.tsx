import type { Credential, Entry } from "../types";

function describeCredential(c?: Credential): string {
  switch (c?.source ?? "inherit") {
    case "inherit":
      return "Inherited from folder";
    case "none":
      return "None";
    case "prompt":
      return c && "username" in c && c.username ? `Ask on connect (${c.username})` : "Ask on connect";
    case "stored":
      return c && "username" in c && c.username ? `Stored in workspace (${c.username})` : "Stored in workspace";
    case "current-user":
      return "Current Windows / OS login";
    case "ssh-agent":
      return "SSH agent";
    case "keychain":
      return `OS keychain${c && "username" in c && c.username ? ` (${c.username})` : ""}`;
    case "bitwarden":
      return `Bitwarden: ${(c as { item: string }).item}`;
    case "keepassxc":
      return `KeePassXC: ${(c as { entry: string }).entry}`;
  }
}

export function Details({ entry }: { entry: Entry }) {
  const c = entry.connection;
  const target =
    c.protocol === "web" ? c.url : `${c.host}:${c.port ?? (c.protocol === "rdp" ? 3389 : 22)}`;

  return (
    <section className="details">
      <h2>{c.name}</h2>
      <dl>
        <dt>Protocol</dt>
        <dd>{c.protocol.toUpperCase()}</dd>
        <dt>Target</dt>
        <dd>{target}</dd>
        <dt>Credentials</dt>
        <dd>{describeCredential(c.credential)}</dd>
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
      <button disabled title="Embedded sessions are the next milestone">
        Connect (coming in 0.1)
      </button>
    </section>
  );
}
