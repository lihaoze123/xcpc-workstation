// 笔记: how a linked object reads (its kind's icon, its localized name).

import type { IconName } from "../Icon";
import { locale, resolveLocalized } from "../i18n";
import type { NoteLabelText, NoteLinkKind } from "./types";

export const LINK_ICON: Record<NoteLinkKind, IconName> = {
  problems: "flag",
  vps: "trophy",
  wikis: "bookOpen",
  skills: "activity",
  snippets: "codeXml",
};

export function labelText(label: NoteLabelText | undefined): string {
  if (label == null) return "";
  return typeof label === "string" ? label : resolveLocalized(label, locale());
}
