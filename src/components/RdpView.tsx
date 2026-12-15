import { useEffect, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { api, type RdpEvent, type RdpInput } from "../api";

interface Props {
  workspacePath: string;
  file: string;
  username?: string;
  password?: string;
  ignoreCertificates: boolean;
  active: boolean;
  onExit: () => void;
  onError: (message: string) => void;
  onOpenExternal: () => void;
  onReconnect: () => void;
}

type Status =
  | { state: "connecting" | "connected" | "reconnecting" }
  | { state: "closed"; reason: string; certificateChanged?: boolean };

/** Binary channel messages arrive as ArrayBuffer, typed array or plain array depending on size and platform. */
function asBytes(msg: unknown): Uint8Array | undefined {
  if (msg instanceof Uint8Array) return msg;
  if (msg instanceof ArrayBuffer) return new Uint8Array(msg);
  if (ArrayBuffer.isView(msg)) return new Uint8Array(msg.buffer, msg.byteOffset, msg.byteLength);
  if (msg && typeof msg === "object" && "byteLength" in msg) return new Uint8Array(msg as ArrayBuffer);
  if (Array.isArray(msg)) return Uint8Array.from(msg as number[]);
  return undefined;
}

/** Build a CSS cursor from an RDP pointer bitmap (RGBA). */
function cursorFromPointer(p: Extract<RdpEvent, { kind: "pointer" }>): string {
  if (p.width === 0 || p.height === 0) return "none";
  const bytes = Uint8ClampedArray.from(atob(p.data), (c) => c.charCodeAt(0));
  if (bytes.length !== p.width * p.height * 4) return "default";
  const canvas = document.createElement("canvas");
  canvas.width = p.width;
  canvas.height = p.height;
  canvas.getContext("2d")!.putImageData(new ImageData(bytes, p.width, p.height), 0, 0);
  return `url(${canvas.toDataURL()}) ${p.hotspot_x} ${p.hotspot_y}, default`;
}

/** An RDP session drawn into a canvas inside a FerryDeck tab. */
export function RdpView(props: Props) {
  const { workspacePath, file, username, password, ignoreCertificates, active } = props;
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const session = useRef<number>(undefined);
  const [status, setStatus] = useState<Status>({ state: "connecting" });
  const [scale, setScale] = useState(1);
  const [cursor, setCursor] = useState("default");
  const callbacks = useRef(props);
  callbacks.current = props;

  // Queue input and send it once per animation frame.
  const queue = useRef<RdpInput[]>([]);
  const flushScheduled = useRef(false);
  function send(ev: RdpInput) {
    const q = queue.current;
    // Only the last mouse position of a frame matters.
    if (ev.type === "move" && q.length > 0 && q[q.length - 1].type === "move") q[q.length - 1] = ev;
    else q.push(ev);
    if (!flushScheduled.current) {
      flushScheduled.current = true;
      requestAnimationFrame(() => {
        flushScheduled.current = false;
        const events = queue.current;
        queue.current = [];
        if (session.current !== undefined && events.length > 0) api.rdpInput(session.current, events).catch(() => {});
      });
    }
  }

  function fitCanvas() {
    const c = canvas.current;
    const b = box.current;
    if (!c || !b || c.width === 0) return;
    setScale(Math.min(1, b.clientWidth / c.width, b.clientHeight / c.height));
  }

  useEffect(() => {
    const c = canvas.current!;
    const ctx = c.getContext("2d", { alpha: false })!;
    let disposed = false;

    const channel = new Channel<unknown>();
    channel.onmessage = (msg) => {
      const bytes = asBytes(msg);
      if (bytes) {
        const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
        if (view.getUint8(0) !== 0x46) return;
        const x = view.getUint16(1, true);
        const y = view.getUint16(3, true);
        const w = view.getUint16(5, true);
        const h = view.getUint16(7, true);
        if (w === 0 || h === 0) return;
        if (bytes.byteLength < 9 + w * h * 4) return;
        const pixels = new Uint8ClampedArray(bytes.buffer as ArrayBuffer, bytes.byteOffset + 9, w * h * 4);
        ctx.putImageData(new ImageData(pixels, w, h), x, y);
        return;
      }
      const ev = msg as RdpEvent;
      switch (ev.kind) {
        case "connected":
          setStatus({ state: "connected" });
          break;
        case "size":
          if (c.width !== ev.width || c.height !== ev.height) {
            c.width = ev.width;
            c.height = ev.height;
            fitCanvas();
          }
          break;
        case "pointer":
          setCursor(cursorFromPointer(ev));
          break;
        case "pointerdefault":
          setCursor("default");
          break;
        case "pointerhidden":
          setCursor("none");
          break;
        case "reconnecting":
          setStatus({ state: "reconnecting" });
          break;
        case "error":
          callbacks.current.onError(ev.message);
          break;
        case "closed":
          setStatus({ state: "closed", reason: ev.reason, certificateChanged: ev.certificate_changed });
          session.current = undefined;
          callbacks.current.onExit();
          break;
      }
    };

    const b = box.current!;
    const width = Math.max(640, Math.floor(b.clientWidth));
    const height = Math.max(480, Math.floor(b.clientHeight));
    api
      .rdpOpen(workspacePath, file, width, height, ignoreCertificates, channel, username, password)
      .then((id) => {
        if (disposed) api.rdpClose(id);
        else session.current = id;
      })
      .catch((e) => {
        setStatus({ state: "closed", reason: String(e) });
        callbacks.current.onError(String(e));
        callbacks.current.onExit();
      });

    // Ask the server for a new desktop size when the tab size settles.
    let timer: number | undefined;
    const observer = new ResizeObserver(() => {
      fitCanvas();
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        if (session.current === undefined || b.clientWidth < 200 || b.clientHeight < 200) return;
        if (Math.abs(b.clientWidth - c.width) < 8 && Math.abs(b.clientHeight - c.height) < 8) return;
        api.rdpResize(session.current, b.clientWidth, b.clientHeight).catch(() => {});
      }, 600);
    });
    observer.observe(b);

    return () => {
      disposed = true;
      observer.disconnect();
      window.clearTimeout(timer);
      if (session.current !== undefined) api.rdpClose(session.current);
    };
    // The session lives as long as the tab; props are only read on start.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (active) requestAnimationFrame(() => canvas.current?.focus());
    else send({ type: "release_all" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  function position(e: React.MouseEvent | React.WheelEvent) {
    const c = canvas.current!;
    const rect = c.getBoundingClientRect();
    const x = Math.round(((e.clientX - rect.left) / rect.width) * c.width);
    const y = Math.round(((e.clientY - rect.top) / rect.height) * c.height);
    return {
      x: Math.max(0, Math.min(c.width - 1, x)),
      y: Math.max(0, Math.min(c.height - 1, y)),
    };
  }

  const closed = status.state === "closed";
  return (
    <div className="rdp">
      <div className="rdp-toolbar">
        <span className={`rdp-status ${status.state}`}>
          {status.state === "connecting" && "Connecting…"}
          {status.state === "connected" && "Connected"}
          {status.state === "reconnecting" && "Reconnecting…"}
          {status.state === "closed" && status.reason}
        </span>
        <span className="grow" />
        {status.state === "closed" && status.certificateChanged && (
          <button
            onClick={() =>
              api
                .rdpForgetCertificate(workspacePath, file)
                .then(() => callbacks.current.onReconnect())
                .catch((e) => callbacks.current.onError(String(e)))
            }
          >
            Trust new certificate
          </button>
        )}
        {status.state === "closed" && <button onClick={() => callbacks.current.onReconnect()}>Reconnect</button>}
        <button disabled={closed} onClick={() => send({ type: "ctrl_alt_del" })} title="Send Ctrl+Alt+Del">
          Ctrl+Alt+Del
        </button>
        <button onClick={props.onOpenExternal} title="Open this connection in the system's RDP client">
          Open in RDP client
        </button>
      </div>
      <div className="rdp-screen" ref={box}>
        <canvas
          ref={canvas}
          tabIndex={0}
          width={0}
          height={0}
          style={{
            cursor,
            width: canvas.current ? canvas.current.width * scale : undefined,
            height: canvas.current ? canvas.current.height * scale : undefined,
          }}
          onContextMenu={(e) => e.preventDefault()}
          onMouseMove={(e) => send({ type: "move", ...position(e) })}
          onMouseDown={(e) => {
            canvas.current?.focus();
            send({ type: "move", ...position(e) });
            send({ type: "button", button: e.button, down: true });
            e.preventDefault();
          }}
          onMouseUp={(e) => {
            send({ type: "move", ...position(e) });
            send({ type: "button", button: e.button, down: false });
            e.preventDefault();
          }}
          onWheel={(e) => {
            const vertical = Math.abs(e.deltaY) >= Math.abs(e.deltaX);
            const delta = vertical ? -e.deltaY : e.deltaX;
            if (delta === 0) return;
            // One notch is 120 units in RDP.
            const units = Math.max(-255, Math.min(255, Math.round(delta * (e.deltaMode === 1 ? 40 : 1.2))));
            send({ type: "wheel", vertical, delta: units });
          }}
          onKeyDown={(e) => {
            e.preventDefault();
            send({ type: "key", code: e.code, down: true });
          }}
          onKeyUp={(e) => {
            e.preventDefault();
            send({ type: "key", code: e.code, down: false });
          }}
          onBlur={() => send({ type: "release_all" })}
        />
      </div>
    </div>
  );
}
