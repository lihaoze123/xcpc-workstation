// Unit & logic tests for Phase 9A Info Hub (`apps/desktop/src/ui/info/**` & 7-slot NavRail).

import { describe, expect, open, test } from "nsh/test";
import { en, languagePref, zhCN } from "./i18n";
import { stripEmptyInlineCode } from "./markdown";
import { boardColumnWidth } from "./info/BoardView";
import {
  clearAllScheduleReminders,
  DEFAULT_SCHEDULE_REMINDER_MINUTES,
  scheduleReminderMinutes,
  setScheduleReminderMinutes,
} from "./info/scheduleReminder";
import {
  extractUrlHost,
  formatAbsoluteDateTime,
  formatRelativeTime,
  formatTtlMinutes,
  hasEnabledBoardSources,
  hasEnabledFeedSources,
  hasEnabledNavSources,
  hasInfoTabContent,
  hasNavDetailContent,
  hasRefreshableNavSources,
  isFeedSourceKind,
  isNativeSource,
  isNavSourceKind,
  isPluginSourceKind,
  isSafeExternalUrl,
  matchesNavQuery,
  parseInfoReport,
  resolveNavTableColumns,
  validateCustomNavForm,
  classifySyncError,
  monogramGlyph,
  monogramHue,
  navGridGeometry,
  navIconKey,
  rankNavMatches,
  buildNavSidebar,
  defaultNavSelection,
  fitNavTableColumns,
  NAV_PINNED,
  navTableRequiredWidth,
  boardDisplayTitle,
  boardGroupPath,
  boardRowDate,
  boardShortName,
  boardTypeDisplay,
  BOARD_TYPE_ORDER,
  buildBoardTree,
  formatContestMonthDay,
  formatScheduleCountdown,
  formatScheduleDateTime,
  formatScheduleRunningRemaining,
  formatVpRemainingHm,
  isWarmupContest,
  pairBoardWarmups,
  schedulePlatformBadge,
  computeVpProgress,
  extractBoardYears,
  filterBoardContests,
  filterStandingsRows,
  formatBoardCellCompact,
  formatBoardCellPrimary,
  formatClockHms,
  formatContestDuration,
  formatRunTimestamp,
  formatSolveRate,
  hasRefreshableBoardSources,
  isBoardSourceKind,
  isVpFinished,
  isVpStandingsSpoilerSafe,
  resolveProblemLabels,
  vpRemainingSeconds,
} from "./info/infoLogic";
import { displayRank, medalCutoffIndices, standingsCellPalette } from "./info/StandingsTable";
import type { BoardContestSummary, BoardRow, InfoSource, NavCategoryGroup, NavEntry } from "./info/types";
import { spaceName } from "./logic";
import { infoSubTab } from "./store";

function makeSource(partial: Partial<InfoSource> & Pick<InfoSource, "id" | "kind" | "name">): InfoSource {
  return {
    enabled: true,
    ttl_seconds: 1800,
    consecutive_failures: 0,
    created_at: 1700000000,
    ...partial,
  };
}

describe("Phase 9A Info space", () => {
  test("returns bilingual space names for info", () => {
    const prev = languagePref();
    try {
      languagePref.set("zh-CN");
      expect(spaceName("info")).toBe("信息");
      languagePref.set("en");
      expect(spaceName("info")).toBe("Info");
    } finally {
      languagePref.set(prev);
    }
  });
});

