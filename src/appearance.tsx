import { getCurrentWebview } from "@tauri-apps/api/webview";
import { colorSchemeDarkBlue, colorSchemeLight, themeQuartz, type Theme } from "ag-grid-community";
import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { api, type Appearance } from "./api";

export const TEXT_SCALES = [1, 1.15, 1.3, 1.5];
const DEFAULT: Appearance = { theme: "system", textScale: 1.15 };

type Ctx = {
  appearance: Appearance;
  dark: boolean;
  gridTheme: Theme;
  set: (a: Partial<Appearance>) => void;
};
const AppearanceContext = createContext<Ctx | null>(null);

export const useAppearance = () => {
  const c = useContext(AppearanceContext);
  if (!c) throw new Error("useAppearance outside AppearanceProvider");
  return c;
};
/** AG Grid theme matching the app's light / dark colours. */
export const useGridTheme = () => useAppearance().gridTheme;

const media = typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;

export function AppearanceProvider({ children }: { children: React.ReactNode }) {
  // last look is cached locally so the window doesn't flash the wrong theme before settings load
  const [appearance, setAppearance] = useState<Appearance>(() => {
    try {
      return { ...DEFAULT, ...JSON.parse(localStorage.getItem("rbtm-appearance") ?? "{}") };
    } catch {
      return DEFAULT;
    }
  });
  const [systemDark, setSystemDark] = useState(!!media?.matches);

  useEffect(() => {
    api
      .getSettings()
      .then((s) => s.appearance && setAppearance({ ...DEFAULT, ...s.appearance }))
      .catch(console.error);
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    media?.addEventListener("change", onChange);
    return () => media?.removeEventListener("change", onChange);
  }, []);

  const dark = appearance.theme === "dark" || (appearance.theme === "system" && systemDark);

  useEffect(() => {
    try {
      localStorage.setItem("rbtm-appearance", JSON.stringify(appearance));
    } catch {
      /* storage unavailable */
    }
  }, [appearance]);
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);
  useEffect(() => {
    getCurrentWebview().setZoom(appearance.textScale).catch(console.error);
  }, [appearance.textScale]);

  const set = useCallback((a: Partial<Appearance>) => {
    setAppearance((cur) => {
      const next = { ...cur, ...a };
      api.appearanceSave(next).catch(console.error);
      return next;
    });
  }, []);

  // Ctrl/Cmd + / - / 0 change the text size
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      const i = TEXT_SCALES.indexOf(appearance.textScale);
      if (e.key === "=" || e.key === "+") set({ textScale: TEXT_SCALES[Math.min(TEXT_SCALES.length - 1, (i < 0 ? 1 : i) + 1)] });
      else if (e.key === "-") set({ textScale: TEXT_SCALES[Math.max(0, (i < 0 ? 1 : i) - 1)] });
      else if (e.key === "0") set({ textScale: DEFAULT.textScale });
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [appearance.textScale, set]);

  const gridTheme = useMemo(
    () =>
      themeQuartz.withPart(dark ? colorSchemeDarkBlue : colorSchemeLight).withParams(
        dark
          ? { accentColor: "#ff4d63", backgroundColor: "#1d2128", foregroundColor: "#e8eaee", headerBackgroundColor: "#23272f", borderColor: "#363c48", selectedRowBackgroundColor: "#3a1e25", fontSize: 14 }
          : { accentColor: "#c8102e", foregroundColor: "#1a1f2b", borderColor: "#d3d8df", selectedRowBackgroundColor: "#fdecef", fontSize: 14 },
      ),
    [dark],
  );

  return <AppearanceContext.Provider value={{ appearance, dark, gridTheme, set }}>{children}</AppearanceContext.Provider>;
}

/** Header button: switch light / dark (overrides "system"). */
export function ThemeToggle() {
  const { dark, set } = useAppearance();
  return (
    <button className="theme-toggle" onClick={() => set({ theme: dark ? "light" : "dark" })} title={dark ? "Switch to light mode" : "Switch to dark mode"}>
      {dark ? "☀ Light" : "☾ Dark"}
    </button>
  );
}

/** Settings section: theme and text size. */
export function AppearanceSettings() {
  const { appearance, set } = useAppearance();
  return (
    <div className="appearance">
      <div className="field">
        <label>Theme</label>
        <div className="seg">
          {(["system", "light", "dark"] as const).map((t) => (
            <button key={t} className={appearance.theme === t ? "on" : ""} onClick={() => set({ theme: t })}>
              {t === "system" ? "Match system" : t === "light" ? "Light" : "Dark"}
            </button>
          ))}
        </div>
      </div>
      <div className="field">
        <label>Text size</label>
        <div className="seg">
          {TEXT_SCALES.map((z) => (
            <button key={z} className={appearance.textScale === z ? "on" : ""} onClick={() => set({ textScale: z })}>
              {Math.round(z * 100)}%
            </button>
          ))}
        </div>
        <span className="muted">Ctrl / Cmd with + − 0</span>
      </div>
    </div>
  );
}
