// Pure logic for Info Hub: JSON parsing, source classification, relative timestamps,
// safe URL validation, and cleaned Markdown block/inline tokenization for the reader.

import type { JsonReportResultJs } from "xcpc-workstation/native";
import { resolveLocalized, type Locale } from "../i18n";
import type {
  BoardContestSummary,
  BoardProblemCell,
  BoardRow,
  BoardStandings,
  InfoSource,
  NavCategoryGroup,
  NavEntry,
  SourceKind,
  VpSession,
} from "./types";

export function parseInfoReport<T>(res: JsonReportResultJs | undefined | null, fallback: T): T {
  if (!res || !res.ok || !res.reportJson) return fallback;
  try {
    return JSON.parse(res.reportJson) as T;
  } catch {
    return fallback;
  }
}

export function isFeedSourceKind(kind: SourceKind): boolean {
  return kind === "feed_url" || kind === "declarative_feed" || kind === "plugin_feed";
}

export function isNavSourceKind(kind: SourceKind): boolean {
  return kind === "nav_url" || kind === "plugin_nav";
}

export function isPluginSourceKind(kind: SourceKind): boolean {
  return kind === "plugin_feed" || kind === "plugin_nav" || kind === "plugin_board";
}

export function isBoardSourceKind(kind: SourceKind): boolean {
  return (
    kind === "xcpcio_board" ||
    kind === "clics_board" ||
    kind === "srk_board" ||
    kind === "local_board" ||
    kind === "plugin_board"
  );
}

export function isRefreshableBoardSourceKind(kind: SourceKind): boolean {
  return kind === "xcpcio_board" || kind === "clics_board" || kind === "srk_board" || kind === "plugin_board";
}

export function isNativeSource(src: InfoSource): boolean {
  return !src.plugin_id && !isPluginSourceKind(src.kind);
}

export function hasEnabledFeedSources(sources: readonly InfoSource[]): boolean {
  return sources.some((s) => s.enabled && isFeedSourceKind(s.kind));
}

export function hasEnabledNavSources(sources: readonly InfoSource[]): boolean {
  return sources.some((s) => s.enabled && isNavSourceKind(s.kind));
}

export function hasEnabledBoardSources(sources: readonly InfoSource[]): boolean {
  return sources.some((s) => s.enabled && isBoardSourceKind(s.kind));
}

/** Directory sources a refresh can change: remote / local manifests (plugin packs are static). */
export function hasRefreshableNavSources(sources: readonly InfoSource[]): boolean {
  return sources.some((s) => s.enabled && s.kind === "nav_url");
}

import { formatRelativeTime } from "../format";
import { isSafeExternalUrl } from "../markdown";

export { formatRelativeTime, isSafeExternalUrl };

export function hasRefreshableBoardSources(sources: readonly InfoSource[]): boolean {
  return sources.some((s) => s.enabled && isRefreshableBoardSourceKind(s.kind));
}

/**
 * Whether the active Info Hub tab has content/sources and should show its top-bar actions
 * instead of deferring to the empty-state CTAs.
 */
export function hasInfoTabContent(
  tab: "schedule" | "board" | "wiki" | "feed" | "nav",
  sources: readonly InfoSource[],
  navHasEntries: boolean,
): boolean {
  if (tab === "feed") return hasEnabledFeedSources(sources);
  if (tab === "board") return hasEnabledBoardSources(sources);
  if (tab === "nav") return navHasEntries || hasEnabledNavSources(sources);
  return true;
}

