// Preference cache, debounced persistence, layout/grouping prefs, theme overrides,
// and appearance/typography storage.

import { batch, signal, Storage } from "nsh";
import type { ActionResult, AppPrefsJs } from "xcpc-workstation/native";
import { languagePref, normalizeLanguagePref, type LanguagePref } from "../i18n";
import { clampRatio, isLibraryGroupBy, type LibraryGroupBy } from "../logic";
import {
  appearanceMode,
  applyAppearancePrefs,
  applyThemeOverrides,
  DEFAULT_EDITOR_FONT_SIZE,
  DEFAULT_EDITOR_LIGATURES,
  DEFAULT_EDITOR_LINE_HEIGHT,
  editorFontSize,
  editorLigatures,
  editorLineHeight,
  editorSourceMode,
  normalizeThemePresetId,
  setAppearanceMode,
  setEditorFontSize,
  setEditorLigatures,
  setEditorLineHeight,
  setEditorSourceMode,
  type AppearanceMode,
  type AppearancePrefs,
  type ThemeOverridesInput,
  type ThemePresetId,
} from "../theme";
import { isPracticeGroupBy, type PracticeGroupBy } from "../training/practiceGroups";
import { preview } from "./bridge";

let prefs: AppPrefsJs = preview.loadPrefs();
let prefsDirty = false;
let prefsTimer: number | undefined;
let lastThemeOverrides: ThemeOverridesInput | null = null;

export function loadPrefs(): AppPrefsJs {
  return prefs;
}

/** Updates the in-memory `prefs` cache for fields already persisted by dedicated native setters. */
export function syncPrefsCache(patch: Partial<AppPrefsJs>) {
  prefs = { ...prefs, ...patch };
}

/** Flushes any pending debounced preferences write to disk immediately. */
export function flushPrefs() {
  if (prefsTimer !== undefined) {
    clearTimeout(prefsTimer);
    prefsTimer = undefined;
  }
  if (!prefsDirty) return;
  prefsDirty = false;
  preview.savePrefs(prefs);
}

export let splitRatio = clampRatio(prefs.splitRatio);
export const splitRatioSignal = signal(splitRatio);

/** Merges `patch` into the in-memory preferences immediately and debounces disk persistence
 *  so high-frequency gestures (splitter drags, view switches, drawer toggles) never block the UI thread. */
export function savePrefs(patch: Partial<AppPrefsJs>) {
  let changed = false;
  for (const key of Object.keys(patch) as (keyof AppPrefsJs)[]) {
    if (patch[key] !== prefs[key]) {
      changed = true;
      break;
    }
  }
  if (!changed) return;
  prefs = { ...prefs, ...patch };
  if (patch.splitRatio !== undefined) {
    const next = clampRatio(patch.splitRatio);
    if (Math.abs(next - splitRatio) > 0.002) {
      splitRatio = next;
      splitRatioSignal.set(splitRatio);
    }
  }
  prefsDirty = true;
  if (prefsTimer !== undefined) clearTimeout(prefsTimer);
  prefsTimer = setTimeout(() => {
    prefsTimer = undefined;
    if (!prefsDirty) return;
    prefsDirty = false;
    preview.savePrefs(prefs);
  }, 600);
}

export function updateLanguagePref(pref: LanguagePref): void {
  const next = normalizeLanguagePref(pref);
  languagePref.set(next);
  savePrefs({ language: next });
}

/** Views with a collapsible left `Sidebar` (Phase 8F-Refine G-3); each remembers its own state. */
export type SidebarView = "library" | "contests" | "snippets" | "trd" | "tools" | "wiki" | "notes" | "practice";

/** Persisted set of views whose sidebar is collapsed (default: all open). */
const collapsedSidebars = signal<ReadonlySet<string>>(new Set(prefs.collapsedSidebars ?? []));

export function sidebarOpen(view: SidebarView): boolean {
  return !collapsedSidebars().has(view);
}

export function setSidebarOpen(view: SidebarView, open: boolean) {
  const next = new Set(collapsedSidebars());
  if (open) next.delete(view);
  else next.add(view);
  collapsedSidebars.set(next);
  savePrefs({ collapsedSidebars: [...next].sort() });
}

export function toggleSidebar(view: SidebarView) {
  setSidebarOpen(view, !sidebarOpen(view));
}

/** Persisted library dynamic grouping mode (default "none"). */
export const libraryGroupBy = signal<LibraryGroupBy>(
  isLibraryGroupBy(prefs.libraryGroupBy) ? prefs.libraryGroupBy : "none",
);

export function setLibraryGroupBy(mode: LibraryGroupBy) {
  libraryGroupBy.set(mode);
  savePrefs({ libraryGroupBy: mode });
}

