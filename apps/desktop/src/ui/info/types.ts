// TypeScript types matching `crates/xcpc-info/src/model.rs` JSON payloads.

import type { TextViewBlock, TextViewFootnote } from "nsh/base";
import type { LocalizedText } from "../i18n";

export type InfoSubTab = "feed" | "nav" | "board" | "schedule" | "wiki";

export type SourceKind =
  | "feed_url"
  | "nav_url"
  | "declarative_feed"
  | "plugin_feed"
  | "plugin_nav"
  | "xcpcio_board"
  | "clics_board"
  | "srk_board"
  | "local_board"
  | "plugin_board";

export interface SourceFilter {
  exclude_keywords?: string[];
  include_keywords?: string[];
}

export interface InfoSource {
  id: string;
  kind: SourceKind;
  /** Plain for user-named sources; `{ zh, en }` for bilingual pack / manifest names. */
  name: LocalizedText;
  url?: string | null;
  plugin_id?: string | null;
  enabled: boolean;
  ttl_seconds: number;
  etag?: string | null;
  last_modified?: string | null;
  body_hash?: string | null;
  last_synced_at?: number | null;
  last_error?: string | null;
  consecutive_failures: number;
  next_retry_at?: number | null;
  config_json?: string | null;
  filter?: SourceFilter | null;
  created_at: number;
}

export interface InfoItemSummary {
  id: string;
  source_id: string;
  source_name?: LocalizedText | null;
  external_id: string;
  title: string;
  url: string;
  author?: string | null;
  published_at?: number | null;
  fetched_at: number;
  summary_md: string;
  tags: string[];
  is_read: boolean;
  is_starred: boolean;
}

export interface InfoItem extends InfoItemSummary {
  content_md: string;
}

/** An article's body for the reader (Core `feed_render`): `TextView` blocks, images as cards. */
export interface FeedRenderDoc {
  blocks: TextViewBlock[];
  footnotes?: TextViewFootnote[];
}

export type NavLayout = "grid" | "table";

export interface NavColumnLabels {
  copy?: LocalizedText | null;
  meta?: LocalizedText | null;
  note?: LocalizedText | null;
}

export interface NavEntry {
  id: string;
  source_id?: string | null;
  source_name?: LocalizedText | null;
  category: string;
  category_label: LocalizedText;
  title: string;
  url?: string | null;
  description: LocalizedText;
  tags: string[];
  sort_order: number;
  is_pinned: boolean;
  is_custom: boolean;
  copy_value?: string | null;
  copy_label?: LocalizedText | null;
  meta?: LocalizedText | null;
  note?: LocalizedText | null;
  detail?: LocalizedText | null;
  /** `data:` URI (bundled) or `https://` image URL; absent → the site's favicon. */
  icon?: string | null;
}

export interface CustomNavEntry {
  id: string;
  category: string;
  title: string;
  url?: string | null;
  description: string;
  tags: string[];
  copy_value?: string | null;
  copy_label?: string | null;
  meta?: string | null;
  note?: string | null;
  detail?: string | null;
  created_at: number;
  updated_at: number;
}

export interface CustomNavInput {
  title: string;
  url?: string | null;
  category?: string | null;
  description?: string | null;
  tags?: string[];
  copy_value?: string | null;
  copy_label?: string | null;
  meta?: string | null;
  note?: string | null;
  detail?: string | null;
}

export interface CustomNavPatch {
  title?: string;
  url?: string | null;
  category?: string;
  description?: string;
  tags?: string[];
  copy_value?: string | null;
  copy_label?: string | null;
  meta?: string | null;
  note?: string | null;
  detail?: string | null;
}

export interface NavCategoryGroup {
  id: string;
  label: LocalizedText;
  order: number;
  layout?: NavLayout;
  column_labels?: NavColumnLabels | null;
  entries: NavEntry[];
}

export interface NavListResult {
  pinned: NavEntry[];
  categories: NavCategoryGroup[];
}

export type SyncStatus =
  | "updated"
  | "not_modified"
  | "unchanged_hash"
  | "skipped_cooldown"
  | "error";

export interface SyncResult {
  source_id: string;
  status: SyncStatus;
  items_upserted: number;
  items_pruned: number;
  warnings: string[];
  error?: string | null;
}

export interface OpmlImportReport {
  added: InfoSource[];
  skipped_duplicates: number;
  warnings: string[];
}

export type FeedStatusFilter = "all" | "unread" | "starred";

// ── Phase 9B: Boards & Local VP ──────────────────────────────────────────────

export type BoardRuleSet = "original" | "icpc" | "ccpc2026";
export type BoardMedal = "gold" | "silver" | "bronze" | "honorable";
export type BoardRunStatus = "AC" | "WA" | "TLE" | "MLE" | "RE" | "CE" | "PENDING" | "REJECTED";
export type BoardProblemCellStatus = "untried" | "accepted" | "first_blood" | "attempted" | "frozen";
export type BoardSourceKindInput = "auto" | "xcpcio" | "clics" | "srk";

