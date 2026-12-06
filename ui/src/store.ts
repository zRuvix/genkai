// Bridge to the Rust host: it calls window.genkai.load(data) / .error(msg);
// the page asks for data with window.ipc.postMessage("ready" | "refresh").
import { useSyncExternalStore } from "react";
import type { DashboardData } from "./data";

declare global {
  interface Window {
    __GENKAI_DATA__?: DashboardData | null;
    ipc?: { postMessage(message: string): void };
    genkai?: { load(data: DashboardData): void; error(message: string): void; frame?(f: { maximized: boolean }): void; exported(result: ExportResult): void };
    __GENKAI_HOST__?: HostInfo;
  }
}

/** Set by the desktop window; absent in a browser snapshot. */
export interface HostInfo { frameless: boolean; glass: boolean; platform: string; settings?: Settings }
export const hostInfo: HostInfo | null = window.__GENKAI_HOST__ ?? null;
export type Theme = "glass" | "solid";

/** Panel settings. The desktop app saves them to a file; a browser snapshot uses local storage. */
export interface Settings {
  theme: Theme;
  /** Opacity of the dark tint over the blurred desktop, 0–100. */
  opacity: number;
  grain: boolean;
}
export const DEFAULT_SETTINGS: Settings = { theme: "glass", opacity: 78, grain: true };

const SETTINGS_KEY = "genkai.settings";
function initialSettings(): Settings {
  if (hostInfo?.settings) return { ...DEFAULT_SETTINGS, ...hostInfo.settings };
  try {
    const saved = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "null");
    if (saved && typeof saved === "object") return { ...DEFAULT_SETTINGS, ...saved };
  } catch { /* storage may be unavailable */ }
  return DEFAULT_SETTINGS;
}
function applySettings(s: Settings) {
  const root = document.documentElement;
  root.dataset.theme = s.theme;
  root.dataset.host = hostInfo?.glass ? "glass" : "browser";
  root.dataset.grain = s.grain ? "on" : "off";
  root.style.setProperty("--tint", String(Math.min(100, Math.max(0, s.opacity)) / 100));
}

export interface HostState {
  data: DashboardData | null;
  error: string | null;
  loading: boolean;
  /** Bumps on every successful load, so the refresh button can show "done". */
  loads: number;
  settings: Settings;
  maximized: boolean;
  exporting: boolean;
  exportResult: ExportResult | null;
}

export type ExportResult = { path: string } | { error: string };

let state: HostState = {
  data: window.__GENKAI_DATA__ ?? null,
  error: null,
  loading: !window.__GENKAI_DATA__,
  loads: 0,
  settings: initialSettings(),
  maximized: false,
  exporting: false,
  exportResult: null,
};
applySettings(state.settings);
const listeners = new Set<() => void>();
const set = (patch: Partial<HostState>) => {
  state = { ...state, ...patch };
  listeners.forEach((l) => l());
};

window.genkai = {
  load: (data) => set({ data, error: null, loading: false, loads: state.loads + 1 }),
  error: (message) => set({ error: message, loading: false }),
  frame: (f) => set({ maximized: f.maximized }),
  exported: (result) => set({ exporting: false, exportResult: result }),
};

let saveTimer: ReturnType<typeof setTimeout> | undefined;
export function updateSettings(patch: Partial<Settings>) {
  const settings = { ...state.settings, ...patch };
  applySettings(settings);
  set({ settings });
  // Sliders fire continuously; save and re-apply the OS backdrop once they settle.
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    if (window.ipc) window.ipc.postMessage(`settings:${JSON.stringify(settings)}`);
    else try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings)); } catch { /* ignore */ }
  }, 150);
}

export function windowCommand(command: "drag" | "minimize" | "maximize" | "close") {
  window.ipc?.postMessage(command);
}

export const canRefresh = () => !!window.ipc;

export function saveExport(json: string) {
  if (!window.ipc || state.exporting) return;
  set({ exporting: true, exportResult: null });
  try {
    window.ipc.postMessage(`export:${json}`);
  } catch (error) {
    set({ exporting: false, exportResult: { error: String(error) } });
  }
}

export function requestData(kind: "ready" | "refresh") {
  if (!window.ipc) {
    if (!state.data) set({ loading: false, error: "No data. Open this panel with `genkai app`." });
    return;
  }
  set({ loading: true });
  window.ipc.postMessage(kind);
}

export function useHost(): HostState {
  return useSyncExternalStore(
    (l) => { listeners.add(l); return () => listeners.delete(l); },
    () => state,
  );
}
