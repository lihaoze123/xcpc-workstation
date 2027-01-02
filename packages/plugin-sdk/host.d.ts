// @xcpc-workstation/plugin-sdk/host — QuickJS sandbox Host API & plugin module contracts

export interface HostHttpMultipartPart {
  /** Form field name (`name="..."` in `Content-Disposition`). */
  name: string;
  /** Optional filename (`filename="..."` in `Content-Disposition`). */
  filename?: string;
  /** Optional MIME content type (defaults to `application/octet-stream` when `filename` is set). */
  contentType?: string;
  /** UTF-8 text payload (mutually exclusive with `contentBase64` / `bodyBase64`). */
  text?: string;
  /** Base64-encoded binary payload (mutually exclusive with `text`). */
  contentBase64?: string;
  /** Alias for `contentBase64`. */
  content_base64?: string;
  /** Alias for `contentBase64`. */
  bodyBase64?: string;
}

export interface HostHttpRequest {
  url: string;
  method?: "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD";
  headers?: Record<string, string>;
  /** UTF-8 text request body (mutually exclusive with `bodyBase64` and `multipart`). */
  body?: string;
  /** Base64-encoded binary request body (up to 20 MiB decoded; mutually exclusive with `body` and `multipart`). */
  bodyBase64?: string;
  /** RFC 7578 `multipart/form-data` parts (up to 20 MiB total encoded; mutually exclusive with `body` and `bodyBase64`). */
  multipart?: HostHttpMultipartPart[];
  credentialHeader?:
    | { header: string; key: string; prefix?: string }
    | Record<string, string>;
  timeoutMs?: number;
  /**
   * Controls how the response body is returned:
   * - `"text"` (default): UTF-8 string in `body`.
   * - `"base64"`: raw bytes (up to 5 MiB) Base64-encoded in `body_base64` (useful for images).
   */
  responseType?: "text" | "base64";
}

export interface HostHttpResponse {
  status: number;
  headers: Record<string, string>;
  body: string;
  body_base64?: string;
}

export interface HtmlElementMatch {
  text: string;
  html: string;
  attrs: Record<string, string>;
}

export interface WorkspaceSample {
  input: string;
  output: string;
}

export interface WorkspaceProblemSource {
  platform: string;
  id: string;
  url?: string;
}

export interface WorkspaceProblemSummary {
  id: string;
  title: string;
  tags: string[];
  /** Difficulty 1 (very easy) .. 5 (very hard), from `problem.toml`. */
  difficulty?: 1 | 2 | 3 | 4 | 5;
  time_limit?: string;
  memory_limit?: string;
  sample_count?: number;
  has_editorial?: boolean;
}

export interface WorkspaceProblemDetail {
  id: string;
  title: string;
  tags: string[];
  /** Difficulty 1 (very easy) .. 5 (very hard), from `problem.toml`. */
  difficulty?: 1 | 2 | 3 | 4 | 5;
  time_limit?: string;
  memory_limit?: string;
  source?: WorkspaceProblemSource[];
  samples?: WorkspaceSample[];
  statement_md?: string;
  editorial_md?: string;
}

export interface WorkspaceProblemFileEntry {
  /** Normalized POSIX path relative to the problem root (e.g. `tests/01.in`). */
  path: string;
  /** File size in bytes. */
  size: number;
  /** File category (`"meta"`, `"judging"`, `"tests"`, `"solutions"`, `"generators"`, `"assets"`, or `"attachments"`). */
  category: string;
}

export interface ListProblemFilesOptions {
  /** Filter to a single file category (e.g. `"tests"`, `"solutions"`, `"judging"`). */
  category?: string;
  /** Filter to files matching any of the given categories. */
  categories?: string[];
  /** Optional relative subdirectory prefix within the problem allowlist (e.g. `"tests"`). */
  prefix?: string;
}