export type BoardMedalConfig =
  | { mode: "count"; gold: number; silver: number; bronze: number }
  | { mode: "ratio"; gold: number; silver: number; bronze: number };

export interface BoardContestMeta {
  id: string;
  source_id: string;
  title: string;
  year?: number | null;
  /** Browse path from the source (type, then season / province / school); empty: 「其他 › 开赛年份」. */
  group?: string[];
  /** Short name inside its group (「西安站」); absent: the full title. */
  short_title?: string | null;
  /** Position in the source's own index. */
  index_order?: number | null;
  start_time?: number | null;
  duration_seconds: number;
  frozen_seconds: number;
  problem_count: number;
  problem_labels: string[];
  penalty_minutes: number;
  medals?: BoardMedalConfig | null;
  groups?: Record<string, string>;
  data_url?: string | null;
}

export interface BoardContestSummary {
  id: string;
  source_id: string;
  title: string;
  year?: number | null;
  start_time?: number | null;
  duration_seconds: number;
  frozen_seconds: number;
  problem_count: number;
  meta: BoardContestMeta;
  data_cached_at?: number | null;
  is_cached: boolean;
}

export interface BoardProblemCell {
  problem_index: number;
  status: BoardProblemCellStatus;
  attempts: number;
  pending_attempts: number;
  ac_time_seconds?: number | null;
  ac_time_minutes?: number | null;
  is_first_blood: boolean;
}

export interface BoardRow {
  /** Overall competition rank (`R#`) among all teams in the active filter. */
  rank?: number | null;
  /** Official competition rank (`#`), excluding unofficial/star teams (`null` renders as `*`). */
  official_rank?: number | null;
  /** School rank (`S#`) among official teams (`null` for unofficial or non-top teams of same school). */
  school_rank?: number | null;
  is_unofficial?: boolean;
  team_id: string;
  team_name: string;
  organization?: string | null;
  groups?: string[];
  is_virtual: boolean;
  solved: number;
  penalty_minutes: number;
  last_ac_seconds: number;
  medal?: BoardMedal | null;
  cells: BoardProblemCell[];
}

export interface BoardProblemStat {
  problem_index: number;
  label: string;
  solved_count: number;
  attempted_teams: number;
  total_submissions: number;
  solve_rate: number;
  first_blood_team_id?: string | null;
  first_blood_time_seconds?: number | null;
}

export interface BoardMedalLine {
  medal: BoardMedal;
  cutoff_rank: number;
  solved: number;
  penalty_minutes: number;
}

export interface BoardMedalLines {
  gold?: BoardMedalLine | null;
  silver?: BoardMedalLine | null;
  bronze?: BoardMedalLine | null;
}

export interface VirtualMedalDelta {
  target_medal: BoardMedal;
  solved_gap: number;
  penalty_gap_minutes: number;
}

export interface TeamTimelineEntry {
  run_id: string;
  problem_index: number;
  problem_label: string;
  timestamp_seconds: number;
  status: BoardRunStatus;
  is_first_blood: boolean;
}

export interface UpsolveRecommendation {
  problem_index: number;
  problem_label: string;
  solved_count: number;
  solve_rate: number;
  virtual_attempts: number;
}

export interface BoardStandings {
  contest_id: string;
  title: string;
  cutoff_seconds: number;
  duration_seconds: number;
  frozen_seconds?: number;
  is_frozen: boolean;
  rule_set: BoardRuleSet;
  total_teams: number;
  official_teams?: number;
  unofficial_teams?: number;
  organization_count?: number;
  rows: BoardRow[];
  virtual_row?: BoardRow | null;
  virtual_next_medal?: VirtualMedalDelta | null;
  problem_stats: BoardProblemStat[];
  medal_lines: BoardMedalLines;
  upsolve_recommendations?: UpsolveRecommendation[];
}

export interface VpSession {
  id: string;
  contest_id: string;
  contest_title: string;
  team_name: string;
  started_at: number;
  ended_at?: number | null;
  elapsed_seconds: number;
  apply_freeze: boolean;
  rule_set: BoardRuleSet;
  final_rank?: number | null;
  final_medal?: BoardMedal | null;
  solved_count: number;
  penalty_minutes: number;
  notes_md: string;
}

export interface VpRun {
  id: string;
  session_id: string;
  problem_index: number;
  timestamp_seconds: number;
  status: BoardRunStatus;
  source: string;
  external_run_id?: string | null;
}

export interface VpFinishSummary {
  session: VpSession;
  standings: BoardStandings;
  upsolve_recommendations: UpsolveRecommendation[];
}

export interface BoardCacheClearReport {
  removed: number;
}

// ── Phase 9C: Offline Algorithm Wiki & Knowledge Packs ───────────────────────

export type WikiPackKind = "local_dir" | "kpack" | "plugin_pack";
export type WikiLayoutFlavor = "mkdocs" | "literate_nav" | "flat_dir";
export type WikiDocStatus = "active" | "orphaned";

