import { useState } from "react";
import type { Settings } from "../settings";

interface Props {
  settings: Settings;
  onSave: (s: Settings) => void;
  onCancel: () => void;
}

export function SettingsDialog({ settings, onSave, onCancel }: Props) {
  const [s, setS] = useState(settings);
  return (
    <div className="modal-backdrop" onKeyDown={(e) => e.key === "Escape" && onCancel()}>
      <form
        className="modal"
        onSubmit={(e) => {
          e.preventDefault();
          onSave(s);
        }}
      >
        <h3>Settings</h3>
        <label className="check">
          <input type="checkbox" checked={s.rdpInTab} onChange={(e) => setS({ ...s, rdpInTab: e.target.checked })} />
          Open RDP connections in a FerryDeck tab
        </label>
        <p className="hint">
          Otherwise FerryDeck starts the system's RDP client (Remote Desktop Connection, Windows App or FreeRDP).
        </p>
        <label className="check">
          <input
            type="checkbox"
            checked={s.rdpIgnoreCertificates}
            onChange={(e) => setS({ ...s, rdpIgnoreCertificates: e.target.checked })}
          />
          Ignore RDP certificate warnings
        </label>
        <p className="hint">
          Without this, FerryDeck remembers each server's certificate on the first connection and only stops when it
          changes later. With it, FerryDeck never checks certificates.
        </p>
        <div className="buttons">
          <button type="submit" className="primary">
            Save
          </button>
          <button type="button" onClick={onCancel}>
            Cancel
          </button>
        </div>
      </form>
    </div>
  );
}