export interface ReadProblemFileOptions {
  /**
   * Returned encoding: `"auto"` (default — returns `text` for valid UTF-8,
   * otherwise `content_base64`), `"text"` / `"utf8"`, or `"base64"`.
   */
  encoding?: "auto" | "text" | "utf8" | "base64";
}

export interface WorkspaceProblemFileContent {
  /** Normalized POSIX path relative to the problem root. */
  path: string;
  /** File size in bytes. */
  size: number;
  /** File category (`"meta"`, `"judging"`, `"tests"`, `"solutions"`, `"generators"`, `"assets"`, or `"attachments"`). */
  category: string;
  /** UTF-8 text content when `encoding` is `"text"` / `"utf8"`, or under `"auto"` (default) when the file is valid UTF-8. */
  text?: string;
  /** Base64-encoded raw bytes when `encoding` is `"base64"`, or under `"auto"` (default) when the file is not valid UTF-8. */
  content_base64?: string;
}

export interface WorkspaceContestItem {
  label: string;
  id: string;
  title: string;
}

export interface WorkspaceContestSummary {
  id: string;
  title: string;
  subtitle?: string;
  problem_count: number;
  frozen: boolean;
  template?: string;
}

export interface WorkspaceContestDetail extends WorkspaceContestSummary {
  location?: string;
  date?: string;
  author?: string;
  language: string;
  problems: WorkspaceContestItem[];
}

export interface WorkspaceSnippetSummary {
  id: string;
  title: string;
  category?: string;
  tags: string[];
  language: string;
}

export interface WorkspaceSnippetDetail extends WorkspaceSnippetSummary {
  code?: string;
  time_complexity?: string;
  space_complexity?: string;
  description?: string;
  notes_md?: string;
}

export interface WorkspaceTrdSection {
  title: string;
  items: string[];
}

export interface WorkspaceTrdSummary {
  id: string;
  title: string;
  template?: string;
  section_count: number;
  frozen: boolean;
}

export interface WorkspaceTrdDetail extends WorkspaceTrdSummary {
  author?: string;
  date?: string;
  sections: WorkspaceTrdSection[];
}

export interface CreateProblemInput {
  id: string;
  title: string;
  tags?: string[];
  /** Difficulty 1 (very easy) .. 5 (very hard). */
  difficulty?: 1 | 2 | 3 | 4 | 5;
  time_limit?: string;
  memory_limit?: string;
  statement_md?: string;
  editorial_md?: string;
  samples?: WorkspaceSample[];
}

export interface UpdateProblemPatch {
  title?: string;
  tags?: string[];
  /** Difficulty 1 (very easy) .. 5 (very hard); `null` clears it, omit to keep. */
  difficulty?: 1 | 2 | 3 | 4 | 5 | null;
  time_limit?: string;
  memory_limit?: string;
  statement_md?: string;
  editorial_md?: string;
}

export interface SetSamplesResult {
  count: number;
}

export interface UpsertSnippetInput {
  id: string;
  title: string;
  category?: string;
  tags?: string[];
  language?: string;
  code?: string;
  notes?: string;
  time_complexity?: string;
  space_complexity?: string;
  description?: string;
}

export interface RenderTypstOptions {
  format?: "svg" | "png";
  scale?: number;
  widthPt?: number;
  theme?: "light" | "dark";
}

export interface RenderMathOptions {
  display?: boolean;
  format?: "svg" | "png";
  scale?: number;
  theme?: "light" | "dark";
}

export interface RenderedTypstOutput {
  svg?: string;
  pngBase64?: string;
  width: number;
  height: number;
}

export interface ZipEntryMeta {
  path: string;
  size: number;
  is_dir: boolean;
}

export interface ZipEntryData {
  path: string;
  text?: string;
  content_base64?: string;
}

export interface ReadZipOptions {
  paths?: string[];
  asText?: boolean;
}

export interface CreateZipEntry {
  path: string;
  text?: string;
  content_base64?: string;
  base64?: string;
}

export interface RenderedRgba {
  width: number;
  height: number;
  rgba_base64: string;
}