describe("Phase 9A Info Hub source classification & helpers", () => {
  test("classifies feed, nav, native, and plugin source kinds accurately", () => {
    expect(isFeedSourceKind("feed_url")).toBe(true);
    expect(isFeedSourceKind("declarative_feed")).toBe(true);
    expect(isFeedSourceKind("plugin_feed")).toBe(true);
    expect(isFeedSourceKind("nav_url")).toBe(false);
    expect(isFeedSourceKind("plugin_nav")).toBe(false);

    expect(isNavSourceKind("nav_url")).toBe(true);
    expect(isNavSourceKind("plugin_nav")).toBe(true);
    expect(isNavSourceKind("feed_url")).toBe(false);

    expect(isPluginSourceKind("plugin_feed")).toBe(true);
    expect(isPluginSourceKind("plugin_nav")).toBe(true);
    expect(isPluginSourceKind("feed_url")).toBe(false);

    const nativeFeed = makeSource({ id: "feed:1", kind: "feed_url", name: "Blog" });
    const disabledFeed = makeSource({ id: "feed:2", kind: "feed_url", name: "Muted", enabled: false });
    const pluginNav = makeSource({ id: "plugin:p/nav", kind: "plugin_nav", name: "Starter", plugin_id: "p" });

    expect(isNativeSource(nativeFeed)).toBe(true);
    expect(isNativeSource(pluginNav)).toBe(false);

    expect(hasEnabledFeedSources([disabledFeed, pluginNav])).toBe(false);
    expect(hasEnabledFeedSources([disabledFeed, nativeFeed])).toBe(true);
    expect(hasEnabledNavSources([nativeFeed])).toBe(false);
    expect(hasEnabledNavSources([pluginNav])).toBe(true);
    expect(hasRefreshableNavSources([nativeFeed])).toBe(false);
    // Plugin packs are static; only manifests a refresh can change count.
    expect(hasRefreshableNavSources([pluginNav])).toBe(false);
    const navUrl = makeSource({ id: "nav:1", kind: "nav_url", name: "List" });
    const localBoard = makeSource({ id: "board:local", kind: "local_board", name: "Local" });
    expect(hasRefreshableNavSources([navUrl])).toBe(true);
    expect(hasEnabledBoardSources([localBoard])).toBe(true);
    expect(hasRefreshableBoardSources([localBoard])).toBe(false);

    // Top-bar actions show on 导航 whenever custom entries exist or any nav source (incl. plugin) is enabled.
    expect(hasInfoTabContent("nav", [], false)).toBe(false);
    expect(hasInfoTabContent("nav", [], true)).toBe(true);
    expect(hasInfoTabContent("nav", [pluginNav], false)).toBe(true);
    expect(hasInfoTabContent("nav", [navUrl], false)).toBe(true);
    expect(hasInfoTabContent("nav", [{ ...pluginNav, enabled: false }], false)).toBe(false);
    expect(hasInfoTabContent("board", [localBoard], false)).toBe(true);
    expect(hasInfoTabContent("feed", [nativeFeed], false)).toBe(true);
    expect(hasInfoTabContent("feed", [disabledFeed], false)).toBe(false);
  });

  test("validates external URLs strictly to http/https", () => {
    expect(isSafeExternalUrl("https://codeforces.com/blog/entry/1")).toBe(true);
    expect(isSafeExternalUrl("http://127.0.0.1:8080/feed.xml")).toBe(true);
    expect(isSafeExternalUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeExternalUrl("file:///etc/passwd")).toBe(false);
    expect(isSafeExternalUrl("data:text/html,hi")).toBe(false);
    expect(isSafeExternalUrl("")).toBe(false);
    expect(extractUrlHost("https://qoj.ac/announcements?page=1")).toBe("qoj.ac");
  });

  test("parses JSON reports safely with fallback", () => {
    expect(parseInfoReport({ ok: true, reportJson: '{"a":1}' }, { a: 0 })).toEqual({ a: 1 });
    expect(parseInfoReport({ ok: false, reportJson: '{"a":1}' }, { a: 0 })).toEqual({ a: 0 });
    expect(parseInfoReport({ ok: true, reportJson: "{broken" }, { a: 0 })).toEqual({ a: 0 });
    expect(parseInfoReport(undefined, [1, 2])).toEqual([1, 2]);
  });

  test("formats relative timestamps and TTL in zh-CN and en", () => {
    const now = 1_750_000_000;
    expect(formatRelativeTime(now - 20, "zh-CN", now)).toBe("刚刚");
    expect(formatRelativeTime(now - 20, "en", now)).toBe("Just now");
    expect(formatRelativeTime(now - 180, "zh-CN", now)).toBe("3 分钟前");
    expect(formatRelativeTime(now - 180, "en", now)).toBe("3m ago");
    expect(formatRelativeTime(now - 7200, "zh-CN", now)).toBe("2 小时前");
    expect(formatRelativeTime(now - 7200, "en", now)).toBe("2h ago");
    expect(formatRelativeTime(now - 172800, "zh-CN", now)).toBe("2 天前");
    expect(formatRelativeTime(now - 172800, "en", now)).toBe("2d ago");
    expect(formatAbsoluteDateTime(now)).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
    expect(formatRelativeTime(null, "zh-CN", now)).toBe("");
    expect(formatRelativeTime(undefined, "en", now)).toBe("");
    expect(formatRelativeTime(0, "zh-CN", now)).toBe("");
    expect(formatRelativeTime(-100, "en", now)).toBe("");
    expect(formatRelativeTime(Number.NaN, "zh-CN", now)).toBe("");
    expect(formatRelativeTime(Number.POSITIVE_INFINITY, "en", now)).toBe("");
    expect(formatAbsoluteDateTime(null)).toBe("");
    expect(formatAbsoluteDateTime(0)).toBe("");
    expect(formatAbsoluteDateTime(-10)).toBe("");
    expect(formatAbsoluteDateTime(Number.NaN)).toBe("");
    // Small future clock skew (<= 60s) still renders as "刚刚" / "Just now"
    expect(formatRelativeTime(now + 30, "zh-CN", now)).toBe("刚刚");
    expect(formatRelativeTime(now + 60, "en", now)).toBe("Just now");
    // Larger future timestamps (> 60s) fall back to absolute date instead of clamping to "刚刚"
    expect(formatRelativeTime(now + 3600, "zh-CN", now)).toMatch(/^\d{2}-\d{2}$/);
    expect(formatRelativeTime(now + 400 * 86400, "en", now)).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(formatTtlMinutes(1800, "zh-CN")).toBe("30 分钟");
    expect(formatTtlMinutes(3600, "en")).toBe("1h");
  });
});

describe("Phase 9D feed reader", () => {
  test("shows a Core-rendered article in a TextView: title kept, nested list, blocked image card, empty fallback (§4.2)", async () => {
    const app = await open("./infoFeedTestHarness.tsx", { width: 760, height: 720, platform: "linux" });
    await app.waitFor("id:info-reader-body");
    const texts = app.texts();
    expect(texts.some((tx) => tx.includes("Round 1 题解"))).toBe(true);
    expect(texts.some((tx) => tx.includes("内层"))).toBe(true);
    expect(texts.some((tx) => tx.includes("线段树示意"))).toBe(true);
    expect(app.accessibility("id:wiki-blocked-image")).not.toBeNull();
    expect(app.accessibility("id:info-reader-no-content")).not.toBeNull();
  });
});

describe("Phase 9A Info Hub i18n coverage", () => {
  test("all info.* and space.info keys exist in both zh-CN and en dictionaries", () => {
    const infoKeys = Object.keys(zhCN).filter(
      (k) => k.startsWith("info.") || k === "space.info" || k === "shortcuts.item.spaceInfo" || k.startsWith("palette.action.info"),
    );
    expect(infoKeys.length).toBeGreaterThan(50);
    for (const k of infoKeys) {
      expect(zhCN[k as keyof typeof zhCN]).toBeTruthy();
      expect(en[k as keyof typeof en]).toBeTruthy();
    }
  });
});

function makeNavEntry(partial: Partial<NavEntry> & Pick<NavEntry, "id" | "title">): NavEntry {
  return {
    category: "groups",
    category_label: { zh: "交流群", en: "Groups" },
    description: "",
    tags: [],
    sort_order: 0,
    is_pinned: false,
    is_custom: false,
    ...partial,
  };
}

