// Phase 11E: one difficulty picker for every list — 5 checkable levels, then 「清除难度」.

import { t } from "./i18n";
import { asDifficulty, DIFFICULTY_LEVELS, difficultyLabel, type DifficultyLevel } from "./logic";
import type { MenuEntry } from "./Menu";

/** Menu entries `difficulty:1` .. `difficulty:5` and `difficulty:clear`; `current` is checked. */
export function difficultyMenuEntries(current?: number | null, opts: { disabled?: boolean } = {}): MenuEntry[] {
  const cur = asDifficulty(current);
  return [
    ...DIFFICULTY_LEVELS.map((d) => ({ id: `difficulty:${d}`, label: difficultyLabel(d), level: d, checked: cur === d, disabled: opts.disabled })),
    { separator: true, id: "difficulty:sep" },
    { id: "difficulty:clear", label: t("difficulty.clear"), disabled: opts.disabled || (current !== undefined && cur == null) },
  ];
}

/** `difficulty:3` → 3, `difficulty:clear` → null, anything else → undefined. */
export function parseDifficultyMenuId(id: string): DifficultyLevel | null | undefined {
  if (id === "difficulty:clear") return null;
  if (!id.startsWith("difficulty:")) return undefined;
  return asDifficulty(Number(id.slice("difficulty:".length))) ?? undefined;
}

/** Native `DesktopMenu` items for the same choice (right-click menus). */
export function difficultyDesktopItems(onPick: (level: DifficultyLevel | null) => void, opts: { disabled?: boolean; current?: number | null } = {}) {
  const cur = asDifficulty(opts.current);
  return [
    ...DIFFICULTY_LEVELS.map((d) => ({ label: difficultyLabel(d), checked: cur === d, disabled: opts.disabled, onSelect: () => onPick(d) })),
    { type: "separator" as const },
    { label: t("difficulty.clear"), disabled: opts.disabled, onSelect: () => onPick(null) },
  ];
}
