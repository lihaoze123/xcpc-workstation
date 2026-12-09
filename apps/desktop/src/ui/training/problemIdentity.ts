// Unified problem identity formatting (v0.12 D2):
// - Platform problem -> canonical short name + code (e.g. `CF 2025D`, `洛谷 P1000`, `AtCoder ABC350 F`).
// - Manual / custom / local problem -> NO platform prefix; show title only, keeping slug for tooltip / copy path.
// - Title already starting with the problem code -> strip duplicate prefix.

import { formatPlatformProblemKey, stripProblemIdPrefix } from "./types";

const MANUAL_PLATFORMS = new Set(["", "local", "manual", "custom", "board"]);

/** Returns true when `platform` represents a local/manual/custom problem rather than an OJ platform. */
export function isManualPlatform(platform: string | null | undefined): boolean {
  return MANUAL_PLATFORMS.has((platform ?? "").trim().toLowerCase());
}

export interface ProblemIdentityInput {
  platform?: string | null;
  problemKey?: string | null;
  title?: string | null;
  /** Optional raw slug/key (used in tooltip or copy path for manual problems, never prefixed with Custom/Local). */
  slug?: string | null;
  isEn?: boolean;
}

export interface ProblemIdentity {
  /** Platform-merged code (e.g. `CF 2025D`), or `""` for manual/custom problems. */
  code: string;
  /** Bare problem code without platform prefix (e.g. `2025D`, `ABC350 F`), or `""` for manual/custom problems. */
  bareCode: string;
  /** Clean title with duplicate problem-code prefix stripped; falls back to slug for manual problems without a title. */
  title: string;
  /** Single-line combined display text (`CF 2025D Attribute Checks`, or just `Title` for manual problems). */
  display: string;
  /** True when the problem has no OJ platform (manual / custom / local). */
  isManual: boolean;
  /** Raw slug/key for tooltip or copy path. */
  slug: string;
}

/**
 * Computes canonical display identity for a problem across Overview "Next Problem",
 * Practice list rows, Practice detail header, and the `practice-mini` titlebar.
 */
export function problemIdentity(input: ProblemIdentityInput): ProblemIdentity {
  const rawPlatform = (input.platform ?? "").trim();
  const normPlatform = rawPlatform.toLowerCase();
  let rawKey = (input.problemKey ?? "").trim();
  if (normPlatform && rawKey.toLowerCase().startsWith(`${normPlatform}:`)) {
    rawKey = rawKey.slice(normPlatform.length + 1).trim();
  }
  const slug = (input.slug ?? rawKey).trim();
  const rawTitle = (input.title ?? "").trim();

  if (isManualPlatform(normPlatform) || !rawKey) {
    const title = rawTitle || slug;
    return {
      code: "",
      bareCode: "",
      title,
      display: title,
      isManual: true,
      slug,
    };
  }

  const isEn = input.isEn ?? false;
  const code = formatPlatformProblemKey(rawPlatform, rawKey, isEn);
  let bareCode = rawKey;
  if (normPlatform === "atcoder" || normPlatform === "at" || normPlatform === "ac") {
    const m = /^([a-z0-9]+)_([a-z0-9]+)$/i.exec(rawKey);
    if (m) bareCode = `${m[1].toUpperCase()} ${m[2].toUpperCase()}`;
  }
  const title = rawTitle ? stripProblemIdPrefix(rawTitle, rawKey, rawPlatform) : "";
  const display = [code, title].filter(Boolean).join(" ") || code;

  return {
    code,
    bareCode,
    title,
    display,
    isManual: false,
    slug,
  };
}
