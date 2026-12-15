import { useState } from "react";

interface Props {
  title: string;
  hint?: string;
  username?: string;
  askUsername: boolean;
  onSubmit: (username: string | undefined, password: string) => void;
  onCancel: () => void;
}

/** Modal asking for username and password before connecting. */
export function PasswordPrompt({ title, hint, username: initialUser, askUsername, onSubmit, onCancel }: Props) {
  const [username, setUsername] = useState(initialUser ?? "");
  const [password, setPassword] = useState("");
  return (
    <div className="modal-backdrop" onKeyDown={(e) => e.key === "Escape" && onCancel()}>
      <form
        className="modal"
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit(username || undefined, password);
        }}
      >
        <h3>{title}</h3>
        {hint && <p className="hint">{hint}</p>}
        {askUsername ? (
          <label>
            Username
            <input autoFocus value={username} onChange={(e) => setUsername(e.target.value)} />
          </label>
        ) : (
          initialUser && <p>User: {initialUser}</p>
        )}
        <label>
          Password
          <input type="password" autoFocus={!askUsername} value={password} onChange={(e) => setPassword(e.target.value)} />
        </label>
        <div className="buttons">
          <button type="submit" className="primary">
            Connect
          </button>
          <button type="button" onClick={onCancel}>
            Cancel
          </button>
        </div>
      </form>
    </div>
  );
}