/** 做题 → 题目「分组方式」(Phase 11C 第六轮): `none` (by latest activity) unless picked. */
export const practiceGroupBy = signal<PracticeGroupBy>(
  isPracticeGroupBy(prefs.practiceGroupBy) ? prefs.practiceGroupBy : "none",
);

export function setPracticeGroupBy(mode: PracticeGroupBy) {
  practiceGroupBy.set(mode);
  savePrefs({ practiceGroupBy: mode });
}

/** Drops pending debounced writes and reloads prefs + prefs-owned signals from native storage. */
export function reloadPrefsFromNative(): AppPrefsJs | undefined {
  if (prefsTimer !== undefined) {
    clearTimeout(prefsTimer);
    prefsTimer = undefined;
  }
  prefsDirty = false;
  try {
    const nextPrefs = preview.loadPrefs();
    prefs = nextPrefs;
    batch(() => {
      languagePref.set(normalizeLanguagePref(nextPrefs.language));
      libraryGroupBy.set(isLibraryGroupBy(nextPrefs.libraryGroupBy) ? nextPrefs.libraryGroupBy : "none");
      practiceGroupBy.set(isPracticeGroupBy(nextPrefs.practiceGroupBy) ? nextPrefs.practiceGroupBy : "none");
    });
    return nextPrefs;
  } catch {
    // Ignore in headless tests without a native prefs store.
    return undefined;
  }
}

// ── Theme overrides ──────────────────────────────────────────────────────────

/** Reloads and applies global `<dataDir>/theme.toml` overrides. */
export function reloadThemeOverrides() {
  try {
    const loaded = preview.loadThemeOverrides();
    lastThemeOverrides = loaded;
    applyThemeOverrides(loaded);
  } catch {
    // Headless test environments without theme file stay on default palette.
  }
}

/** Optimistically switches the active theme preset and persists it to `<dataDir>/theme.toml`. */
export function selectThemePreset(id: ThemePresetId): ActionResult {
  const normalized = normalizeThemePresetId(id);
  const optimistic: ThemeOverridesInput = {
    ...(lastThemeOverrides ?? { lightColors: [], darkColors: [] }),
    preset: normalized,
  };
  applyThemeOverrides(optimistic);

  const setter = (preview as { setThemePreset?: (preset: string) => ActionResult }).setThemePreset;
  if (typeof setter !== "function") {
    lastThemeOverrides = optimistic;
    return { ok: true };
  }
  try {
    const res = setter.call(preview, normalized);
    if (!res.ok) {
      reloadThemeOverrides();
      return res;
    }
    lastThemeOverrides = optimistic;
    return res;
  } catch (err) {
    reloadThemeOverrides();
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

// ── Appearance & editor typography persistence ───────────────────────────────

const APPEARANCE_STORAGE_KEY = "xcpc.appearance.v1";

/** Restores persisted appearance mode and editor typography from NSH Storage. */
export async function hydrateAppearancePrefs(): Promise<void> {
  try {
    const raw = await Storage.getItem(APPEARANCE_STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as AppearancePrefs;
    if (parsed && typeof parsed === "object") {
      applyAppearancePrefs(parsed);
    }
  } catch {
    // Ignore corrupt payloads or headless environments without Storage.
  }
}

/** Persists the current appearance mode and editor typography into NSH Storage. */
function persistAppearancePrefs(): void {
  const payload: AppearancePrefs = {
    appearance: appearanceMode(),
    editorFontSize: editorFontSize(),
    editorLineHeight: editorLineHeight(),
    editorLigatures: editorLigatures(),
    editorSourceMode: editorSourceMode(),
  };
  try {
    void Storage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(payload)).catch(() => {});
  } catch {
    // Headless test environments may not expose Storage.
  }
}

export function updateAppearanceMode(mode: AppearanceMode): void {
  setAppearanceMode(mode);
  persistAppearancePrefs();
}

export function updateEditorFontSize(size: number): void {
  setEditorFontSize(size);
  persistAppearancePrefs();
}

export function updateEditorLineHeight(lineHeight: number): void {
  setEditorLineHeight(lineHeight);
  persistAppearancePrefs();
}

export function updateEditorLigatures(enabled: boolean): void {
  setEditorLigatures(enabled);
  persistAppearancePrefs();
}

export function updateEditorSourceMode(enabled: boolean): void {
  setEditorSourceMode(enabled);
  persistAppearancePrefs();
}

export function resetEditorTypography(): void {
  batch(() => {
    setEditorFontSize(DEFAULT_EDITOR_FONT_SIZE);
    setEditorLineHeight(DEFAULT_EDITOR_LINE_HEIGHT);
    setEditorLigatures(DEFAULT_EDITOR_LIGATURES);
  });
  persistAppearancePrefs();
}
