// 笔记: how a linked object reads (its kind's icon, its localized name) and how clicking it jumps.

import { openUrl } from "nsh";
import type { IconName } from "../Icon";
import { locale, resolveLocalized, t } from "../i18n";
import { isSafeExternalUrl } from "../info/infoLogic";
import { goInfoWiki } from "../info/infoStore";
import { jumpToSnippet } from "../snippets/snippetsStore";
import { spaceHidden } from "../store/navigation";
import { focusPracticeContest, jumpToSkillNode, openVp } from "../training/trainingRouteStore";
import { showToast } from "../Toast";
import { notesTrainingPractice } from "./notesBridge";
import type { NoteLabelText, NoteLinkKind, NoteLinkLabel } from "./types";

export const LINK_ICON: Record<NoteLinkKind, IconName> = {
  problems: "flag",
  vps: "trophy",
  wikis: "bookOpen",
  skills: "combine",
  snippets: "codeXml",
};

export function labelText(label: NoteLabelText | undefined): string {
  if (label == null) return "";
  return typeof label === "string" ? label : resolveLocalized(label, locale());
}

/**
 * Resolves where a problem link chip should jump:
 * 1. Known VP contest (`label.contest_id` or found in `practice.vp_groups`) → `训练 → 做题` focused on that contest.
 * 2. Loose problem currently in `practice.loose` or `practice.done` → `训练 → 做题` with feedback toast.
 * 3. Otherwise → open external `label.url` in the browser.
 */
export function resolveProblemJump(
  target: string,
  label: NoteLinkLabel | undefined,
): { kind: "contest"; contestId: string } | { kind: "practice" } | { kind: "url"; url: string } | { kind: "none" } {
  const trainingVisible = !spaceHidden("training");
  if (trainingVisible && label?.contestId) {
    return { kind: "contest", contestId: label.contestId };
  }

  if (trainingVisible) {
    const practice = notesTrainingPractice();
    if (practice) {
      for (const group of practice.vpGroups) {
        if (group.problems.some((p) => p.key === target) || (group.removed ?? []).some((p) => p.key === target)) {
          return { kind: "contest", contestId: group.contestId };
        }
      }
      const inList = (items: typeof practice.loose) =>
        items.some((item) => item.key === target || `${item.platform}:${item.problemKey}` === target || item.problemKey === target);
      if (inList(practice.loose) || inList(practice.done)) {
        return { kind: "practice" };
      }
    }
  }

  if (label?.url && isSafeExternalUrl(label.url)) {
    return { kind: "url", url: label.url };
  }
  return { kind: "none" };
}

/** Opens the object a link chip names. */
export function openNoteLink(kind: NoteLinkKind, target: string, label: NoteLinkLabel | undefined) {
  switch (kind) {
    case "problems": {
      const dest = resolveProblemJump(target, label);
      if (dest.kind === "contest") {
        focusPracticeContest(dest.contestId);
      } else if (dest.kind === "practice") {
        // Passing empty contestId routes to `training` -> `practice` without focusing a specific VP contest.
        focusPracticeContest("");
        const name = labelText(label?.label) || target;
        showToast({ tone: "info", text: t("notes.jump.inPractice", { label: name }) });
      } else if (dest.kind === "url") {
        void openUrl(dest.url).catch(() => {});
      }
      return;
    }
    case "vps":
      openVp(target);
      return;
    case "wikis":
      goInfoWiki({ docUid: target });
      return;
    case "skills":
      jumpToSkillNode(target);
      return;
    case "snippets":
      jumpToSnippet(target);
      return;
  }
}
