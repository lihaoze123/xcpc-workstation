import { describe, expect, test } from "nsh/test";
import {
  en,
  languagePref,
  locale,
  normalizeLanguagePref,
  normalizeLocale,
  resolveLocalized,
  systemLocale,
  t,
  zhCN,
  type MessageKey,
} from "./i18n";
import { CORE_WORDED_CODES, diffKind, errorCopy, windowTitle } from "./logic";
import { filterShortcutGroups } from "./ShortcutsModal";

function extractParams(text: string): string[] {
  const names = new Set<string>();
  const re = /\{(\w+)\}/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text)) !== null) {
    names.add(m[1]);
  }
  return [...names].sort();
}

function resetLocale() {
  systemLocale.set("zh-CN");
  languagePref.set("system");
}

describe("i18n dictionaries (zh-CN & en)", () => {
  test("zh-CN and en have identical key sets", () => {
    const zhKeys = Object.keys(zhCN).sort();
    const enKeys = Object.keys(en).sort();
    expect(enKeys).toEqual(zhKeys);
    expect(zhKeys.length).toBeGreaterThan(100);
  });

  test("every key has identical {param} placeholder sets in zh-CN and en", () => {
    for (const key of Object.keys(zhCN) as MessageKey[]) {
      const zhParams = extractParams(zhCN[key]);
      const enParams = extractParams(en[key]);
      expect(enParams).toEqual(zhParams);
    }
  });

  test("all values are non-empty, English copy avoids exclamation marks, and Chinese build copy avoids internal jargon", () => {
    for (const key of Object.keys(zhCN) as MessageKey[]) {
      expect(zhCN[key].trim().length).toBeGreaterThan(0);
      expect(en[key].trim().length).toBeGreaterThan(0);
      expect(en[key].includes("!")).toBe(false);
      expect(zhCN[key].includes("门禁")).toBe(false);
      if (key.startsWith("build.") || key.startsWith("inspector.package.")) {
        expect(zhCN[key].includes("矩阵")).toBe(false);
      }
    }
  });

  test("main-workspace copy contains no banned §7 terms, raw config filenames, or internal jargon", () => {
    // Developer / diagnostics namespaces allowed to use technical telemetry terms (`docs/design-system.md` §7.2).
    const ALLOWLIST_PREFIXES: readonly string[] = ["o11y."];
    // ICPC scoreboard freeze ("封榜") is an explicit competitive programming domain term, not contest finalization.
    const ALLOWLIST_KEYS = new Set<string>(["info.vp.clockFrozen"]);

    const BANNED_PATTERNS: readonly { label: string; re: RegExp }[] = [
      { label: "frozen", re: /\bfrozen\b/i },
      { label: "冻结", re: /冻结/ },
      { label: "problem.toml", re: /problem\.toml/i },
      { label: ".xcpc/profile.toml", re: /\.xcpc\/profile\.toml/i },
      { label: "solutions/", re: /solutions\//i },
      { label: "ai.toml", re: /\bai\.toml\b/i },
      { label: "slug", re: /\bslug\b/i },
      { label: "symlink", re: /\bsymlink\b/i },
      { label: "Typst", re: /\bTypst\b/i },
    ];

    const violations: string[] = [];
    for (const key of Object.keys(zhCN) as MessageKey[]) {
      if (ALLOWLIST_KEYS.has(key) || ALLOWLIST_PREFIXES.some((p) => key.startsWith(p))) {
        continue;
      }
      for (const [lang, dict] of [["zh-CN", zhCN], ["en", en]] as const) {
        // Strip `{param}` interpolation placeholders so parameter names like `{slug}` are not treated as visible copy.
        const visibleText = dict[key].replace(/\{\w+\}/g, "");
        for (const { label, re } of BANNED_PATTERNS) {
          if (re.test(visibleText)) {
            violations.push(`${lang} ${key}: banned term "${label}" in "${dict[key]}"`);
          }
        }
      }
    }
    expect(violations).toEqual([]);
  });
});

describe("locale normalization & reactive hot-switching", () => {
  test("normalizeLocale maps zh* to zh-CN and everything else to en", () => {
    expect(normalizeLocale("zh-CN")).toBe("zh-CN");
    expect(normalizeLocale("zh_TW.UTF-8")).toBe("zh-CN");
    expect(normalizeLocale("ZH")).toBe("zh-CN");
    expect(normalizeLocale("en-US")).toBe("en");
    expect(normalizeLocale("C")).toBe("en");
    expect(normalizeLocale("POSIX")).toBe("en");
    expect(normalizeLocale("")).toBe("en");
    expect(normalizeLocale(null)).toBe("en");
  });

  test("normalizeLanguagePref accepts system | zh-CN | en and defaults to system", () => {
    expect(normalizeLanguagePref("system")).toBe("system");
    expect(normalizeLanguagePref("zh-CN")).toBe("zh-CN");
    expect(normalizeLanguagePref("en")).toBe("en");
    expect(normalizeLanguagePref("ja")).toBe("system");
    expect(normalizeLanguagePref(undefined)).toBe("system");
  });

  test("switching languagePref updates locale(), t(), windowTitle(), errorCopy(), diffKind(), and shortcuts reactively", () => {
    try {
      systemLocale.set("zh-CN");
      languagePref.set("system");
      expect(locale()).toBe("zh-CN");
      expect(t("space.authoring")).toBe("出题");
      expect(windowTitle({ workspace: true, workspaceName: "ws", space: "authoring" })).toBe("出题 — ws");
      expect(errorCopy("contest_frozen").message).toBe("比赛已定稿，内容只读");
      expect(diffKind("statement_changed")).toBe("题面");

      languagePref.set("en");
      expect(locale()).toBe("en");
      expect(t("space.authoring")).toBe("Authoring");
      expect(t("space.settings")).toBe("Settings");
      expect(windowTitle({ workspace: true, workspaceName: "ws", space: "authoring" })).toBe("Authoring — ws");
      expect(errorCopy("contest_frozen").message).toBe("Contest is finalized and read-only");
      expect(diffKind("statement_changed")).toBe("Statement");
      expect(filterShortcutGroups("Properties").flatMap((g) => g.items).some((it) => it.id === "inspector")).toBe(true);

      // System preference follows systemLocale signal.
      languagePref.set("system");
      systemLocale.set("en");
      expect(locale()).toBe("en");
      expect(t("export.pdf")).toBe("Export PDF");
    } finally {
      resetLocale();
    }
  });
});

describe("resolveLocalized 6-step fallback chain", () => {
  test("1. plain string returns as-is", () => {
    expect(resolveLocalized("My Custom Template", "en")).toBe("My Custom Template");
    expect(resolveLocalized("我的模板", "zh-CN")).toBe("我的模板");
  });

  test("2a. exact match is case-insensitive and treats _ as -", () => {
    expect(resolveLocalized({ "zh_cn": "简体", en: "English" }, "zh-CN")).toBe("简体");
    expect(resolveLocalized({ "EN-us": "US English", zh: "中文" }, "en_US")).toBe("US English");
  });

  test("2b. primary subtag match prefers exact primary tag, then first sorted same-primary key (e.g. zh-Hans)", () => {
    expect(resolveLocalized({ zh: "中文", en: "English" }, "zh-CN")).toBe("中文");
    expect(resolveLocalized({ "zh-Hans": "简中", "zh-Hant": "繁中", en: "English" }, "zh-CN")).toBe("简中");
    expect(resolveLocalized({ "en-GB": "British", fr: "Français" }, "en")).toBe("British");
  });

  test("2c. falls back to en when target locale has no match", () => {
    expect(resolveLocalized({ en: "English", fr: "Français" }, "ja")).toBe("English");
    expect(resolveLocalized({ "en-US": "US", de: "Deutsch" }, "zh-CN")).toBe("US");
  });

  test("2d. falls back to zh / zh-CN when neither target nor en matches", () => {
    expect(resolveLocalized({ zh: "中文", fr: "Français" }, "ja")).toBe("中文");
    expect(resolveLocalized({ "zh-CN": "简体中文", de: "Deutsch" }, "ja")).toBe("简体中文");
  });

  test("2e. falls back to first non-empty value sorted lexicographically by key", () => {
    expect(resolveLocalized({ ja: "日本語", de: "Deutsch", fr: "Français" }, "ko")).toBe("Deutsch");
    expect(resolveLocalized({ a: "   ", b: "Bravo", c: "Charlie" }, "ko")).toBe("Bravo");
  });

  test("2f. empty dict, whitespace-only values, null, and undefined return empty string", () => {
    expect(resolveLocalized({}, "zh-CN")).toBe("");
    expect(resolveLocalized({ en: "", zh: "  " }, "en")).toBe("");
    expect(resolveLocalized(null, "en")).toBe("");
    expect(resolveLocalized(undefined, "zh-CN")).toBe("");
  });
});

describe("Execution errors never fall back to the generic line (authoring-ui-refactor §6.2)", () => {
  test("judge codes show the Core human message verbatim", () => {
    resetLocale();
    const required = [
      "no_compiler",
      "compiler_not_found",
      "no_main_solution",
      "multiple_main_solutions",
      "unknown_checker",
      "test_not_found",
      "generator_not_found",
      "solution_not_found",
      "invalid_limit",
      "invalid_config",
    ];
    const generic = t("error.generic");
    for (const code of required) {
      expect(CORE_WORDED_CODES.has(code)).toBe(true);
      const raw = `core message for ${code}`;
      const copy = errorCopy(code, raw);
      expect(copy.message).toBe(raw);
      expect(copy.message).not.toBe(generic);
    }
  });

  test("unknown codes with Chinese Core text keep that text", () => {
    resetLocale();
    expect(errorCopy("something_new", "交互器编译失败。").message).toBe("交互器编译失败。");
    expect(errorCopy("something_new", "boom").message).toBe(t("error.generic"));
  });
});

// Every space-level empty state's hint (Phase 9D G-2): one line inside the 400pt hint column at
// the 12pt caption size, in both languages, so no hint ever wraps into a one-character line.
const EMPTY_STATE_HINT_KEYS: readonly MessageKey[] = [
  "common.readOnlyWorkspaceHint",
  "library.emptyHint",
  "contests.emptyHint",
  "contests.noActiveHint",
  "contests.emptyProblemsHint",
  "contests.emptyProblemsArchivedHint",
  "snippets.emptyDesc",
  "snippets.trd.emptyDesc",
  "training.contests.emptyDesc",
  "training.practice.emptyHint",
  "info.nav.empty.desc",
  "info.feed.emptyNoSources.desc",
  "info.board.emptyDesc",
  "info.wiki.empty.desc",
  "tools.emptyDesc",
];

/** A conservative width estimate at the 12pt caption size: CJK and full-width forms 12pt, the rest 6.5pt. */
function estimateCaptionWidth(text: string): number {
  let w = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    w += code >= 0x2e80 || (code >= 0x2190 && code <= 0x21ff) ? 12 : 6.5;
  }
  return w;
}

describe("Empty state hints fit one line (Phase 9D G-2)", () => {
  test("every space-level empty state hint fits the 400pt column in zh-CN and en", () => {
    const tooLong: string[] = [];
    for (const key of EMPTY_STATE_HINT_KEYS) {
      for (const [lang, dict] of [["zh-CN", zhCN], ["en", en]] as const) {
        const text = dict[key];
        if (estimateCaptionWidth(text) > 384) tooLong.push(`${lang} ${key}: ${text}`);
      }
    }
    expect(tooLong).toEqual([]);
  });
});