export type HighlightTokenKind =
  | "keyword"
  | "type"
  | "string"
  | "number"
  | "comment"
  | "operator"
  | "ident"
  | "plain";

export interface HighlightToken {
  kind: HighlightTokenKind;
  text: string;
}

export interface HighlightLine {
  tokens: HighlightToken[];
}

export interface HighlightResult {
  language: string;
  lines: HighlightLine[];
}

export interface GraphNode {
  id: string;
  label?: string;
  x?: number;
  y?: number;
  color?: string;
}

export interface GraphEdge {
  from: string;
  to: string;
  weight?: string;
  label?: string;
  directed?: boolean;
}

export type ToolOutputBlock =
  | { type: "text"; title?: string; content: string; monospace?: boolean }
  | { type: "markdown"; title?: string; content: string }
  | {
      type: "table";
      title?: string;
      headers: string[];
      rows: string[][];
      align?: string[];
    }
  | {
      type: "graph";
      title?: string;
      directed?: boolean;
      weighted?: boolean;
      one_indexed?: boolean;
      nodes: GraphNode[];
      edges: GraphEdge[];
      layout?: string;
    }
  | { type: "svg"; title?: string; svg: string; width?: number; height?: number }
  | {
      type: "image";
      title?: string;
      png_base64: string;
      width?: number;
      height?: number;
    };

export interface ToolExecutionResult {
  blocks: ToolOutputBlock[];
  summary?: string;
}

export type PluginCommandAction =
  | { type: "message"; text: string }
  | {
      type: "open_tool";
      plugin_id: string;
      tool_id?: string;
      initial_inputs?: unknown;
    }
  | { type: "tool_result"; result: ToolExecutionResult }
  | { type: "none" };

export interface ImportFileInput {
  name: string;
  content_base64: string;
  text?: string;
}

export interface DraftSample {
  input: string;
  output: string;
}

export interface ProblemDraft {
  id?: string;
  title: string;
  statement_md: string;
  editorial_md?: string;
  tags?: string[];
  time_limit?: string;
  memory_limit?: string;
  samples: DraftSample[];
  source?: { platform: string; id: string; url?: string };
  assets?: Record<string, string>;
}

export interface ContestDraft {
  id?: string;
  title: string;
  subtitle?: string;
  problems: ProblemDraft[];
}

export type ImportDraft =
  | ({ kind: "problem" } & ProblemDraft)
  | ({ kind: "contest" } & ContestDraft);

export interface ExportContext {
  kind: "problem" | "contest";
  id: string;
  title: string;
  /**
   * Serialized `ProblemMeta` (for `"problem"`) or `ContestMeta` (for `"contest"`).
   * On contest child entries in `problems`, contest-level overrides (`title`, `limits`,
   * and per-template `template_options`) are already merged onto `ProblemMeta`.
   */
  metadata: Record<string, unknown>;
  /**
   * Problem statement Markdown (omitted at the top level for `"contest"`).
   * On contest child entries, selected for `contest.meta.language` with fallback
   * to untagged `statement.md` and then the first available statement.
   */
  statement_md?: string;
  editorial_md?: string;
  samples?: DraftSample[];
  /**
   * Base64-encoded PDF bytes when available (always unset on contest child entries).
   * Desktop exports read cached `contests/<id>/snapshot/<id>.pdf` for frozen contests
   * (without falling back to `build/<id>.pdf`) or `build/<id>.pdf` otherwise;
   * CLI exports populate this only when `--with-pdf` is passed.
   */
  pdf_base64?: string;
  /**
   * Ordered child problem contexts for `"contest"` exports, loaded from
   * `contests/<id>/snapshot/` when the contest is frozen.
   */
  problems?: ExportContext[];
}

export interface ExportFileEntry {
  path: string;
  content_base64?: string;
  text?: string;
}

export interface ExportOutput {
  files: ExportFileEntry[];
  summary?: string;
}

export type DifficultyKind = "rating" | "tiers";

