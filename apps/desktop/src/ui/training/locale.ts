// Lightweight locale helper for Training space formatting.

import { locale } from "../i18n";

export function isEn(): boolean {
  return locale() === "en";
}