export interface TaslAttribution {
  title: string;
  author: string;
  source: string;
  license_url: string;
  sata_notice?: string | null;
  extra_credits?: string[];
}

export interface WikiPack {
  pack_id: string;
  name: string;
  kind: WikiPackKind;
  layout_flavor: WikiLayoutFlavor;
  root_path: string;
  docs_dir: string;
  snippets_base_paths?: string[];
  plugin_id?: string | null;
  version?: string | null;
  upstream_repo?: string | null;
  license?: string | null;
  attribution?: TaslAttribution | null;
  copyright?: string | null;
  doc_count: number;
  last_synced_at?: number | null;
  created_at: number;
  /** The pack's folder is gone (moved or deleted); its index stays readable. */
  root_missing?: boolean;
}

export interface WikiNavNode {
  title: string;
  rel_path?: string | null;
  doc_uid?: string | null;
  children?: WikiNavNode[];
}

export interface WikiCodeBlock {
  id: string;
  language: string;
  label?: string | null;
  source_file?: string | null;
  section_id?: string | null;
  code: string;
}

export interface WikiMathDiagnostic {
  latex: string;
  display: boolean;
  error: string;
}

export interface WikiMathFormula {
  index: number;
  latex: string;
  display: boolean;
  typst?: string | null;
  error?: string | null;
}

export interface WikiSectionMeta {
  section_id: string;
  heading: string;
  level: number;
  heading_path: string;
  anchor: string;
  est_tokens: number;
  code_languages?: string[];
}

export interface WikiDocToc {
  doc_uid: string;
  pack_id: string;
  rel_path: string;
  title: string;
  tags?: string[];
  prerequisites?: string[];
  license?: string | null;
  attribution?: TaslAttribution | null;
  upstream_url?: string | null;
  skill_links?: SkillWikiLink[];
  note_count: number;
  notes_summary?: string[];
  sections?: WikiSectionMeta[];
}

export interface WikiDoc {
  doc_uid: string;
  pack_id: string;
  rel_path: string;
  title: string;
  tags?: string[];
  prerequisites?: string[];
  body_md: string;
  sections?: WikiSectionMeta[];
  code_blocks?: WikiCodeBlock[];
  math_formulas?: WikiMathFormula[];
  math_diagnostics?: WikiMathDiagnostic[];
  license?: string | null;
  attribution?: TaslAttribution | null;
  upstream_url?: string | null;
  skill_links?: SkillWikiLink[];
  notes?: WikiNote[];
  /** The reader's document: `TextView` blocks split into H2/H3 sections (Core `wiki_render`). */
  render?: WikiRenderDoc;
}

/** One H2/H3 section of a document (`intro` before the first such heading). */
export interface WikiRenderSection {
  anchor: string;
  level: number;
  heading: string;
  blocks: TextViewBlock[];
}

export interface WikiRenderDoc {
  sections: WikiRenderSection[];
  footnotes?: TextViewFootnote[];
}

export interface WikiSearchHit {
  doc_uid: string;
  pack_id: string;
  pack_name: string;
  rel_path: string;
  title: string;
  heading_path: string;
  section_id: string;
  excerpt: string;
  est_tokens: number;
  has_personal_note: boolean;
  score: number;
  /** Where the query matched in the best section: `title`, `heading`, `body` (or `note`). */
  match_kind?: "title" | "heading" | "body" | "note";
  /** Other sections of the same document that matched. */
  more_matches?: number;
}

export interface WikiNote {
  note_id: string;
  doc_uid: string;
  anchor_id?: string | null;
  body_md: string;
  tags?: string[];
  updated_at: number;
  doc_status?: WikiDocStatus;
  doc_title?: string | null;
  pack_id?: string | null;
}

export interface SkillWikiLink {
  skill_node_id: string;
  pack_id: string;
  target_doc_uid: string;
  fallback_path?: string | null;
  anchor_hint?: string | null;
  link_kind: string;
  origin: string;
}

export interface WikiSkillResolution {
  skill_node_id: string;
  docs: WikiDocToc[];
  notes: WikiNote[];
}

export interface WikiSyncReport {
  pack_id: string;
  files_scanned: number;
  files_skipped_stat: number;
  files_skipped_hash: number;
  files_parsed: number;
  files_invalidated_by_snippet: number;
  docs_removed_or_orphaned: number;
  docs_migrated_uid: number;
  chunks_indexed: number;
  redirects_loaded: number;
  math_fallbacks: number;
  warnings?: string[];
  elapsed_ms: number;
}

export interface WikiAssetPayload {
  pack_id: string;
  rel_path: string;
  mime_type: string;
  data_uri?: string;
  base64?: string;
  bytes?: number[];
}

export interface WikiFocusTarget {
  docUid?: string;
  packId?: string;
  relPath?: string;
  anchor?: string;
  skillNodeId?: string;
  searchQuery?: string;
  seq?: number;
}