export interface DifficultyTierSpec {
  /** Minimum inclusive threshold (required when `kind === "rating"`). */
  min?: number;
  /** Discrete integer tier key matching `raw_rating` (required when `kind === "tiers"`). */
  value?: number;
  label: string;
  label_en?: string;
  /** Hex color (`#rgb`, `#rrggbb`, or `#rrggbbaa`). */
  color: string;
}

export interface DifficultySpec {
  kind: DifficultyKind;
  tiers: DifficultyTierSpec[];
}

export interface RatingTierSpec {
  min: number;
  label: string;
  label_en?: string;
  /** Hex color (`#rgb`, `#rrggbb`, or `#rrggbbaa`). */
  color: string;
}

export interface RatingSpec {
  tiers: RatingTierSpec[];
}

export interface OjMetaSpec {
  handle_placeholder?: string;
  handle_placeholder_en?: string;
  slug_prefix?: string;
}

export interface OjContext {
  handle: string;
}

export interface OjVerifyResult {
  ok: boolean;
  /** Normalized handle written back by the host when `ok` is `true` (e.g. UID extracted from a profile URL). */
  handle?: string | null;
  message?: string | null;
}

export interface OjRatingChange {
  contest_id: string;
  contest_name: string;
  rating_before: number;
  rating_after: number;
  rank?: number | null;
  /** Unix timestamp in seconds. */
  at: number;
}

export interface OjAccountSync {
  handle: string;
  rating?: number | null;
  max_rating?: number | null;
  rank?: string | null;
  rating_history?: OjRatingChange[];
}

export interface OjSummarySync {
  handle: string;
  solved_count: number;
  submission_count?: number | null;
  rating?: number | null;
  max_rating?: number | null;
  rank?: string | null;
  solved_problem_keys?: string[];
}

export type OjVerdict =
  | "AC"
  | "WA"
  | "TLE"
  | "MLE"
  | "RE"
  | "CE"
  | "PE"
  | "OTHER"
  | (string & {});

export interface OjSubmission {
  submission_id: string;
  handle: string;
  contest_id?: string | null;
  problem_index?: string | null;
  problem_key: string;
  problem_title: string;
  problem_url?: string | null;
  /** Platform-native difficulty value (continuous rating or discrete tier integer declared in `[difficulty]`). */
  raw_rating?: number | null;
  tags?: string[];
  /** Normalized verdict (`"AC"`, `"WA"`, `"TLE"`, `"MLE"`, `"RE"`, `"CE"`, `"PE"`, `"OTHER"`). */
  verdict: OjVerdict;
  language?: string | null;
  /** Unix timestamp in seconds. */
  submitted_at: number;
}

export interface OjSubmissionsBatch {
  submissions: OjSubmission[];
  next_cursor?: string | null;
}

export interface OjContest {
  contest_id: string;
  name: string;
  /** Unix timestamp in seconds. */
  start_time: number;
  duration_sec: number;
  format?: string | null;
  url?: string | null;
}

export interface ParsedProblemUrl {
  platform: string;
  problem_id: string;
  contest_id?: string | null;
  problem_index?: string | null;
  url: string;
}

export interface OjSample {
  input: string;
  output: string;
}

export interface OjProblemDetail {
  problem_id: string;
  title: string;
  url?: string | null;
  /** Platform-native difficulty value (continuous rating or discrete tier integer declared in `[difficulty]`). */
  raw_rating?: number | null;
  tags?: string[];
  statement_md?: string | null;
  samples?: OjSample[];
}

