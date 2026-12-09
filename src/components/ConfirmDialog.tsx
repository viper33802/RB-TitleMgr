// In-app confirm dialog, the same in the desktop app and in a browser. `ask()` can be called from
// anywhere; <ConfirmHost/> (mounted once in App) shows one question at a time.
import { useEffect, useRef, useState } from "react";

export type AskOptions = {
  title?: string;
  /** "warning" marks the confirm button as a change that is hard to take back. */
  kind?: "info" | "warning";
  okLabel?: string;
  cancelLabel?: string;
};

type Pending = { message: string; opts: AskOptions; resolve: (ok: boolean) => void };

const queue: Pending[] = [];
let notify: (() => void) | null = null;

/** Asks the user; resolves true for the confirm button, false for Cancel / Escape. */
export function ask(message: string, opts: AskOptions = {}): Promise<boolean> {
  return new Promise((resolve) => {
    queue.push({ message, opts, resolve });
    notify?.();
  });
}

export function ConfirmHost() {
  const [, setTick] = useState(0);
  const okRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    notify = () => setTick((t) => t + 1);
    if (queue.length) notify();
    return () => {
      notify = null;
    };
  }, []);
  const cur = queue[0];
  useEffect(() => {
    okRef.current?.focus();
  }, [cur]);
  if (!cur) return null;

  const answer = (ok: boolean) => {
    queue.shift();
    cur.resolve(ok);
    setTick((t) => t + 1);
  };
  const { title, kind, okLabel = "OK", cancelLabel = "Cancel" } = cur.opts;
  return (
    <div className="confirm-backdrop" onMouseDown={(e) => e.target === e.currentTarget && answer(false)}>
      <div
        className="confirm-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-title"
        aria-describedby="confirm-message"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            answer(false);
          }
        }}
      >
        {title && (
          <h3 id="confirm-title" className={kind === "warning" ? "warning" : ""}>
            {title}
          </h3>
        )}
        <p id="confirm-message">{cur.message}</p>
        <div className="confirm-buttons">
          <button onClick={() => answer(false)}>{cancelLabel}</button>
          <button ref={okRef} className="primary" onClick={() => answer(true)}>
            {okLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