describe("Phase 9A Info Hub refinement: default tab, table layout, search & custom entry", () => {
  test("defaults Info Hub sub-tab to Schedule (schedule) first (D7)", () => {
    expect(infoSubTab()).toBe("schedule");
    expect(zhCN["info.tab.schedule"]).toBe("赛程");
    expect(zhCN["info.tab.nav"]).toBe("导航");
    expect(zhCN["info.tab.feed"]).toBe("动态");
    expect(en["info.tab.schedule"]).toBe("Schedule");
    expect(en["info.tab.nav"]).toBe("Directory");
    expect(en["info.tab.feed"]).toBe("Feed");
    expect(zhCN["info.feed.emptyNoSources.cta"]).toBe("添加订阅");
    expect(en["info.feed.emptyNoSources.cta"]).toBe("Add Subscription");
  });

  test("resolves table columns with auto-hiding of empty optional columns and custom column_labels", () => {
    const group: NavCategoryGroup = {
      id: "groups",
      label: { zh: "交流群", en: "Groups" },
      order: 1,
      layout: "table",
      column_labels: {
        copy: { zh: "群号", en: "Group ID" },
        meta: { zh: "主办方", en: "Organizer" },
      },
      entries: [
        makeNavEntry({
          id: "g1",
          title: "区域赛选手群",
          copy_value: "123456789",
          meta: { zh: "ICPC 社区", en: "ICPC Community" },
        }),
      ],
    };

    const zhCols = resolveNavTableColumns(group, "zh-CN");
    expect(zhCols.showCopy).toBe(true);
    expect(zhCols.showMeta).toBe(true);
    expect(zhCols.showDescription).toBe(false);
    expect(zhCols.showNote).toBe(false);
    expect(zhCols.labels).toEqual({
      name: "名称",
      copy: "群号",
      meta: "主办方",
      description: "描述",
      note: "备注",
    });

    const enCols = resolveNavTableColumns(group, "en");
    expect(enCols.labels).toEqual({
      name: "Name",
      copy: "Group ID",
      meta: "Organizer",
      description: "Description",
      note: "Note",
    });

    // Built-in defaults when column_labels is omitted
    const defaultGroup: NavCategoryGroup = {
      id: "plain",
      label: "Plain",
      order: 2,
      layout: "table",
      entries: [
        makeNavEntry({
          id: "p1",
          title: "Entry",
          copy_value: "ABC-123",
          note: { zh: "仅限校内", en: "Campus only" },
        }),
      ],
    };
    const defaultZh = resolveNavTableColumns(defaultGroup, "zh-CN");
    expect(defaultZh.showCopy).toBe(true);
    expect(defaultZh.showMeta).toBe(false);
    expect(defaultZh.showDescription).toBe(false);
    expect(defaultZh.showNote).toBe(true);
    expect(defaultZh.labels.copy).toBe("标识");
    expect(defaultZh.labels.meta).toBe("归属");
    expect(defaultZh.labels.note).toBe("备注");
  });

  test("client-side instant search matches copy_value, meta, note, and detail", () => {
    const entry = makeNavEntry({
      id: "qq-1",
      title: "区域赛选手交流群",
      url: null,
      copy_value: "987654321",
      copy_label: { zh: "QQ 群号", en: "QQ Group" },
      meta: { zh: "华东赛区", en: "East China" },
      note: { zh: "需实名验证", en: "Verification required" },
      detail: { zh: "提供赛后补题与直播回放链接", en: "Includes upsolving and VOD links" },
      tags: ["icpc"],
    });

    expect(matchesNavQuery(entry, "987654", "zh-CN")).toBe(true);
    expect(matchesNavQuery(entry, "华东赛区", "zh-CN")).toBe(true);
    expect(matchesNavQuery(entry, "实名验证", "zh-CN")).toBe(true);
    expect(matchesNavQuery(entry, "直播回放", "zh-CN")).toBe(true);
    expect(matchesNavQuery(entry, "upsolving", "en")).toBe(true);
    expect(matchesNavQuery(entry, "nonexistent-token", "zh-CN")).toBe(false);
    expect(hasNavDetailContent(entry, "zh-CN")).toBe(true);
  });

  test("validates custom entry form requiring title and at least one of url or copy_value", () => {
    expect(validateCustomNavForm({ title: "  ", url: "https://qoj.ac" })).toBe("title_required");
    expect(validateCustomNavForm({ title: "Group", url: "", copy_value: "" })).toBe("url_or_copy_required");
    expect(validateCustomNavForm({ title: "Group", url: "", copy_value: "123456789" })).toBeNull();
    expect(validateCustomNavForm({ title: "QOJ", url: "https://qoj.ac", copy_value: "" })).toBeNull();
    expect(validateCustomNavForm({ title: "Both", url: "https://qoj.ac", copy_value: "INV-2026" })).toBeNull();
    expect(validateCustomNavForm({ title: "Bad", url: "javascript:alert(1)", copy_value: "123" })).toBe("url_invalid");
  });

  test("renders table layout with custom headers, hides empty columns, handles copy-only row and inline detail expansion", async () => {
    const app = await open("./infoNavTestHarness.tsx", {
      width: 900,
      height: 640,
      platform: "linux",
    });

    await app.waitFor("id:info-nav-table-groups");

    // Custom column labels rendered; empty description column auto-hidden
    expect(app.accessibility("id:info-nav-col-copy-groups")).not.toBeNull();
    expect(app.accessibility("id:info-nav-col-meta-groups")).not.toBeNull();
    expect(app.accessibility("id:info-nav-col-note-groups")).not.toBeNull();
    expect(app.accessibility("id:info-nav-col-desc-groups")).toBeNull();

    const texts = app.texts();
    expect(texts).toContain("群号");
    expect(texts).toContain("主办方");
    expect(texts).toContain("入群备注");
    expect(texts).toContain("123456789");

    // Copy-only row has copy pill and no external link icon button
    expect(app.accessibility("id:info-nav-copy-qq-group")).not.toBeNull();
    expect(app.accessibility("id:info-nav-open-qq-group")).toBeNull();
    expect(app.accessibility("id:info-nav-detail-qq-group")).toBeNull();

    // Clicking the row expands inline detail panel right below the row
    await app.press("id:info-nav-row-qq-group");
    await app.waitFor("id:info-nav-detail-qq-group");
    const expandedTexts = app.texts();
    expect(expandedTexts).toContain("赛前通知、补题讨论与赛后题解汇总均在此发布。");
    expect(expandedTexts).toContain("icpc");
    // The detail does not repeat what the row already shows (P-6).
    expect(expandedTexts.filter((x) => x === "ICPC 社区").length).toBe(1);

    // Clicking the row again collapses the inline detail panel
    await app.press("id:info-nav-row-qq-group");
    await app.waitUntil(() => app.accessibility("id:info-nav-detail-qq-group") === null);

    // Grid tile: fixed height, copy pill beside the name, no inline expansion (S-4).
    expect(app.accessibility("id:info-nav-copy-mirror-tile")).not.toBeNull();
    expect(app.accessibility("id:info-nav-expand-mirror-tile")).toBeNull();
  });

  test("table cells stay one line: a cut-off note opens in the row detail, and the link keeps its slot (Phase 9D §4.3)", async () => {
    const app = await open("./infoNavTestHarness.tsx", { width: 900, height: 640, platform: "linux" });
    await app.waitFor("id:info-nav-row-long-note");
    await app.wait(50);
    // Nothing but the long note to show, so the row only expands because the note is cut off.
    expect(app.accessibility("id:info-nav-detail-long-note")).toBeNull();
    await app.press("id:info-nav-row-long-note");
    await app.waitFor("id:info-nav-detail-long-note");
    // The link column lines up whether or not a row has a link.
    const linked = app.layout("id:info-nav-open-long-note");
    expect(linked).not.toBeNull();
    expect(app.accessibility("id:info-nav-open-qq-group")).toBeNull();
  });

  test("the source manager's kind switch also filters the list and keeps the dialog's height (Phase 9D §4.5)", async () => {
    const app = await open("./infoSourcesTestHarness.tsx", { width: 960, height: 760, platform: "linux" });
    await app.waitFor("id:info-source-row-feed-1");
    expect(app.accessibility("id:info-source-row-nav-1")).toBeNull();
    expect(app.accessibility("id:info-source-row-board-1")).toBeNull();
    expect(app.texts()).not.toContain("来自插件");
    expect(app.accessibility("id:info-sources-get-more")).not.toBeNull();
    const footerBefore = app.layout("id:info-sources-get-more");

    await app.press("id:info-add-mode-nav");
    await app.waitFor("id:info-source-row-nav-1");
    expect(app.accessibility("id:info-source-row-feed-1")).toBeNull();

    // 榜单 adds a format row above the list; the list gives up that room.
    await app.press("id:info-add-mode-board");
    await app.waitFor("id:info-source-row-board-1");
    await app.wait(50);
    const footerAfter = app.layout("id:info-sources-get-more");
    expect(footerBefore).not.toBeNull();
    expect(Math.abs(footerAfter!.y - footerBefore!.y)).toBeLessThan(1);
  });

  test("site icon keys, monograms, grid geometry, ranking and sync error reasons", () => {
    expect(navIconKey({ url: "https://codeforces.com/problemset?x=1", icon: null })).toBe("https://codeforces.com/");
    expect(navIconKey({ url: "https://a.example/", icon: "https://cdn.example/a.svg" })).toBe("img:https://cdn.example/a.svg");
    expect(navIconKey({ url: "https://a.example/", icon: "data:image/png;base64,AAAA" })).toBeNull();
    expect(navIconKey({ url: null, icon: null })).toBeNull();
    expect(monogramGlyph("  codeforces")).toBe("C");
    expect(monogramGlyph("（洛谷）")).toBe("洛");
    expect(monogramHue("qoj.ac")).toBe(monogramHue("qoj.ac"));

    // Short last rows keep the same column width as full rows (B-5).
    const g = navGridGeometry(1000, 8, 220);
    expect(g.cols).toBe(4);
    expect(g.tileWidth * g.cols + 8 * (g.cols - 1)).toBeLessThanOrEqual(1000);
    expect(navGridGeometry(400, 8, 220).cols).toBe(1);

    const entries = ["Codeforces Gym", "Polygon", "Codeforces", "Codeforces EDU"].map((title) => ({ ...gridEntryFor(title) }));
    expect(rankNavMatches(entries, "codeforces").map((e) => e.title)).toEqual([
      "Codeforces",
      "Codeforces Gym",
      "Codeforces EDU",
      "Polygon",
    ]);

    expect(classifySyncError("XML parse error: unrecognized feed root element <html>")).toBe("not_feed");
    expect(classifySyncError("HTTP error: HTTP 404 for https://x/")).toBe("not_found");
    expect(classifySyncError("HTTP error: HTTP 500 for https://x/")).toBe("unavailable");
    expect(classifySyncError("HTTP error: request failed for https://x/: timed out reading response")).toBe("timeout");
    expect(classifySyncError(null)).toBe("other");
  });

  test("sidebar groups categories by source and picks a default view", () => {
    const entry = (id: string, source: string | null, custom = false): NavEntry => ({
      ...gridEntryFor(id),
      source_id: source,
      source_name: source ? { zh: `源 ${source}`, en: `Source ${source}` } : null,
      is_custom: custom,
    });
    const group = (id: string, entries: NavEntry[]): NavCategoryGroup => ({ id, label: { zh: `类 ${id}`, en: id }, order: 0, entries });
    const groups = [
      group("a1", [entry("x", "A"), entry("y", "A")]),
      group("a2", [entry("z", "A")]),
      group("b1", [entry("w", "B")]),
      group("empty", []),
      group("custom", [entry("mine", null, true)]),
    ];
    const sidebar = buildNavSidebar(groups, "zh-CN", "个人条目");
    expect(sidebar.map((s) => [s.label, s.count, s.categories.map((c) => c.id)])).toEqual([
      ["源 A", 3, ["a1", "a2"]],
      ["源 B", 1, ["b1"]],
      ["个人条目", 1, ["custom"]],
    ]);
    expect(sidebar[2].categories[0].label).toBe("个人条目");
    expect(defaultNavSelection(1, groups)).toBe(NAV_PINNED);
    expect(defaultNavSelection(0, groups)).toBe("a1");
    expect(defaultNavSelection(0, [])).toBeNull();
  });

  test("tables fold the note, then the description, when the pane is narrow", () => {
    const cols = resolveNavTableColumns(
      {
        id: "g",
        label: "G",
        order: 0,
        layout: "table",
        entries: [{ ...gridEntryFor("q"), copy_value: "1", meta: "m", description: "d", note: "n" }],
      },
      "zh-CN",
    );
    const full = navTableRequiredWidth(cols);
    expect(fitNavTableColumns(cols, full).folded).toEqual({ description: false, note: false });
    const noNote = fitNavTableColumns(cols, full - 1);
    expect([noNote.showDescription, noNote.showNote, noNote.folded]).toEqual([true, false, { description: false, note: true }]);
    const narrow = fitNavTableColumns(cols, 600);
    expect([narrow.showCopy, narrow.showMeta, narrow.showDescription, narrow.showNote]).toEqual([true, true, false, false]);
    expect(fitNavTableColumns(cols, undefined)).toBe(cols);
  });
});