export interface OjSourcePlugin {
  verify(ctx: OjContext): OjVerifyResult | Promise<OjVerifyResult>;
  syncAccount?(ctx: OjContext): OjAccountSync | Promise<OjAccountSync>;
  syncSummary?(ctx: OjContext): OjSummarySync | Promise<OjSummarySync>;
  syncSubmissions?(
    ctx: OjContext,
    cursor?: string | null,
  ): OjSubmissionsBatch | Promise<OjSubmissionsBatch>;
  fetchContests?(ctx: OjContext): OjContest[] | Promise<OjContest[]>;
  parseProblemUrl?(
    url: string,
  ): ParsedProblemUrl | null | Promise<ParsedProblemUrl | null>;
  /**
   * Optional offline hook: builds a platform problem URL from a contest URL and problem label
   * (e.g. `("https://atcoder.jp/contests/abc350", "A")` -> `"https://atcoder.jp/contests/abc350/tasks/abc350_a"`).
   * Return `null` if the contest URL does not belong to this platform.
   */
  buildContestProblemUrl?(
    contestUrl: string,
    label: string,
  ): string | null | Promise<string | null>;
  fetchProblem?(
    ctx: OjContext,
    id: string,
  ): OjProblemDetail | null | Promise<OjProblemDetail | null>;
}

export interface ToolPlugin {
  runTool(
    toolId: string,
    inputs: Record<string, unknown>,
    ctx?: { plugin_id: string; tool_id: string },
  ): ToolExecutionResult | Promise<ToolExecutionResult>;
}

export interface CommandPlugin {
  runCommand(
    commandId: string,
    ctx?: Record<string, unknown>,
  ): PluginCommandAction | Promise<PluginCommandAction>;
}

export interface ImporterPlugin {
  importPackage(
    files: ImportFileInput[],
    importerId?: string,
  ): ImportDraft | Promise<ImportDraft>;
}

export interface ExporterPlugin {
  exportPackage(
    ctx: ExportContext,
    exporterId?: string,
  ): ExportOutput | Promise<ExportOutput>;
}

// ---- Info Hub (`info_source`) Types (Phase 9A) ----

export interface InfoFeedItemInput {
  id: string;
  title: string;
  url: string;
  author?: string;
  /** Unix timestamp in seconds. */
  published_at?: number;
  summary?: string;
  /** Raw HTML, Markdown, or plain text; sanitized by Core. */
  content?: string;
  content_format?: "markdown" | "html" | "text";
  tags?: string[];
}

export interface InfoFeedFetchContext {
  feedId: string;
  /** Last sync Unix timestamp in seconds for incremental fetching. */
  since?: number;
}

export interface InfoFeedFetchResult {
  items: InfoFeedItemInput[];
}

export interface InfoNavColumnLabels {
  copy?: LocalizedText;
  meta?: LocalizedText;
  note?: LocalizedText;
}

export interface InfoNavCategoryInput {
  id: string;
  name: LocalizedText;
  order?: number;
  /** Rendering layout for this category (`"grid"` by default, or `"table"` for structured directories). */
  layout?: "grid" | "table";
  /** Optional localized column headers used when `layout === "table"`. */
  column_labels?: InfoNavColumnLabels;
}

export interface InfoNavEntryInput {
  id: string;
  category: string;
  title: string;
  /** External HTTP(S) URL. Optional when `copy_value` is provided. */
  url?: string;
  description?: LocalizedText;
  tags?: string[];
  /** Copyable identifier/value (e.g. group ID, invite code, command), max 256 chars. */
  copy_value?: string;
  /** Optional localized label for the copy action button. */
  copy_label?: LocalizedText;
  /** Optional concise metadata column text (e.g. maintainer, region, update cadence). */
  meta?: LocalizedText;
  /** Optional short note column text (e.g. verification requirement). */
  note?: LocalizedText;
  /** Optional expanded detail text (max 4096 chars per locale). */
  detail?: LocalizedText;
  /** Optional `https://` icon image URL; omitted → the desktop app shows the site's own favicon. */
  icon?: string;
}

export interface InfoNavFetchResult {
  categories?: InfoNavCategoryInput[];
  entries: InfoNavEntryInput[];
}

// ---- Standings / Board Source (`[[board_sources]]`) Types (Phase 9B) ----

export type BoardProtocol = "srk" | "xcpcio" | "clics" | "plugin";