export function extractUrlHost(raw: string): string {
  const m = raw.trim().match(/^https?:\/\/([^/?#]+)/i);
  return m ? m[1] : raw.trim();
}

export function formatAbsoluteDateTime(unixSecs: number | null | undefined): string {
  if (unixSecs == null || !Number.isFinite(unixSecs) || unixSecs <= 0) return "";
  const d = new Date(unixSecs * 1000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  return `${y}-${m}-${day} ${hh}:${mm}`;
}

export function formatTtlMinutes(ttlSeconds: number, loc: "zh-CN" | "en"): string {
  const mins = Math.max(1, Math.round(ttlSeconds / 60));
  if (mins >= 60 && mins % 60 === 0) {
    const hours = mins / 60;
    return loc === "zh-CN" ? `${hours} 小时` : `${hours}h`;
  }
  return loc === "zh-CN" ? `${mins} 分钟` : `${mins}m`;
}

// ── Directory Table Layout, Search & Custom Entry Helpers ────────────────────

export interface NavTableColumns {
  showCopy: boolean;
  showMeta: boolean;
  showDescription: boolean;
  showNote: boolean;
  /** Columns that have content but do not fit the width; they move into the row's detail. */
  folded?: { description: boolean; note: boolean };
  labels: {
    name: string;
    copy: string;
    meta: string;
    description: string;
    note: string;
  };
}

/**
 * Resolves visible columns and localized headers for a `layout = "table"` directory category.
 * Optional columns (`copy`, `meta`, `description`, `note`) are automatically hidden when empty
 * across all rows in the category.
 */
export function resolveNavTableColumns(group: NavCategoryGroup, loc: "zh-CN" | "en"): NavTableColumns {
  const zh = loc === "zh-CN";
  const entries = group.entries;
  const showCopy = entries.some((e) => Boolean(e.copy_value && e.copy_value.trim().length > 0));
  const showMeta = entries.some((e) => resolveLocalized(e.meta, loc).trim().length > 0);
  const showDescription = entries.some((e) => resolveLocalized(e.description, loc).trim().length > 0);
  const showNote = entries.some((e) => resolveLocalized(e.note, loc).trim().length > 0);

  const customLabels = group.column_labels;
  return {
    showCopy,
    showMeta,
    showDescription,
    showNote,
    labels: {
      name: zh ? "名称" : "Name",
      copy: resolveLocalized(customLabels?.copy, loc).trim() || (zh ? "标识" : "Code"),
      meta: resolveLocalized(customLabels?.meta, loc).trim() || (zh ? "归属" : "Affiliation"),
      description: zh ? "描述" : "Description",
      note: resolveLocalized(customLabels?.note, loc).trim() || (zh ? "备注" : "Note"),
    },
  };
}

/** Minimum column widths of a directory table, shared by the layout and `fitNavTableColumns`. */
export const NAV_TABLE_MIN = { name: 140, copy: 156, meta: 90, description: 160, note: 120 } as const;
/** Fixed parts of a table row: horizontal padding, chevron slot, actions slot, column gap. */
export const NAV_TABLE_FIXED = { padX: 12, chevron: 16, actions: 76, gap: 12 } as const;

/** Width a table needs to show the given columns at their minimum widths. */
export function navTableRequiredWidth(cols: Pick<NavTableColumns, "showCopy" | "showMeta" | "showDescription" | "showNote">): number {
  const shown: number[] = [NAV_TABLE_MIN.name];
  if (cols.showCopy) shown.push(NAV_TABLE_MIN.copy);
  if (cols.showMeta) shown.push(NAV_TABLE_MIN.meta);
  if (cols.showDescription) shown.push(NAV_TABLE_MIN.description);
  if (cols.showNote) shown.push(NAV_TABLE_MIN.note);
  const items = shown.length + 2; // chevron and actions slots
  const f = NAV_TABLE_FIXED;
  return 2 * f.padX + f.chevron + f.actions + shown.reduce((a, b) => a + b, 0) + (items - 1) * f.gap;
}

/**
 * Fits a table into `width`: when the columns do not fit, the note and then the description
 * column fold into the expandable row detail instead of overflowing the pane.
 */
export function fitNavTableColumns(cols: NavTableColumns, width: number | undefined): NavTableColumns {
  if (width === undefined || width <= 0) return cols;
  let next: NavTableColumns = { ...cols, folded: { description: false, note: false } };
  if (navTableRequiredWidth(next) <= width) return next;
  if (next.showNote) next = { ...next, showNote: false, folded: { ...next.folded!, note: true } };
  if (navTableRequiredWidth(next) <= width) return next;
  if (next.showDescription) next = { ...next, showDescription: false, folded: { ...next.folded!, description: true } };
  return next;
}

/** Client-side instant search matcher covering title, description, URL, tags, copy_value, copy_label, meta, note, detail. */
export function matchesNavQuery(entry: NavEntry, rawQuery: string, loc: "zh-CN" | "en"): boolean {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return true;
  const haystacks = [
    entry.title,
    entry.url ?? "",
    entry.copy_value ?? "",
    resolveLocalized(entry.copy_label, loc),
    resolveLocalized(entry.description, loc),
    resolveLocalized(entry.meta, loc),
    resolveLocalized(entry.note, loc),
    resolveLocalized(entry.detail, loc),
    ...entry.tags,
  ];
  return haystacks.some((h) => h.toLowerCase().includes(q));
}

/** True when a directory entry has expandable detail fields beyond its title. */
export function hasNavDetailContent(entry: NavEntry, loc: "zh-CN" | "en"): boolean {
  return (
    resolveLocalized(entry.detail, loc).trim().length > 0 ||
    resolveLocalized(entry.description, loc).trim().length > 0 ||
    resolveLocalized(entry.meta, loc).trim().length > 0 ||
    resolveLocalized(entry.note, loc).trim().length > 0 ||
    entry.tags.length > 0
  );
}

export type CustomNavValidationError = "title_required" | "url_or_copy_required" | "url_invalid";

/** Validates custom directory entry form inputs: requires title and at least one of url or copy_value. */
export function validateCustomNavForm(input: {
  title: string;
  url?: string;
  copy_value?: string;
}): CustomNavValidationError | null {
  if (!input.title.trim()) return "title_required";
  const url = (input.url ?? "").trim();
  const copy = (input.copy_value ?? "").trim();
  if (!url && !copy) return "url_or_copy_required";
  if (url && !isSafeExternalUrl(url)) return "url_invalid";
  return null;
}

// ── Site Icons, Grid Geometry & Sync Error Classification ────────────────────

/**
 * Cache key for an entry's icon (`9a-polish.md` S-1): an explicit `https://` icon becomes
 * `img:<url>`, otherwise the entry URL's origin (icons belong to a site, not a page). `null`
 * when the icon is already inline (`data:` URI) or the entry has no web URL.
 */
export function navIconKey(entry: Pick<NavEntry, "icon" | "url">): string | null {
  const icon = entry.icon?.trim();
  if (icon?.startsWith("data:")) return null;
  if (icon?.startsWith("https://")) return `img:${icon}`;
  return siteOriginKey(entry.url);
}

/** `https://host[:port]/` for a web URL, or `null`. */
export function siteOriginKey(raw: string | null | undefined): string | null {
  const m = (raw ?? "").trim().match(/^(https?):\/\/([^/?#]+)/i);
  if (!m) return null;
  return `${m[1].toLowerCase()}://${m[2].toLowerCase()}/`;
}

/** The glyph shown when a site has no icon: first letter or CJK character of the title. */
export function monogramGlyph(title: string): string {
  for (const ch of title.trim()) {
    if (/[\p{L}\p{N}]/u.test(ch)) return ch.toUpperCase();
  }
  return "#";
}

/** A stable hue (0–359) for a monogram, hashed from the site host or title. */
export function monogramHue(seed: string): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h) % 360;
}

/**
 * Column count and exact tile width for the directory grid: tiles never stretch to fill a short
 * last row (`9a-polish.md` B-5), so every row shares the same column lines.
 */
export function navGridGeometry(
  containerWidth: number,
  gap: number,
  minTile: number,
  maxCols = 4,
): { cols: number; tileWidth: number } {
  const w = Math.max(0, containerWidth);
  const cols = Math.max(1, Math.min(maxCols, Math.floor((w + gap) / (minTile + gap))));
  const tileWidth = Math.floor((w - gap * (cols - 1)) / cols);
  return { cols, tileWidth: Math.max(0, tileWidth) };
}

/** One category row of the directory sidebar. */
export interface NavSidebarCategory {
  id: string;
  label: string;
  count: number;
}

/** The categories one source contributes, in display order. */
export interface NavSidebarSource {
  key: string;
  label: string;
  count: number;
  categories: NavSidebarCategory[];
}

/** Sidebar key of the pinned view. */
export const NAV_PINNED = "__pinned__";

/** The source a directory category belongs to; personal entries form their own source. */
export function navGroupSourceKey(group: NavCategoryGroup): string {
  const first = group.entries[0];
  if (!first) return "";
  return first.is_custom ? "__custom__" : (first.source_id ?? "");
}

/**
 * Groups directory categories by source for the sidebar, keeping the Core order (sources by
 * rank, then category order). `customLabel` names personal entries.
 */
export function buildNavSidebar(groups: readonly NavCategoryGroup[], loc: Locale, customLabel: string): NavSidebarSource[] {
  const sources = new Map<string, NavSidebarSource>();
  for (const g of groups) {
    if (g.entries.length === 0) continue;
    const key = navGroupSourceKey(g);
    let src = sources.get(key);
    if (!src) {
      const label = key === "__custom__" ? customLabel : resolveLocalized(g.entries[0].source_name, loc).trim() || key;
      src = { key, label, count: 0, categories: [] };
      sources.set(key, src);
    }
    const label = g.id === "custom" ? customLabel : resolveLocalized(g.label, loc).trim() || g.id;
    src.categories.push({ id: g.id, label, count: g.entries.length });
    src.count += g.entries.length;
  }
  return [...sources.values()];
}

/** The view shown when nothing valid is selected: pinned entries first, else the first category. */
export function defaultNavSelection(pinnedCount: number, groups: readonly NavCategoryGroup[]): string | null {
  if (pinnedCount > 0) return NAV_PINNED;
  return groups.find((g) => g.entries.length > 0)?.id ?? null;
}

export type SyncErrorKind = "not_feed" | "not_found" | "unavailable" | "timeout" | "too_large" | "other";

/** Maps a Core sync error message onto a plain-language reason (`9a-polish.md` P-7). */
export function classifySyncError(message: string | null | undefined): SyncErrorKind {
  const m = (message ?? "").toLowerCase();
  if (!m) return "other";
  if (m.includes("timed out") || m.includes("timeout")) return "timeout";
  if (/http (404|410)\b/.test(m)) return "not_found";
  if (m.includes("payload exceeds")) return "too_large";
  if (/http \d{3}\b/.test(m) || m.includes("request failed") || m.includes("dns") || m.includes("connection")) {
    return "unavailable";
  }
  if (m.includes("xml parse") || m.includes("parse error") || m.includes("json error") || m.includes("toml error") || m.includes("unrecognized feed")) {
    return "not_feed";
  }
  return "other";
}

/** True when a table row has something its columns cannot show: a long `detail` or tags. */
export function hasNavTableDetail(entry: NavEntry, loc: "zh-CN" | "en", folded?: NavTableColumns["folded"]): boolean {
  if (folded?.description && resolveLocalized(entry.description, loc).trim()) return true;
  if (folded?.note && resolveLocalized(entry.note, loc).trim()) return true;
  return resolveLocalized(entry.detail, loc).trim().length > 0 || entry.tags.length > 0;
}

/** Stable ranking for search results: exact title, then title prefix, then title substring, then the rest. */
export function rankNavMatches(entries: readonly NavEntry[], rawQuery: string): NavEntry[] {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return [...entries];
  const rank = (e: NavEntry) => {
    const title = e.title.toLowerCase();
    if (title === q) return 0;
    if (title.startsWith(q)) return 1;
    if (title.includes(q)) return 2;
    return 3;
  };
  return entries
    .map((e, i) => ({ e, i, r: rank(e) }))
    .sort((a, b) => a.r - b.r || a.i - b.i)
    .map((x) => x.e);
}

// ── Phase 9B: Board & Local VP Pure Helpers ──────────────────────────────────

export interface BoardFilterCriteria {
  query?: string;
  year?: number | null;
  cachedOnly?: boolean;
}

/** Filters indexed board contests client-side by keyword (title, id, group, short name), year, and cache state. */
export function filterBoardContests(
  contests: readonly BoardContestSummary[],
  criteria: BoardFilterCriteria,
): BoardContestSummary[] {
  const q = (criteria.query ?? "").trim().toLowerCase();
  return contests.filter((c) => {
    if (criteria.cachedOnly && !c.is_cached) return false;
    if (criteria.year != null && c.year !== criteria.year) return false;
    if (q) {
      const hay = `${c.title} ${c.id} ${(c.meta.group ?? []).join(" ")} ${c.meta.short_title ?? ""} ${c.year ?? ""}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
}

/** Extracts sorted distinct years (descending) from indexed board contests. */
export function extractBoardYears(contests: readonly BoardContestSummary[]): number[] {
  const set = new Set<number>();
  for (const c of contests) {
    if (typeof c.year === "number" && Number.isFinite(c.year)) set.add(c.year);
  }
  return [...set].sort((a, b) => b - a);
}

/** Formats seconds as `HH:MM:SS` (`tabular-nums` friendly). */
export function formatClockHms(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(Number.isFinite(totalSeconds) ? totalSeconds : 0));
  const h = Math.floor(clamped / 3600);
  const m = Math.floor((clamped % 3600) / 60);
  const s = clamped % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

/** Formats submission timestamp (seconds since start) as `H:MM` or `MMm`. */
export function formatRunTimestamp(seconds: number): string {
  const mins = Math.max(0, Math.floor(seconds / 60));
  return `${mins}'`;
}

/** Formats a solve rate `[0, 1]` as a concise percentage string. */
export function formatSolveRate(rate: number): string {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(rate) ? rate : 0));
  return `${Math.round(clamped * 100)}%`;
}

/** Remaining seconds in a VP session, clamped to `[0, durationSeconds]`. */
export function vpRemainingSeconds(elapsedSeconds: number, durationSeconds: number): number {
  const dur = Math.max(0, Math.floor(durationSeconds || 18000));
  const el = Math.max(0, Math.floor(elapsedSeconds || 0));
  return Math.max(0, dur - el);
}

/** Formats remaining seconds as `h:mm` (R4: used everywhere outside the live VP scoreboard). */
export function formatVpRemainingHm(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(Number.isFinite(totalSeconds) ? totalSeconds : 0));
  const h = Math.floor(clamped / 3600);
  const m = Math.floor((clamped % 3600) / 60);
  return `${h}:${String(m).padStart(2, "0")}`;
}

/** True once a VP session has been finished (`ended_at != null`). */
export function isVpFinished(session: Pick<VpSession, "ended_at"> | null | undefined): boolean {
  return session != null && session.ended_at != null;
}

/**
 * Anti-spoiler guard for active VP sessions: verifies that computed standings do not reveal
 * submissions past `session.elapsed_seconds` and honor freeze when inside the freeze window.
 */
export function isVpStandingsSpoilerSafe(
  session: Pick<VpSession, "ended_at" | "elapsed_seconds" | "apply_freeze">,
  standings: Pick<BoardStandings, "cutoff_seconds" | "duration_seconds" | "is_frozen">,
  frozenSeconds = 3600,
): boolean {
  if (isVpFinished(session)) return true;
  if (standings.cutoff_seconds > session.elapsed_seconds) return false;
  const freezeStart = Math.max(0, standings.duration_seconds - frozenSeconds);
  if (session.apply_freeze && session.elapsed_seconds >= freezeStart && frozenSeconds > 0 && !standings.is_frozen) {
    return false;
  }
  return true;
}

/** Formats a scoreboard problem cell's compact primary indicator (`+`, `+2`, `-3`, `?1`, `""`). */
export function formatBoardCellPrimary(cell: BoardProblemCell): string {
  if (cell.status === "accepted" || cell.status === "first_blood") {
    const wrong = Math.max(0, cell.attempts - 1);
    return wrong > 0 ? `+${wrong}` : "+";
  }
  if (cell.status === "frozen") {
    const total = cell.pending_attempts + cell.attempts;
    return total > 0 ? `?${total}` : "?";
  }
  if (cell.status === "attempted") {
    return cell.attempts > 0 ? `-${cell.attempts}` : "-";
  }
  return "";
}

/** Formats a scoreboard problem cell in compact `tries/min` form (`1/9`, `2/114`, `-2`, `2?`, `""`). */
export function formatBoardCellCompact(cell: BoardProblemCell): string {
  if (cell.status === "accepted" || cell.status === "first_blood") {
    const tries = Math.max(1, cell.attempts);
    const mins = cell.ac_time_minutes != null ? Math.max(0, Math.floor(cell.ac_time_minutes)) : 0;
    return `${tries}/${mins}`;
  }
  if (cell.status === "frozen") {
    const total = cell.pending_attempts + cell.attempts;
    return total > 0 ? `${total}?` : "?";
  }
  if (cell.status === "attempted") {
    return cell.attempts > 0 ? `-${cell.attempts}` : "-";
  }
  return "";
}

/**
 * Filters standings rows by "Official Teams Only" (always keeping virtual teams) and an optional
 * search query matching team name, organization/school, or team ID (case-insensitive; space-separated
 * terms must each match at least one of those fields).
 */
export function filterStandingsRows(
  rows: readonly BoardRow[],
  officialOnly: boolean,
  teamQuery = "",
): BoardRow[] {
  const terms = teamQuery.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!officialOnly && terms.length === 0) return rows as BoardRow[];
  return rows.filter((r) => {
    if (officialOnly && r.is_unofficial && !r.is_virtual) return false;
    if (terms.length === 0) return true;
    const name = r.team_name.toLowerCase();
    const org = (r.organization ?? "").toLowerCase();
    const id = r.team_id.toLowerCase();
    return terms.every((term) => name.includes(term) || org.includes(term) || id.includes(term));
  });
}

const FORMAL_SUFFIX = /\s*[-–—]?\s*正式赛\s*$/;
const WARMUP_SUFFIX = /\s*[-–—]?\s*(热身赛|warm-?up)\s*$/i;
const WARMUP_KEY = /[-_]warm-?up$/i;

/** The list title of a contest: its title without a trailing 「- 正式赛」 (its warmup is folded under it). */
export function boardDisplayTitle(title: string): string {
  const stripped = title.replace(FORMAL_SUFFIX, "").trim();
  return stripped || title.trim();
}

/** True when a contest is a warmup (`…-warmup` key or a title ending in 「热身赛」/ "warmup"). */
export function isWarmupContest(c: Pick<BoardContestSummary, "id" | "title">): boolean {
  return WARMUP_KEY.test(c.id) || WARMUP_SUFFIX.test(c.title.trim());
}

function warmupBaseTitle(title: string): string {
  return title.replace(WARMUP_SUFFIX, "").replace(FORMAL_SUFFIX, "").trim();
}

/** One row of the contest picker: a contest and the warmup folded under it, if any. */
export interface BoardListEntry {
  contest: BoardContestSummary;
  warmup: BoardContestSummary | null;
}

/**
 * Folds each warmup under its formal contest: same source, and the same id without the
 * `-warmup` suffix or the same title without 「热身赛」/「正式赛」. Warmups without a pair stay
 * as rows of their own.
 */
export function pairBoardWarmups(contests: readonly BoardContestSummary[]): BoardListEntry[] {
  const formalById = new Map<string, BoardContestSummary>();
  const formalByTitle = new Map<string, BoardContestSummary>();
  for (const c of contests) {
    if (isWarmupContest(c)) continue;
    formalById.set(c.id, c);
    formalByTitle.set(`${c.source_id}\u0000${warmupBaseTitle(c.title)}`, c);
  }
  const warmupOf = new Map<string, BoardContestSummary>();
  const standalone = new Set<string>();
  for (const c of contests) {
    if (!isWarmupContest(c)) continue;
    const byId = formalById.get(c.id.replace(WARMUP_KEY, ""));
    const formal =
      (byId && byId.source_id === c.source_id ? byId : undefined) ??
      formalByTitle.get(`${c.source_id}\u0000${warmupBaseTitle(c.title)}`);
    if (formal && !warmupOf.has(formal.id)) warmupOf.set(formal.id, c);
    else standalone.add(c.id);
  }
  const out: BoardListEntry[] = [];
  for (const c of contests) {
    if (isWarmupContest(c) && !standalone.has(c.id)) continue;
    out.push({ contest: c, warmup: warmupOf.get(c.id) ?? null });
  }
  return out;
}

/** Types first in this order; the rest keep the order they first appear in (the fallback type last). */
export const BOARD_TYPE_ORDER: readonly string[] = ["ICPC", "CCPC", "省赛", "校赛"];

/** Short display label for a board type in the toolbar segmented control (S9). */
export function boardTypeDisplay(key: string): { label: string; tooltip?: string } {
  if (/^universal\s*cup$/i.test(key.trim())) {
    return { label: "UCup", tooltip: key };
  }
  return { label: key };
}

/** The name a contest goes by in its section: the source's short name, else the title without 「- 正式赛」. */
export function boardShortName(c: Pick<BoardContestSummary, "title" | "meta">): string {
  const short = c.meta.short_title?.trim();
  return short || boardDisplayTitle(c.title);
}

/** A section of a type: a season, province or school (`label == null`: the type's own contests). */
export interface BoardSection {
  key: string;
  /** The type it belongs to (shown as 「类型 › 分节」 in search results). */
  type: string;
  label: string | null;
  entries: BoardListEntry[];
}

/** A browse tab: one type and its sections. */
export interface BoardTypeTab {
  key: string;
  sections: BoardSection[];
  count: number;
}

/**
 * Where a contest sits: its source's `group`, or `[otherLabel, year]` when the source gave none
 * (`undatedLabel` without a year).
 */
export function boardGroupPath(
  c: Pick<BoardContestSummary, "year" | "meta">,
  otherLabel: string,
  undatedLabel: string,
): { type: string; section: string | null; fallback: boolean } {
  const group = (c.meta.group ?? []).map((g) => g.trim()).filter(Boolean);
  if (group.length > 0) return { type: group[0], section: group[1] ?? null, fallback: false };
  const year = typeof c.year === "number" && Number.isFinite(c.year) ? String(c.year) : undatedLabel;
  return { type: otherLabel, section: year, fallback: true };
}

/**
 * Orders keys as the sources list them, merging the sources' lists: the longest list is the
 * base, and each key another source adds lands right after its predecessor in that source (or
 * before its successor), so two sources interleave instead of one sorting wholly first.
 */
function mergeSourceOrders(seen: Map<string, Map<string, number>>, firstSeen: Map<string, number>): string[] {
  const perSource = new Map<string, [string, number][]>();
  for (const [key, bySource] of seen) {
    for (const [source, order] of bySource) {
      const list = perSource.get(source);
      if (list) list.push([key, order]);
      else perSource.set(source, [[key, order]]);
    }
  }
  const lists = [...perSource.values()].map((list) =>
    list.sort((x, y) => x[1] - y[1] || (firstSeen.get(x[0]) ?? 0) - (firstSeen.get(y[0]) ?? 0)).map(([key]) => key),
  );
  lists.sort((x, y) => y.length - x.length || (firstSeen.get(x[0]) ?? 0) - (firstSeen.get(y[0]) ?? 0));
  const out: string[] = [];
  for (const list of lists) {
    list.forEach((key, i) => {
      if (out.includes(key)) return;
      const prev = list.slice(0, i).reverse().find((k) => out.includes(k));
      if (prev !== undefined) {
        out.splice(out.indexOf(prev) + 1, 0, key);
        return;
      }
      const next = list.slice(i + 1).find((k) => out.includes(k));
      if (next !== undefined) out.splice(out.indexOf(next), 0, key);
      else out.push(key);
    });
  }
  return out;
}

/**
 * Builds the browse tree: types (`BOARD_TYPE_ORDER` first, then in the sources' own order, the
 * fallback type last) → sections (the sources' order, or year descending under the fallback
 * type) → contests (newest first). Same-named types and sections from several sources merge; the
 * same contest from two sources stays twice.
 */
export function buildBoardTree(entries: readonly BoardListEntry[], otherLabel: string, undatedLabel: string): BoardTypeTab[] {
  interface SectionAcc {
    label: string | null;
    entries: BoardListEntry[];
  }
  interface TypeAcc {
    fallback: boolean;
    count: number;
    sections: Map<string, SectionAcc>;
    sectionOrder: Map<string, Map<string, number>>;
    sectionSeen: Map<string, number>;
  }
  const types = new Map<string, TypeAcc>();
  const typeOrder = new Map<string, Map<string, number>>();
  const typeSeen = new Map<string, number>();
  const note = (orders: Map<string, Map<string, number>>, key: string, source: string, order: number) => {
    let bySource = orders.get(key);
    if (!bySource) orders.set(key, (bySource = new Map()));
    bySource.set(source, Math.min(bySource.get(source) ?? Number.POSITIVE_INFINITY, order));
  };
  entries.forEach((e, i) => {
    const path = boardGroupPath(e.contest, otherLabel, undatedLabel);
    // Without `index_order` (a native source), the list position stands in.
    const order = e.contest.meta.index_order ?? i;
    const source = e.contest.source_id;
    let t = types.get(path.type);
    if (!t) {
      t = { fallback: path.fallback, count: 0, sections: new Map(), sectionOrder: new Map(), sectionSeen: new Map() };
      types.set(path.type, t);
      typeSeen.set(path.type, i);
    }
    note(typeOrder, path.type, source, order);
    t.count += 1;
    const skey = path.section ?? "";
    let sec = t.sections.get(skey);
    if (!sec) {
      sec = { label: path.section, entries: [] };
      t.sections.set(skey, sec);
      t.sectionSeen.set(skey, i);
    }
    note(t.sectionOrder, skey, source, order);
    sec.entries.push(e);
  });
  const startOf = (e: BoardListEntry) => e.contest.start_time ?? Number.NEGATIVE_INFINITY;
  const typeRank = new Map(mergeSourceOrders(typeOrder, typeSeen).map((k, i) => [k, i]));
  const typeTier = (key: string, t: TypeAcc): number => (t.fallback ? 2 : BOARD_TYPE_ORDER.includes(key) ? 0 : 1);
  return [...types.entries()]
    .sort(
      (a, b) =>
        typeTier(a[0], a[1]) - typeTier(b[0], b[1]) ||
        BOARD_TYPE_ORDER.indexOf(a[0]) - BOARD_TYPE_ORDER.indexOf(b[0]) ||
        (typeRank.get(a[0]) ?? 0) - (typeRank.get(b[0]) ?? 0),
    )
    .map(([key, t]) => {
      let keys = [...t.sections.keys()];
      if (t.fallback) {
        // Year sections: newest first, the undated one last.
        const year = (k: string) => {
          const y = Number(t.sections.get(k)?.label);
          return Number.isFinite(y) ? y : Number.NEGATIVE_INFINITY;
        };
        keys.sort((a, b) => year(b) - year(a));
      } else {
        keys = mergeSourceOrders(t.sectionOrder, t.sectionSeen);
      }
      return {
        key,
        count: t.count,
        sections: keys.map((skey) => ({
          key: `${key}::${skey}`,
          type: key,
          label: t.sections.get(skey)!.label,
          entries: [...t.sections.get(skey)!.entries].sort((a, b) => startOf(b) - startOf(a)),
        })),
      };
    });
}

/** `MM-DD` of a Unix timestamp (the year is the section header). */
export function formatContestMonthDay(unixSecs: number | null | undefined): string {
  if (!unixSecs || unixSecs <= 0) return "";
  const d = new Date(unixSecs * 1000);
  return `${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

const WEEKDAYS_ZH = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"] as const;
const WEEKDAYS_EN = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] as const;

/** Fixed-width schedule timestamp (`周X MM-DD HH:mm` / `Mon MM-DD HH:mm`, S11). */
export function formatScheduleDateTime(unixSecs: number, en: boolean): string {
  const d = new Date(unixSecs * 1000);
  const wd = en ? WEEKDAYS_EN[d.getDay()] : WEEKDAYS_ZH[d.getDay()];
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  return `${wd} ${mm}-${dd} ${hh}:${min}`;
}

/** Platform short label and dot color for schedule rows (S11). */
export function schedulePlatformBadge(platform: string, dark = false): { short: string; color: string; fullName: string } {
  const key = platform.trim().toLowerCase();
  switch (key) {
    case "codeforces":
    case "cf":
      return { short: "CF", color: dark ? "#60a5fa" : "#2563eb", fullName: "Codeforces" };
    case "atcoder":
    case "at":
      return { short: "AT", color: dark ? "#34d399" : "#059669", fullName: "AtCoder" };
    case "luogu":
      return { short: "LG", color: dark ? "#f87171" : "#dc2626", fullName: "Luogu" };
    case "nowcoder":
    case "nc":
      return { short: "NC", color: dark ? "#fbbf24" : "#d97706", fullName: "NowCoder" };
    case "leetcode":
    case "lc":
      return { short: "LC", color: dark ? "#fb923c" : "#ea580c", fullName: "LeetCode" };
    case "qoj":
      return { short: "QOJ", color: dark ? "#a78bfa" : "#7c3aed", fullName: "QOJ" };
    case "ucup":
    case "universal_cup":
    case "universal cup":
      return { short: "UCup", color: dark ? "#c084fc" : "#9333ea", fullName: "Universal Cup" };
    default: {
      const clean = platform.trim();
      return {
        short: clean.slice(0, 4).toUpperCase() || "OJ",
        color: dark ? "#9ca3af" : "#6b7280",
        fullName: clean || "OJ",
      };
    }
  }
}

/** Plain right-aligned countdown for upcoming contests (S11: `< 24h` shows `还有 N 小时`). */
export function formatScheduleCountdown(targetSec: number, nowSec: number, en: boolean): string {
  const diff = Math.max(0, Math.floor(targetSec - nowSec));
  if (diff < 60) {
    return en ? "in <1m" : "即将开始";
  }
  if (diff < 3600) {
    const mins = Math.max(1, Math.floor(diff / 60));
    return en ? `in ${mins}m` : `还有 ${mins} 分钟`;
  }
  if (diff < 86400) {
    const hours = Math.max(1, Math.floor(diff / 3600));
    return en ? `in ${hours}h` : `还有 ${hours} 小时`;
  }
  const days = Math.max(1, Math.floor(diff / 86400));
  return en ? `in ${days}d` : `还有 ${days} 天`;
}

/** Plain right-aligned remaining time for a running contest in Schedule (R6②: no solid pill). */
export function formatScheduleRunningRemaining(endTimeSec: number, nowSec: number, en: boolean): string {
  const diff = Math.max(0, Math.floor(endTimeSec - nowSec));
  if (diff >= 86400) {
    const days = Math.max(1, Math.floor(diff / 86400));
    return en ? `${days}d left` : `剩余 ${days} 天`;
  }
  const hm = formatVpRemainingHm(diff);
  return en ? `${hm} left` : `剩余 ${hm}`;
}

/**
 * The date on a browse row: `MM-DD` under a section named by its year (a season, or the year
 * fallback), the full date elsewhere (a province or school spans years); the bare year when the
 * day is unknown.
 */
export function boardRowDate(c: Pick<BoardContestSummary, "start_time" | "year">, sectionLabel: string | null): string {
  if (!c.start_time || c.start_time <= 0) return c.year ? String(c.year) : "";
  return sectionLabel && /\b(19|20)\d{2}\b/.test(sectionLabel) ? formatContestMonthDay(c.start_time) : formatContestDate(c.start_time);
}

export interface VpProgressGeometry {
  /** `[0, 1]` fraction of contest duration elapsed. */
  elapsedRatio: number;
  /** `[0, 1]` fraction where the freeze window starts. */
  freezeStartRatio: number;
  /** `[0, 1]` width fraction of the freeze window segment. */
  freezeWidthRatio: number;
  /** True when freeze is enabled and elapsed time is inside the freeze window. */
  inFreezeWindow: boolean;
}

/** Computes progress bar geometry & freeze window segment ratios for a live VP session. */
export function computeVpProgress(
  elapsedSeconds: number,
  durationSeconds: number,
  frozenSeconds: number,
  applyFreeze: boolean,
): VpProgressGeometry {
  const dur = Math.max(1, Math.floor(Number.isFinite(durationSeconds) && durationSeconds > 0 ? durationSeconds : 18000));
  const el = Math.max(0, Math.min(dur, Math.floor(Number.isFinite(elapsedSeconds) ? elapsedSeconds : 0)));
  const frz = applyFreeze
    ? Math.max(0, Math.min(dur, Math.floor(Number.isFinite(frozenSeconds) ? frozenSeconds : 0)))
    : 0;
  const elapsedRatio = el / dur;
  const freezeWidthRatio = frz / dur;
  const freezeStartRatio = Math.max(0, 1 - freezeWidthRatio);
  const inFreezeWindow = applyFreeze && frz > 0 && el >= dur - frz;
  return { elapsedRatio, freezeStartRatio, freezeWidthRatio, inFreezeWindow };
}

/** Formats contest duration in seconds as a concise localized duration string (e.g. `5 小时` / `5h`). */
export function formatContestDuration(durationSeconds: number, loc: "zh-CN" | "en"): string {
  const secs = Math.max(0, Math.floor(Number.isFinite(durationSeconds) && durationSeconds > 0 ? durationSeconds : 18000));
  const mins = Math.round(secs / 60);
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  if (loc === "zh-CN") {
    if (hours > 0 && remMins === 0) return `${hours} 小时`;
    if (hours > 0) return `${hours} 小时 ${remMins} 分钟`;
    return `${mins} 分钟`;
  }
  if (hours > 0 && remMins === 0) return `${hours}h`;
  if (hours > 0) return `${hours}h ${remMins}m`;
  return `${mins}m`;
}

/** Formats a Unix timestamp (seconds) as `YYYY-MM-DD` (spoiler-free date). */
export function formatContestDate(unixSecs: number | null | undefined): string {
  if (!unixSecs || unixSecs <= 0) return "";
  const d = new Date(unixSecs * 1000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

/** Generates default problem labels (`A`, `B`, ..., `M`) when metadata labels are absent. */
export function resolveProblemLabels(labels: readonly string[] | undefined, count: number): string[] {
  if (labels && labels.length >= count && count > 0) return labels.slice(0, count);
  const out: string[] = [];
  const total = Math.max(count, labels?.length ?? 0);
  for (let i = 0; i < total; i++) {
    if (labels && labels[i]) {
      out.push(labels[i]);
    } else if (i < 26) {
      out.push(String.fromCharCode(65 + i));
    } else {
      out.push(`${String.fromCharCode(65 + Math.floor(i / 26) - 1)}${String.fromCharCode(65 + (i % 26))}`);
    }
  }
  return out;
}
