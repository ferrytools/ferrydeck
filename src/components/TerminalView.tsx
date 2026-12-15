import { useEffect, useRef } from "react";
import { Channel } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { api, type TermEvent } from "../api";

interface Props {
  workspacePath: string;
  file: string;
  username?: string;
  password?: string;
  active: boolean;
  onExit: () => void;
  onError: (message: string) => void;
}

function decode(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** An SSH session in an xterm.js terminal. */
export function TerminalView({ workspacePath, file, username, password, active, onExit, onError }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const fit = useRef<FitAddon>(undefined);
  const term = useRef<Terminal>(undefined);
  const session = useRef<number>(undefined);
  // Keep the latest callbacks without restarting the session.
  const callbacks = useRef({ onExit, onError });
  callbacks.current = { onExit, onError };

  useEffect(() => {
    const t = new Terminal({
      cursorBlink: true,
      fontFamily: 'Menlo, Consolas, "DejaVu Sans Mono", monospace',
      fontSize: 13,
      scrollback: 5000,
    });
    const f = new FitAddon();
    t.loadAddon(f);
    t.open(host.current!);
    f.fit();
    term.current = t;
    fit.current = f;

    let disposed = false;
    const channel = new Channel<TermEvent>();
    channel.onmessage = (ev) => {
      if (ev.kind === "data") t.write(decode(ev.data));
      else {
        t.write("\r\n\x1b[90m[connection closed]\x1b[0m\r\n");
        callbacks.current.onExit();
      }
    };
    api
      .sshOpen(workspacePath, file, t.cols, t.rows, channel, username, password)
      .then((id) => {
        if (disposed) api.sshClose(id);
        else session.current = id;
      })
      .catch((e) => {
        t.write(`\x1b[31m${String(e)}\x1b[0m\r\n`);
        callbacks.current.onError(String(e));
      });

    const input = t.onData((d) => session.current !== undefined && api.sshWrite(session.current, d));
    const resize = t.onResize(({ cols, rows }) => session.current !== undefined && api.sshResize(session.current, cols, rows));
    const observer = new ResizeObserver(() => {
      try {
        f.fit();
      } catch {
        /* hidden */
      }
    });
    observer.observe(host.current!);

    return () => {
      disposed = true;
      observer.disconnect();
      input.dispose();
      resize.dispose();
      if (session.current !== undefined) api.sshClose(session.current);
      t.dispose();
    };
    // The session lives as long as the tab; props are only read on start.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (active) {
      requestAnimationFrame(() => {
        fit.current?.fit();
        term.current?.focus();
      });
    }
  }, [active]);

  return <div className="terminal" ref={host} />;
}