export type BoardRunStatus =
  | "AC"
  | "WA"
  | "TLE"
  | "MLE"
  | "RE"
  | "CE"
  | "PENDING"
  | "REJECTED";

export interface BoardIndexContext {
  boardSourceId: string;
}

export interface BoardContestContext {
  boardSourceId: string;
  contestId: string;
}

export interface BoardIndexEntry {
  id: string;
  title: string;
  year?: number;
  /**
   * Browse path, at most two levels: type, then season / province / school, e.g.
   * `["ICPC", "ICPC 2026 (51st)"]` or `["省赛", "北京市赛"]`. Same-named types from several
   * sources are shown together. Absent: the host files the contest under 「其他 › 开赛年份」.
   */
  group?: string[];
  /** Short name inside its group (e.g. `"西安站"`); absent: the full title. */
  short_title?: string;
  /** Unix timestamp in seconds. */
  start_time?: number;
  duration_seconds?: number;
  frozen_seconds?: number;
  problem_count?: number;
  /** Optional open-protocol hint (`"srk"`, `"xcpcio"`, `"clics"`, or `"plugin"`). */
  protocol?: BoardProtocol;
  /** Optional direct HTTPS data URL (e.g. `.srk.json` or XCPCIO contest base URL). */
  data_url?: string;
  /** Optional human-readable standings web page URL. */
  url?: string;
  tags?: string[];
}

export interface BoardIndexResult {
  contests: BoardIndexEntry[];
}

export interface BoardMedals {
  gold?: number;
  silver?: number;
  bronze?: number;
  gold_ratio?: number;
  silver_ratio?: number;
  bronze_ratio?: number;
}

export interface BoardGroup {
  id: string;
  name: string;
}

export interface BoardContestMeta {
  id: string;
  title: string;
  year?: number;
  /** Unix timestamp in seconds. */
  start_time?: number;
  /** Contest duration in seconds (default 18000 = 5h). */
  duration_seconds?: number;
  /** Freeze window before end in seconds (default 3600 = 1h). */
  frozen_seconds?: number;
  problem_count?: number;
  problem_labels?: string[];
  /** Wrong-submission penalty in minutes (default 20). */
  penalty_minutes?: number;
  medals?: BoardMedals;
  groups?: BoardGroup[];
  url?: string;
}

export interface BoardTeam {
  team_id: string;
  name: string;
  organization?: string;
  members?: string[];
  groups?: string[];
}

export interface BoardRun {
  run_id: string;
  team_id: string;
  problem_index: number;
  /** Seconds elapsed since contest start. */
  timestamp_seconds: number;
  status: BoardRunStatus;
}

export interface BoardContestData {
  meta: BoardContestMeta;
  teams: BoardTeam[];
  runs: BoardRun[];
}

export interface InfoSourcePlugin {
  fetchInfoFeed?(
    ctx: InfoFeedFetchContext,
  ): InfoFeedFetchResult | Promise<InfoFeedFetchResult>;
  fetchInfoNav?(): InfoNavFetchResult | Promise<InfoNavFetchResult>;
  fetchBoardIndex?(
    ctx: BoardIndexContext,
  ): BoardIndexResult | Promise<BoardIndexResult>;
  fetchBoardContest?(
    ctx: BoardContestContext,
  ): BoardContestData | Promise<BoardContestData>;
}

export type PluginModuleExports = Partial<
  OjSourcePlugin &
    ToolPlugin &
    CommandPlugin &
    ImporterPlugin &
    ExporterPlugin &
    InfoSourcePlugin
>;

// ---- Declarative Training Pack (`training_pack`) Types (Phase 8C) ----

export type LocalizedText = string | Record<string, string>;

export type MasteryLevel =
  | "untouched"
  | "learning"
  | "novice"
  | "familiar"
  | "proficient";

export type SkillManualStatus = "auto" | "learning" | "proficient";

export type ProficiencySource = "none" | "sheet" | "tags" | "snippet";

export interface NodeMasteryThresholds {
  familiar_proficiency?: number;
  proficient_proficiency?: number;
}

