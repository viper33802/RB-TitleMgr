// Everything that differs between the desktop app (Tauri) and a browser (a host serving
// titlemgr-http, e.g. the kiosk web UI). This and nothing else in src/ imports @tauri-apps.
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";

/** Running inside the desktop app's window. */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** What the host lets the UI offer (core `Capabilities`). */
export type Capabilities = {
  nativePickers: boolean;
  opener: boolean;
  dataFiles: boolean;
  exportFolder: boolean;
};

declare global {
  interface Window {
    /** Set by a host page to override where the API lives (default: `v1/` next to the page). */
    TITLEMGR_API_BASE?: string;
  }
}

/** Base URL of the HTTP API: `v1/` relative to the page (`/titlemgr/` -> `/titlemgr/v1/`). */
export function apiBase(): string {
  const base = window.TITLEMGR_API_BASE ?? "v1/";
  return new URL(base.endsWith("/") ? base : base + "/", document.baseURI).href;
}

/** Runs a core command. Errors reject with the core's message (a string), in both builds. */
export async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (inTauri) return invoke<T>("titlemgr", { cmd, args });
  let r: Response;
  try {
    r = await fetch(apiBase() + cmd, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(args) });
  } catch (e) {
    throw `Cannot reach TitleManager on the server (${e})`;
  }
  const body = await r.text();
  let v: unknown;
  try {
    v = body ? JSON.parse(body) : null;
  } catch {
    throw r.ok ? `${cmd}: the server sent something that is not JSON` : `${cmd}: HTTP ${r.status} ${body.slice(0, 200)}`;
  }
  if (!r.ok) throw typeof v === "string" ? v : `${cmd}: HTTP ${r.status}`;
  return v as T;
}

const DESKTOP: Capabilities = { nativePickers: true, opener: true, dataFiles: true, exportFolder: true };
const WEB: Capabilities = { nativePickers: false, opener: false, dataFiles: false, exportFolder: false };
let caps: Promise<Capabilities> | null = null;

/** The host's capabilities (asked once). */
export function capabilities(): Promise<Capabilities> {
  caps ??= call<Capabilities>("capabilities").catch(() => (inTauri ? DESKTOP : WEB));
  return caps;
}

/** Capabilities for rendering; a best guess for the build until the host has answered. */
export function useCapabilities(): Capabilities {
  const [c, setC] = useState<Capabilities>(inTauri ? DESKTOP : WEB);
  useEffect(() => {
    let live = true;
    capabilities().then((v) => live && setC(v));
    return () => {
      live = false;
    };
  }, []);
  return c;
}

/** Text size: webview zoom in the desktop app, CSS zoom of the page in a browser. */
export function setTextScale(scale: number) {
  if (inTauri) getCurrentWebview().setZoom(scale).catch(console.error);
  else document.documentElement.style.setProperty("zoom", String(scale));
}

/** Native file / folder dialog (desktop only; check `nativePickers`). Resolves to the path or null. */
export async function pickPath(opts: { title: string; directory?: boolean; filters?: { name: string; extensions: string[] }[] }): Promise<string | null> {
  if (!inTauri) return null;
  const p = await open({ title: opts.title, multiple: false, directory: !!opts.directory, filters: opts.filters });
  return typeof p === "string" ? p : null;
}

/** Downloads the current label sheet as a PDF (hosts without an export folder). */
export async function downloadSheetPdf(): Promise<void> {
  const r = await fetch(apiBase() + "sheet.pdf");
  if (!r.ok) {
    const t = await r.text();
    let msg = `HTTP ${r.status}`;
    try {
      const v = JSON.parse(t);
      if (typeof v === "string") msg = v;
    } catch {
      /* not JSON */
    }
    throw msg;
  }
  const name = /filename="([^"]+)"/.exec(r.headers.get("Content-Disposition") ?? "")?.[1] ?? "Barcodes.pdf";
  const url = URL.createObjectURL(await r.blob());
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
