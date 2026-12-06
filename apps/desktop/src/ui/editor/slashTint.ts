// The `/` menu's icon tints and the publishing language its statement snippets follow (Phase 10.6).

import { locale, type Locale } from "../i18n";

/** A `/` item's icon badge tint: low-saturation semantic hues. */
export type SlashTint = "neutral" | "ochre" | "amber" | "emerald" | "indigo" | "teal" | "violet" | "sky";

/** The language a statement is published in. */
export type PublishLanguage = "chinese" | "english";

/** Resolves effective publishing language for natural-language slash snippets (`hint`, `interaction`, `table`, `subtasks`). */
export function resolveSnippetLanguage(
  publishLanguage?: PublishLanguage | string | null,
  uiLocale?: Locale,
): PublishLanguage {
  if (publishLanguage === "english" || publishLanguage === "chinese") return publishLanguage;
  return (uiLocale ?? locale()) === "en" ? "english" : "chinese";
}

export interface TintPalette {
  bg: string;
  fg: string;
}

export function tintPalette(tint: SlashTint, dark: boolean): TintPalette {
  switch (tint) {
    case "ochre":
      return dark
        ? { bg: "rgba(217, 155, 76, 0.16)", fg: "#e2ae66" }
        : { bg: "rgba(163, 106, 40, 0.10)", fg: "#9a6324" };
    case "amber":
      return dark
        ? { bg: "rgba(232, 168, 56, 0.16)", fg: "#e8b44c" }
        : { bg: "rgba(194, 120, 3, 0.10)", fg: "#b4690e" };
    case "emerald":
      return dark
        ? { bg: "rgba(74, 186, 134, 0.16)", fg: "#5cc494" }
        : { bg: "rgba(22, 128, 86, 0.10)", fg: "#1a7a54" };
    case "indigo":
      return dark
        ? { bg: "rgba(124, 146, 224, 0.18)", fg: "#90a4e8" }
        : { bg: "rgba(67, 88, 178, 0.10)", fg: "#4458a8" };
    case "teal":
      return dark
        ? { bg: "rgba(68, 178, 178, 0.18)", fg: "#63c4c4" }
        : { bg: "rgba(24, 118, 124, 0.10)", fg: "#187076" };
    case "violet":
      return dark
        ? { bg: "rgba(164, 132, 224, 0.18)", fg: "#b596ec" }
        : { bg: "rgba(112, 74, 176, 0.10)", fg: "#6b48a8" };
    case "sky":
      return dark
        ? { bg: "rgba(86, 168, 224, 0.18)", fg: "#6db8eb" }
        : { bg: "rgba(28, 114, 178, 0.10)", fg: "#1c6da8" };
    default:
      return dark
        ? { bg: "rgba(255, 255, 255, 0.07)", fg: "#d1d5db" }
        : { bg: "rgba(15, 23, 42, 0.055)", fg: "#475569" };
  }
}