export interface SkillDomainDef {
  id: string;
  name: LocalizedText;
  order?: number;
}

export interface SkillNodeDef {
  id: string;
  domain: string;
  name: LocalizedText;
  prereqs?: string[];
  tags?: string[];
  sheet_sections?: string[];
  thresholds?: NodeMasteryThresholds;
}

export interface SkillTreeDef {
  id?: string;
  name?: LocalizedText;
  domains?: SkillDomainDef[];
  nodes?: SkillNodeDef[];
  tag_aliases?: Record<string, string[]>;
}

export type AchievementKind = "tiered" | "highlight" | "hidden";

export type AchievementMetric =
  | "ac_count"
  | "longest_streak_days"
  | "contest_count"
  | "editorial_count"
  | "verified_snippet_count"
  | "skill_lit_count"
  | "skill_proficient_count"
  | "distinct_languages"
  | "distinct_platforms"
  | "max_daily_ac"
  | "max_contest_rating"
  | "max_rating_gain"
  | "longest_rating_gain_streak"
  | "longest_clean_ac_streak"
  | "max_monthly_active_days"
  | "sheet_items_solved"
  | "sheet_sections_completed"
  | "sheets_completed"
  | "one_shot_ac"
  | "comeback_ac"
  | "post_contest_upsolve"
  | "local_hour_ac"
  | "domain_fully_lit"
  | "domain_fully_proficient"
  | "in_contest_ac"
  | "all_domains_lit";

export interface AchievementRule {
  metric: AchievementMetric;
  /** Minimum self-rated difficulty, 1 (very easy) .. 5 (very hard). */
  min_difficulty?: 1 | 2 | 3 | 4 | 5;
  tags?: string[];
  platform?: string;
  domain_id?: string;
  sheet_id?: string;
  include_optional?: boolean;
  upsolved_only?: boolean;
  min_ac_per_platform?: number;
  min_failed_attempts?: number;
  within_days?: number;
  hour_start?: number;
  hour_end?: number;
}

export interface AchievementDef {
  id: string;
  title: LocalizedText;
  description?: LocalizedText;
  icon: string;
  kind?: AchievementKind;
  hidden_hint?: LocalizedText;
  tiers?: number[];
  display_tier?: number;
  unit?: LocalizedText;
  rule: AchievementRule;
}

export interface AchievementPackDef {
  achievements: AchievementDef[];
}

export interface SheetAttribution {
  author?: string;
  license?: string;
  source_url?: string;
  homepage_url?: string;
  notice?: LocalizedText;
}

export interface ProblemSheetItemDef {
  platform?: string;
  problem_key?: string;
  problem_id?: string;
  title?: string;
  url?: string;
  rating?: number;
  required?: boolean;
  note?: LocalizedText;
}

export interface ProblemSheetSectionDef {
  id: string;
  name: LocalizedText;
  description?: LocalizedText;
  skill_nodes?: string[];
  items?: ProblemSheetItemDef[];
}

export interface ProblemSheetDef {
  id: string;
  name: LocalizedText;
  description?: LocalizedText;
  attribution?: SheetAttribution;
  sections?: ProblemSheetSectionDef[];
}

export interface ProblemSheetSpec {
  id: string;
  name?: LocalizedText;
  entry: string;
  file?: string;
}

// ---- Declarative Knowledge Pack (`knowledge_pack`) Types (Phase 9C) ----

export type KnowledgePackLayoutFlavor = "mkdocs" | "literate_nav" | "flat_dir";

export interface KnowledgePackTaslAttribution {
  title: string;
  author: string;
  source: string;
  license_url: string;
}

export interface KnowledgePackSpec {
  id: string;
  name: LocalizedText;
  /** Relative path to a pack directory containing `pack.toml` or a `.kpack.tar.zst` archive (max 64 MiB). */
  path: string;
  /** Optional license identifier (e.g. `CC-BY-SA-4.0`; CC BY-NC-SA 4.0 mixing is forbidden). */
  license?: string;
  /** Optional upstream repository URL (`http://` or `https://`). */
  upstream_repo?: string;
}