function gridEntryFor(title: string): NavEntry {
  return {
    id: title,
    category: "oj",
    category_label: "OJ",
    title,
    url: "https://example.com/",
    description: "",
    tags: [],
    sort_order: 0,
    is_pinned: false,
    is_custom: false,
  };
}

function makeBoardContest(partial: Partial<BoardContestSummary> & Pick<BoardContestSummary, "id" | "title">): BoardContestSummary {
  return {
    source_id: "xcpcio:1",
    year: 2025,
    start_time: 1740000000,
    duration_seconds: 18000,
    frozen_seconds: 3600,
    problem_count: 13,
    meta: {
      id: partial.id,
      source_id: partial.source_id ?? "xcpcio:1",
      title: partial.title,
      year: partial.year ?? 2025,
      duration_seconds: 18000,
      frozen_seconds: 3600,
      problem_count: 13,
      problem_labels: ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M"],
      penalty_minutes: 20,
    },
    data_cached_at: null,
    is_cached: false,
    ...partial,
  };
}

describe("Phase 9B Boards & Local VP logic", () => {
  test("classifies board source kinds and refreshability", () => {
    expect(isBoardSourceKind("xcpcio_board")).toBe(true);
    expect(isBoardSourceKind("clics_board")).toBe(true);
    expect(isBoardSourceKind("srk_board")).toBe(true);
    expect(isBoardSourceKind("local_board")).toBe(true);
    expect(isBoardSourceKind("plugin_board")).toBe(true);
    expect(isBoardSourceKind("feed_url")).toBe(false);
    expect(isPluginSourceKind("plugin_board")).toBe(true);

    const localSrc = makeSource({ id: "local:1", kind: "local_board", name: "Local" });
    const xcpcioSrc = makeSource({ id: "xcpcio:1", kind: "xcpcio_board", name: "XCPCIO" });
    expect(hasRefreshableBoardSources([localSrc])).toBe(false);
    expect(hasRefreshableBoardSources([localSrc, xcpcioSrc])).toBe(true);
  });

  test("filters board contests by query (incl. group and short name), year, and cache state", () => {
    const list = [
      makeBoardContest({ id: "c1", title: "ICPC Nanjing 2025", year: 2025, is_cached: true }),
      makeBoardContest({ id: "c2", title: "CCPC Harbin 2024", year: 2024, is_cached: false }),
      makeBoardContest({ id: "c3", title: "Zhejiang Provincial 2025", year: 2025, is_cached: true }),
    ];
    list[2].meta = { ...list[2].meta, group: ["省赛", "浙江省赛"], short_title: "2025 浙江" };

    expect(extractBoardYears(list)).toEqual([2025, 2024]);
    expect(filterBoardContests(list, { year: 2025 }).map((c) => c.id)).toEqual(["c1", "c3"]);
    expect(filterBoardContests(list, { query: "浙江省赛" }).map((c) => c.id)).toEqual(["c3"]);
    expect(filterBoardContests(list, { query: "nanjing" }).map((c) => c.id)).toEqual(["c1"]);
    expect(filterBoardContests(list, { cachedOnly: true }).map((c) => c.id)).toEqual(["c1", "c3"]);
  });

  test("formats VP clocks, run timestamps, solve rates, and problem cells", () => {
    expect(formatClockHms(18000)).toBe("05:00:00");
    expect(formatClockHms(3661)).toBe("01:01:01");
    expect(formatClockHms(-10)).toBe("00:00:00");
    expect(vpRemainingSeconds(3600, 18000)).toBe(14400);
    expect(vpRemainingSeconds(20000, 18000)).toBe(0);
    expect(formatRunTimestamp(2520)).toBe("42'");
    expect(formatSolveRate(0.426)).toBe("43%");
    expect(resolveProblemLabels(undefined, 4)).toEqual(["A", "B", "C", "D"]);

    expect(
      formatBoardCellPrimary({
        problem_index: 0,
        status: "first_blood",
        attempts: 1,
        pending_attempts: 0,
        is_first_blood: true,
      }),
    ).toBe("+");
    expect(
      formatBoardCellPrimary({
        problem_index: 1,
        status: "accepted",
        attempts: 3,
        pending_attempts: 0,
        is_first_blood: false,
      }),
    ).toBe("+2");
    expect(
      formatBoardCellPrimary({
        problem_index: 2,
        status: "attempted",
        attempts: 2,
        pending_attempts: 0,
        is_first_blood: false,
      }),
    ).toBe("-2");
    expect(
      formatBoardCellPrimary({
        problem_index: 3,
        status: "frozen",
        attempts: 1,
        pending_attempts: 2,
        is_first_blood: false,
      }),
    ).toBe("?3");
  });

  test("enforces anti-spoiler guard during active VP and unlocks once finished", () => {
    const activeSession = { ended_at: null, elapsed_seconds: 15000, apply_freeze: true };
    expect(
      isVpStandingsSpoilerSafe(activeSession, { cutoff_seconds: 15000, duration_seconds: 18000, is_frozen: true }),
    ).toBe(true);
    // Rejects standings whose cutoff is ahead of elapsed_seconds
    expect(
      isVpStandingsSpoilerSafe(activeSession, { cutoff_seconds: 18000, duration_seconds: 18000, is_frozen: true }),
    ).toBe(false);
    // Rejects unfrozen standings inside the final hour when apply_freeze is true
    expect(
      isVpStandingsSpoilerSafe(activeSession, { cutoff_seconds: 15000, duration_seconds: 18000, is_frozen: false }),
    ).toBe(false);

    // Finished sessions allow unfrozen final standings
    const finishedSession = { ended_at: 1750000000, elapsed_seconds: 18000, apply_freeze: true };
    expect(isVpFinished(finishedSession)).toBe(true);
    expect(
      isVpStandingsSpoilerSafe(finishedSession, { cutoff_seconds: 18000, duration_seconds: 18000, is_frozen: false }),
    ).toBe(true);
  });

  test("folds warmups under their contest and builds the browse tree from the sources' groups", () => {
    expect(boardDisplayTitle("第 12 届 CCPC 中国大学生程序设计竞赛厦门站 - 正式赛")).toBe("第 12 届 CCPC 中国大学生程序设计竞赛厦门站");
    expect(boardDisplayTitle("第十八届四川省大学生程序设计竞赛")).toBe("第十八届四川省大学生程序设计竞赛");
    expect(isWarmupContest({ id: "x::ccpc/12th/xiamen-warmup", title: "厦门站 - 热身赛" })).toBe(true);
    expect(isWarmupContest({ id: "x::ccpc/12th/xiamen", title: "厦门站 - 正式赛" })).toBe(false);

    const withWarmups = [
      makeBoardContest({ id: "s::ccpc/12th/xiamen", title: "CCPC 厦门站 - 正式赛", year: 2026, start_time: 300 }),
      makeBoardContest({ id: "s::ccpc/12th/xiamen-warmup", title: "CCPC 厦门站 - 热身赛", year: 2026, start_time: 200 }),
      makeBoardContest({ id: "s::prov/2026/shanghai", title: "2026 上海市赛", year: 2026, start_time: 500 }),
      makeBoardContest({ id: "s::prov/2026/shanghai-warmup", title: "2026 上海市赛 热身赛", year: 2026, start_time: 400 }),
      makeBoardContest({ id: "s::lonely-warmup", title: "孤立热身赛", year: 2025, start_time: 100 }),
      makeBoardContest({ id: "s::undated", title: "Undated Cup", year: null }),
    ];
    const paired = pairBoardWarmups(withWarmups);
    expect(paired.map((e) => [e.contest.id, e.warmup?.id ?? null])).toEqual([
      ["s::ccpc/12th/xiamen", "s::ccpc/12th/xiamen-warmup"],
      ["s::prov/2026/shanghai", "s::prov/2026/shanghai-warmup"],
      ["s::lonely-warmup", null],
      ["s::undated", null],
    ]);
    // No group: 「其他 › 开赛年份」, newest year first, the undated one last; newest contest first.
    const fallback = buildBoardTree(paired, "其他", "未注明年份");
    expect(fallback.map((tab) => tab.key)).toEqual(["其他"]);
    expect(fallback[0].sections.map((sec) => sec.label)).toEqual(["2026", "2025", "未注明年份"]);
    expect(fallback[0].sections[0].entries.map((e) => e.contest.id)).toEqual(["s::prov/2026/shanghai", "s::ccpc/12th/xiamen"]);
    expect(boardGroupPath({ year: null, meta: paired[0].contest.meta }, "Other", "Undated")).toEqual({ type: "Other", section: "Undated", fallback: true });

    // Groups from the sources: fixed type order first, then by the sources' order; sections in
    // the sources' order; same-named types and sections from two sources merge, nothing deduplicated.
    const grouped = (id: string, group: string[], order: number, extra: Partial<BoardContestSummary> = {}, short?: string) => {
      const c = makeBoardContest({ id, title: `${id} 正式赛`, source_id: id.slice(0, 1), ...extra });
      c.meta = { ...c.meta, group, index_order: order, short_title: short };
      return c;
    };
    const tree = buildBoardTree(
      pairBoardWarmups([
        grouped("a::ucup", ["Universal Cup", "Season 3"], 0, { start_time: 10 }),
        grouped("a::bj", ["省赛", "北京市赛"], 1, { start_time: 10 }),
        grouped("a::hb", ["省赛", "河北省赛"], 2, { start_time: 10 }),
        grouped("a::icpc-xa", ["ICPC", "ICPC 2026 (51st)"], 3, { start_time: 30 }, "西安站"),
        grouped("a::icpc-old", ["ICPC", "ICPC 2025 (50th)"], 4, { start_time: 5 }),
        grouped("b::icpc-nj", ["ICPC", "ICPC 2026 (51st)"], 0, { start_time: 40 }, "南京站"),
        grouped("b::icpc-xa", ["ICPC", "ICPC 2026 (51st)"], 1, { start_time: 30 }, "西安站"),
        grouped("a::ccpc", ["CCPC"], 5, { start_time: 10 }),
        makeBoardContest({ id: "a::loose", title: "Loose Cup", year: 2024 }),
      ]),
      "其他",
      "未注明年份",
    );
    expect(BOARD_TYPE_ORDER.slice(0, 2)).toEqual(["ICPC", "CCPC"]);
    expect(tree.map((tab) => tab.key)).toEqual(["ICPC", "CCPC", "省赛", "Universal Cup", "其他"]);
    const icpc = tree[0];
    expect(icpc.count).toBe(4);
    expect(icpc.sections.map((sec) => sec.label)).toEqual(["ICPC 2026 (51st)", "ICPC 2025 (50th)"]);
    expect(icpc.sections[0].entries.map((e) => e.contest.id)).toEqual(["b::icpc-nj", "a::icpc-xa", "b::icpc-xa"]);
    expect(tree[1].sections.map((sec) => sec.label)).toEqual([null]);
    expect(tree[2].sections.map((sec) => sec.label)).toEqual(["北京市赛", "河北省赛"]);

    // Two sources' lists interleave by each one's own order (not one source wholly first).
    const merged = buildBoardTree(
      pairBoardWarmups([
        grouped("a::bj", ["省赛", "北京市赛"], 300),
        grouped("a::ln", ["省赛", "辽宁省赛"], 301),
        grouped("a::sh", ["省赛", "上海市赛"], 302),
        grouped("b::ln", ["省赛", "辽宁省赛"], 2),
        grouped("b::sh", ["省赛", "上海市赛"], 3),
      ]),
      "其他",
      "未注明年份",
    );
    expect(merged[0].sections.map((sec) => sec.label)).toEqual(["北京市赛", "辽宁省赛", "上海市赛"]);
    expect(tree[4].sections.map((sec) => sec.label)).toEqual(["2024"]);

    expect(boardShortName(icpc.sections[0].entries[0].contest)).toBe("南京站");

    // Row dates: `MM-DD` under a section named by its year, the full date under a province.
    expect(boardRowDate({ start_time: 1795838400, year: 2026 }, "ICPC 2026 (51st)")).toMatch(/^\d{2}-\d{2}$/);
    expect(boardRowDate({ start_time: 1795838400, year: 2026 }, "北京市赛")).toMatch(/^2026-\d{2}-\d{2}$/);
    expect(boardRowDate({ start_time: null, year: 2016 }, "北京市赛")).toBe("2016");
    expect(boardShortName(icpc.sections[1].entries[0].contest)).toBe("a::icpc-old");
    expect(formatContestMonthDay(null)).toBe("");
    expect(formatContestMonthDay(1795838400)).toMatch(/^\d{2}-\d{2}$/);
  });

  test("formats compact tries/min cells, computes VP progress freeze segment, and filters official rows", () => {
    expect(
      formatBoardCellCompact({
        problem_index: 0,
        status: "first_blood",
        attempts: 1,
        pending_attempts: 0,
        ac_time_minutes: 9,
        is_first_blood: true,
      }),
    ).toBe("1/9");
    expect(
      formatBoardCellCompact({
        problem_index: 1,
        status: "accepted",
        attempts: 2,
        pending_attempts: 0,
        ac_time_minutes: 114,
        is_first_blood: false,
      }),
    ).toBe("2/114");
    expect(
      formatBoardCellCompact({
        problem_index: 2,
        status: "attempted",
        attempts: 3,
        pending_attempts: 0,
        is_first_blood: false,
      }),
    ).toBe("-3");
    expect(
      formatBoardCellCompact({
        problem_index: 3,
        status: "frozen",
        attempts: 1,
        pending_attempts: 1,
        is_first_blood: false,
      }),
    ).toBe("2?");

    // Progress bar with 1h freeze on 5h contest (last 20%)
    const beforeFreeze = computeVpProgress(7200, 18000, 3600, true);
    expect(Math.abs(beforeFreeze.elapsedRatio - 0.4) < 1e-6).toBe(true);
    expect(Math.abs(beforeFreeze.freezeStartRatio - 0.8) < 1e-6).toBe(true);
    expect(Math.abs(beforeFreeze.freezeWidthRatio - 0.2) < 1e-6).toBe(true);
    expect(beforeFreeze.inFreezeWindow).toBe(false);

    const insideFreeze = computeVpProgress(15000, 18000, 3600, true);
    expect(insideFreeze.inFreezeWindow).toBe(true);

    const freezeDisabled = computeVpProgress(15000, 18000, 3600, false);
    expect(freezeDisabled.freezeWidthRatio).toBe(0);
    expect(freezeDisabled.inFreezeWindow).toBe(false);

    expect(formatContestDuration(18000, "zh-CN")).toBe("5 小时");
    expect(formatContestDuration(18000, "en")).toBe("5h");

    // OKLCH cell & header palette produce valid hex/rgba strings in both light & dark themes
    const fbLight = standingsCellPalette(
      { problem_index: 0, status: "first_blood", attempts: 1, pending_attempts: 0, is_first_blood: true },
      false,
    );
    expect(fbLight.bg).toMatch(/^#[0-9A-F]{6}$/);
    expect(fbLight.fg).toMatch(/^#[0-9A-F]{6}$/);

    // Official-only filter excludes unofficial real teams but always preserves virtual rows
    const mockRows: BoardRow[] = [
      { rank: 1, official_rank: 1, school_rank: 1, is_unofficial: false, team_id: "o1", team_name: "Official", is_virtual: false, solved: 5, penalty_minutes: 300, last_ac_seconds: 5000, cells: [] },
      { rank: 2, official_rank: null, school_rank: null, is_unofficial: true, team_id: "u1", team_name: "Star", is_virtual: false, solved: 4, penalty_minutes: 200, last_ac_seconds: 4000, cells: [] },
      { rank: 3, official_rank: 2, school_rank: null, is_unofficial: true, team_id: "vp", team_name: "My Team", is_virtual: true, solved: 3, penalty_minutes: 150, last_ac_seconds: 3000, cells: [] },
    ];
    expect(filterStandingsRows(mockRows, false).map((r) => r.team_id)).toEqual(["o1", "u1", "vp"]);
    expect(filterStandingsRows(mockRows, true).map((r) => r.team_id)).toEqual(["o1", "vp"]);

    // Issue #11: team/school search matches team name OR organization (never AND)
    const searchRows: BoardRow[] = [
      { ...mockRows[0], team_id: "t1", team_name: "PERFECT GIRL", organization: "清华大学", is_unofficial: false },
      { ...mockRows[0], team_id: "t2", team_name: "至亮之焰+", organization: "浙江大学", is_unofficial: false },
      { ...mockRows[0], team_id: "t3", team_name: "未名湖畔", organization: "北京大学", is_unofficial: false },
      { ...mockRows[0], team_id: "t4", team_name: "镇北皇", organization: "北京邮电大学", is_unofficial: false },
      { ...mockRows[1], team_id: "t5", team_name: "北大打星队", organization: "北京大学", is_unofficial: true },
    ];
    expect(filterStandingsRows(searchRows, true, "P").map((r) => r.team_id)).toEqual(["t1"]);
    expect(filterStandingsRows(searchRows, true, "之").map((r) => r.team_id)).toEqual(["t2"]);
    expect(filterStandingsRows(searchRows, true, "北京").map((r) => r.team_id)).toEqual(["t3", "t4"]);
    expect(filterStandingsRows(searchRows, false, "北京").map((r) => r.team_id)).toEqual(["t3", "t4", "t5"]);
    expect(filterStandingsRows(searchRows, true, "北").map((r) => r.team_id)).toEqual(["t3", "t4"]);
    expect(filterStandingsRows(searchRows, true, "清华 perfect").map((r) => r.team_id)).toEqual(["t1"]);
    expect(filterStandingsRows(searchRows, true, "不存在的队").map((r) => r.team_id)).toEqual([]);

    // One rank column: overall rank, or official rank while 「仅正式队」 is on
    // One rank column: star teams `*`, everyone else (the VP row too) the official rank
    expect(displayRank(mockRows[0])).toBe("1");
    expect(displayRank(mockRows[1])).toBe("*");
    expect(displayRank(mockRows[2])).toBe("2");
    expect(displayRank({ ...mockRows[0], rank: 4, official_rank: null })).toBe("4");
    expect(displayRank({ ...mockRows[0], rank: null, official_rank: null })).toBe("—");

    // Medal cutoff lines go under the last official medalist of each tier
    const medalRows: BoardRow[] = [
      { ...mockRows[0], team_id: "g1", medal: "gold" },
      { ...mockRows[0], team_id: "g2", medal: "gold" },
      { ...mockRows[1], team_id: "star", medal: "silver" },
      { ...mockRows[0], team_id: "s1", medal: "silver" },
      { ...mockRows[0], team_id: "n1", medal: null },
    ];
    expect([...medalCutoffIndices(medalRows).entries()]).toEqual([
      [1, "gold"],
      [3, "silver"],
    ]);
  });

  test("renders one rank column, star ranks, medal line, official-only toggle, and reactive <If> VP transition", async () => {
    const app = await open("./infoBoardTestHarness.tsx", {
      width: 900,
      height: 600,
      platform: "linux",
    });

    await app.waitFor("id:harness-board-root");
    expect(app.accessibility("id:board-col-rank")).not.toBeNull();
    expect(app.accessibility("id:board-medal-line-gold")).not.toBeNull();

    const texts = app.texts();
    expect(texts).toContain("#");
    expect(texts).not.toContain("R#");
    expect(texts).not.toContain("S#");
    expect(texts).toContain("*");
    expect(texts).not.toContain("打星");
    expect(texts).toContain("1/9");
    expect(texts).toContain("2/114");
    expect(texts).toContain("-2");
    expect(texts).toContain("1?");
    expect(app.accessibility("id:board-row-t2")).not.toBeNull();

    // Pressing a team row selects it (opens its timeline in the board view)
    await app.press("id:board-row-t3");
    await app.waitUntil(() => app.texts().includes("Picked: t3"));

    // Toggle official-only hides unofficial team t2
    await app.press("id:harness-toggle-official");
    await app.waitUntil(() => app.accessibility("id:board-row-t2") === null);
    expect(app.accessibility("id:board-row-t1")).not.toBeNull();
    expect(app.accessibility("id:board-row-t3")).not.toBeNull();

    // Reactive <If> VP transition immediately mounts VP view and returns on back
    await app.press("id:harness-start-vp");
    await app.waitFor("id:harness-vp-mounted");
    expect(app.texts()).toContain("VP Active: vp-session-1");

    await app.press("id:harness-vp-back");
    await app.waitFor("id:harness-board-root");
  });

  test("has complete zh-CN and en i18n coverage for Phase 9B board & VP and Phase 10.5 schedule keys", () => {
    const keys = Object.keys(zhCN).filter(
      (k) =>
        k.startsWith("info.board.") ||
        k.startsWith("info.vp.") ||
        k.startsWith("info.schedule.") ||
        k === "info.tab.board" ||
        k === "palette.action.infoBoard",
    );
    expect(keys.length).toBeGreaterThan(70);
    for (const k of keys) {
      const zhVal = zhCN[k as keyof typeof zhCN];
      const enVal = en[k as keyof typeof en];
      expect(zhVal).toBeTruthy();
      expect(enVal).toBeTruthy();
      // Anti-pattern guard: no `·` or `|` separators in UI strings
      expect(zhVal.includes("·")).toBe(false);
      expect(enVal.includes("·")).toBe(false);
      expect(zhVal.includes("|")).toBe(false);
      expect(enVal.includes("|")).toBe(false);
    }
  });

  test("S9 boardTypeDisplay maps Universal Cup to UCup with full-name tooltip", () => {
    expect(boardTypeDisplay("Universal Cup")).toEqual({ label: "UCup", tooltip: "Universal Cup" });
    expect(boardTypeDisplay("ICPC")).toEqual({ label: "ICPC" });
    expect(boardTypeDisplay("省赛")).toEqual({ label: "省赛" });
  });

  test("B17 boardColumnWidth computes deterministic fixed column width", () => {
    expect(boardColumnWidth(0, 2)).toBeUndefined();
    const w2 = boardColumnWidth(800, 2);
    expect(typeof w2).toBe("number");
    expect(w2!).toBeGreaterThan(300);
    const w3 = boardColumnWidth(1100, 3);
    expect(typeof w3).toBe("number");
    expect(w3!).toBeGreaterThan(300);
  });

  test("S11 schedule formatting helpers and reminder preference", () => {
    const dtZh = formatScheduleDateTime(1733745900, false);
    const dtEn = formatScheduleDateTime(1733745900, true);
    expect(dtZh).toMatch(/^周[日一二三四五六] \d{2}-\d{2} \d{2}:\d{2}$/);
    expect(dtEn).toMatch(/^(Sun|Mon|Tue|Wed|Thu|Fri|Sat) \d{2}-\d{2} \d{2}:\d{2}$/);

    expect(schedulePlatformBadge("codeforces").short).toBe("CF");
    expect(schedulePlatformBadge("atcoder").short).toBe("AT");

    const now = 1_700_000_000;
    expect(formatScheduleCountdown(now + 5 * 3600, now, false)).toBe("还有 5 小时");
    expect(formatScheduleCountdown(now + 5 * 3600, now, true)).toBe("in 5h");
    expect(formatScheduleCountdown(now + 48 * 3600, now, false)).toBe("还有 2 天");
    expect(formatScheduleCountdown(now + 25 * 60, now, false)).toBe("还有 25 分钟");

    // R6②: running schedule rows show plain right-aligned remaining time (no solid pill).
    expect(formatScheduleRunningRemaining(now + 2 * 86400 + 3600, now, false)).toBe("剩余 2 天");
    expect(formatScheduleRunningRemaining(now + 2 * 86400 + 3600, now, true)).toBe("2d left");
    expect(formatScheduleRunningRemaining(now + 5400, now, false)).toBe("剩余 1:30");
    expect(formatScheduleRunningRemaining(now + 5400, now, true)).toBe("1:30 left");

    // R4: VP remaining time outside live scoreboard uses h:mm (no seconds).
    expect(formatVpRemainingHm(17295)).toBe("4:48");
    expect(formatVpRemainingHm(0)).toBe("0:00");

    expect(scheduleReminderMinutes()).toBe(DEFAULT_SCHEDULE_REMINDER_MINUTES);
    setScheduleReminderMinutes(30);
    expect(scheduleReminderMinutes()).toBe(30);
    setScheduleReminderMinutes(DEFAULT_SCHEDULE_REMINDER_MINUTES);
    clearAllScheduleReminders();
  });

  test("Live VP regression: mounting unfinished VpView does not infinite-loop reactive effects", async () => {
    await using app = await open("./infoVpLiveTestHarness.tsx", {
      width: 900,
      height: 600,
      platform: "linux",
    });

    await app.waitFor("id:vp-view");
    await app.waitFor("id:vp-pinned-row");
    // B40: Freeze window on the live VP progress bar must use neutral gray (not brand light blue)
    // while maintaining subtle contrast against the track.
    expect(app.shows("id:vp-progress-bar")).toBe(true);
    expect(app.shows("id:vp-progress-freeze-segment")).toBe(true);
    const trackBg = app.viewStyle("id:vp-progress-bar")?.backgroundColor ?? "";
    const freezeBg = app.viewStyle("id:vp-progress-freeze-segment")?.backgroundColor ?? "";
    expect(freezeBg).toMatch(/^#[0-9a-f]{8}$/i);
    expect(freezeBg.toLowerCase()).not.toBe(trackBg.toLowerCase());
    const r = Number.parseInt(freezeBg.slice(1, 3), 16);
    const g = Number.parseInt(freezeBg.slice(3, 5), 16);
    const b = Number.parseInt(freezeBg.slice(5, 7), 16);
    expect(Math.max(r, g, b) - Math.min(r, g, b)).toBeLessThanOrEqual(8);

    // Allow several frames / microtasks to pass; effect must not re-fire in a loop.
    await new Promise((r) => setTimeout(r, 150));
    const countText = app.texts().find((s) => s.startsWith("calls:")) ?? "";
    expect(countText).toBe("calls:1/1");
  });

  test("B33/B39: stripEmptyInlineCode removes empty code nodes, bare double-backticks, and duplicate CJK punctuation", () => {
    const cleaned = stripEmptyInlineCode([
      {
        type: "paragraph",
        content: [
          { type: "text", text: "统一体检编译器、``、预编译头、" },
          { type: "code", code: "" },
          { type: "text", text: "、构建脚本，" },
          { type: "code", code: "   " },
          { type: "text", text: "，以及 " },
          { type: "code", code: "<bits/stdc++.h>" },
          { type: "text", text: "；``；省略…``…和破折—``—保持原样" },
          { type: "strong", content: [{ type: "code", code: " " }, { type: "text", text: "保留" }] },
        ],
      },
    ]);
    const serialized = JSON.stringify(cleaned);
    expect(serialized).not.toContain("``");
    expect(serialized).not.toContain('"code":""');
    expect(serialized).not.toContain('"code":"   "');
    expect(serialized).not.toContain('"code":" "');
    expect(serialized).not.toContain("、、");
    expect(serialized).not.toContain("，，");
    expect(serialized).not.toContain("；；");
    expect(serialized).toContain("统一体检编译器、预编译头、");
    expect(serialized).toContain("构建脚本，");
    expect(serialized).toContain("省略……和破折——保持原样");
    expect(serialized).toContain("<bits/stdc++.h>");
    expect(serialized).toContain("保留");
  });
});
