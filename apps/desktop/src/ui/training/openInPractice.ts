// Shared S8 helper: adds a problem to the practice list (if not already present)
// and navigates to Training → Practice with that problem selected, without opening
// the practice mini-window.

import { t } from "../i18n";
import { bumpPracticeRevision, focusPracticeProblem, preview } from "../store";
import { showToast } from "../Toast";

export interface OpenInPracticeTarget {
  slug?: string;
  platform?: string;
  problemId?: string;
  title?: string;
  url?: string;
}

export interface OpenInPracticeDeps {
  recordLog?: (reqJson: string) => { ok: boolean; error?: string | null };
  bumpRevision?: () => void;
  focus?: (problemKey: string) => void;
}

/** Resolves normalized platform, problemKey, and focus key from an `OpenInPracticeTarget`. */
export function resolveOpenInPracticeTarget(target: OpenInPracticeTarget): {
  platform?: string;
  problemKey?: string;
  title?: string;
  url?: string;
  focusKey: string;
} {
  let platform = target.platform?.trim().toLowerCase() || undefined;
  let problemKey = target.problemId?.trim() || undefined;
  const slug = target.slug?.trim() || undefined;
  const title = target.title?.trim() || undefined;
  const url = target.url?.trim() || undefined;

  if (!platform && !problemKey && slug) {
    const colon = slug.indexOf(":");
    if (colon > 0 && colon < slug.length - 1) {
      const p = slug.slice(0, colon).trim().toLowerCase();
      const k = slug.slice(colon + 1).trim();
      if (p && k && p !== "local" && p !== "vp" && p !== "board") {
        platform = p;
        problemKey = k;
      }
    }
  }

  let focusKey = "";
  if (platform && problemKey) {
    focusKey = `${platform}:${problemKey}`;
  } else if (slug) {
    focusKey = slug;
  } else if (title) {
    focusKey = `local:title:${title.toLowerCase()}`;
  } else if (url) {
    focusKey = url;
  }

  return { platform, problemKey, title, url, focusKey };
}

/**
 * Ensures `target` is in the practice list (preserving any existing status via `keep_existing: true`),
 * then switches to Training → Practice and selects it without opening the practice mini-window.
 */
export async function openProblemInPractice(
  target: OpenInPracticeTarget,
  deps?: OpenInPracticeDeps,
): Promise<void> {
  const resolved = resolveOpenInPracticeTarget(target);
  const payload: Record<string, unknown> = { status: "todo", keep_existing: true };
  if (resolved.url) payload.url = resolved.url;
  if (resolved.platform) payload.platform = resolved.platform;
  if (resolved.problemKey) payload.problem_key = resolved.problemKey;
  if (resolved.title) payload.title = resolved.title;

  const hasLogFields = Boolean(resolved.url || (resolved.platform && resolved.problemKey) || resolved.title);
  if (hasLogFields) {
    try {
      const record = deps?.recordLog ?? ((json: string) => preview.trainingLogRecord(json));
      const res = record(JSON.stringify(payload));
      if (!res.ok && res.error) {
        showToast({ tone: "issues", text: res.error || t("training.practice.saveFailed") });
      }
    } catch {
      // Ignore in headless environments without a native workspace.
    }
  }

  (deps?.bumpRevision ?? bumpPracticeRevision)();
  if (resolved.focusKey) {
    (deps?.focus ?? focusPracticeProblem)(resolved.focusKey);
  }
}