export interface KnowledgePackMeta {
  pack_id: string;
  name: LocalizedText;
  version: string;
  description?: LocalizedText;
  upstream_repo?: string;
  license: string;
  attribution?: KnowledgePackTaslAttribution;
  layout_flavor?: KnowledgePackLayoutFlavor;
  docs_dir?: string;
  snippets_base_paths?: string[];
  redirects_file?: string;
  skill_map_file?: string;
  files?: Record<string, string>;
  sata_notice?: boolean;
  companion_media_pack?: string;
}

export interface HostApi {
  readonly http: {
    fetch(req: HostHttpRequest): HostHttpResponse;
  };
  readonly credentials: {
    get(key: string): string | null;
  };
  readonly session: {
    /** Returns `true` when the desktop host has an active WebView login session (`[oj.web_login]`) for this plugin. */
    isLoggedIn(): boolean;
  };
  readonly html: {
    select(html: string, cssSelector: string): HtmlElementMatch[];
  };
  readonly kv: {
    get<T = unknown>(key: string): T | null;
    set(key: string, value: unknown): void;
    delete(key: string): boolean;
  };
  readonly workspace: {
    listProblems(): WorkspaceProblemSummary[];
    getProblem(id: string): WorkspaceProblemDetail | null;
    /**
     * Lists allowlisted files under a problem directory (`problem.toml`, `tests/`,
     * `solutions/`, `generators/`, `assets/`, `attachments/`, `checker.*`,
     * `validator.*`, `interactor.*`). Requires `permissions.workspace_read = true`.
     */
    listProblemFiles(
      id: string,
      opts?: ListProblemFilesOptions,
    ): WorkspaceProblemFileEntry[];
    /**
     * Reads one allowlisted file under a problem directory (up to 8 MiB per file,
     * 32 MiB cumulative per invocation). Requires `permissions.workspace_read = true`.
     */
    readProblemFile(
      id: string,
      relPath: string,
      opts?: ReadProblemFileOptions,
    ): WorkspaceProblemFileContent | null;
    listContests(): WorkspaceContestSummary[];
    getContest(id: string): WorkspaceContestDetail | null;
    listSnippets(): WorkspaceSnippetSummary[];
    getSnippet(id: string): WorkspaceSnippetDetail | null;
    listTrds(): WorkspaceTrdSummary[];
    getTrd(id: string): WorkspaceTrdDetail | null;
    createProblem(input: CreateProblemInput): WorkspaceProblemDetail;
    updateProblem(id: string, patch: UpdateProblemPatch): WorkspaceProblemDetail;
    setSamples(problemId: string, samples: WorkspaceSample[]): SetSamplesResult;
    upsertSnippet(input: UpsertSnippetInput): WorkspaceSnippetDetail;
  };
  readonly render: {
    svgToPng(svg: string, scale?: number): string;
    svgToRgba(svg: string, scale?: number): RenderedRgba;
    renderTypst(source: string, opts?: RenderTypstOptions): RenderedTypstOutput;
    renderMath(latex: string, opts?: RenderMathOptions): RenderedTypstOutput;
  };
  readonly archive: {
    listZip(zipBase64: string): ZipEntryMeta[];
    readZip(zipBase64: string, opts?: ReadZipOptions): ZipEntryData[];
    createZip(entries: CreateZipEntry[]): string;
  };
  readonly crypto: {
    sha256(data: string, encoding?: "utf8" | "base64"): string;
  };
  highlight(
    code: string,
    lang?:
      | "cpp"
      | "c"
      | "rust"
      | "python"
      | "js"
      | "ts"
      | "json"
      | "toml"
      | "text"
      | string,
  ): HighlightResult;
  log(level: "debug" | "info" | "warn" | "error", msg: unknown): void;
}

declare global {
  const host: HostApi;
}

export {};
