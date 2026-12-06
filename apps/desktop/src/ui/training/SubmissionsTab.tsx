// Training space View 3: Submissions Search & One-Click Ingest (Phase 8E B-1 & B-6).
// Single-row toolbar: Search, Platform dropdown, Result dropdown (All / Passed / Not Passed),
// native Difficulty dropdown (only when a single platform is selected), and right-side
// 2-way "By Submission / By Problem" Segmented. Fixed chronological sort; no priority UI.

import { computed, Scroll, signal, Text, View } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING, RatingBadge, SearchInput, Segmented, tip, TruncText } from "../kit";
import { EmptyState, FilterEmpty } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { colorTransition } from "../tokens";
import { info, openStudio } from "../store";
import { showToast } from "../Toast";
import { localizedTierLabel } from "./difficulty";
import { addToPractice } from "./PracticeTab";
import { ojPlatformsMetadataMap } from "./difficultyState";
import { isEn, zhEn } from "./locale";
import {
  DEFAULT_SUBMISSIONS_FILTER,
  formatSubmissionTitle,
  formatTagLabel,
  formatSubmissionTime,
  hasActiveSubmissionsFilter,
  isHiddenInternalTag,
  platformDisplayName,
  practiceCanonicalKey,
  verdictDisplayLabel,
  verdictTone,
  type SubmissionsFilter,
  type SubmissionsPage,
  type SubmissionViewRow,
} from "./types";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, ROW, SPACE, TOOLBAR } from "../tokens";
type SubmissionMode = "raw" | "byProblem";
type ResultFilterKind = "all" | "passed" | "failed";

interface DifficultyPreset {
  id: string;
  labelZh: string;
  labelEn: string;
  minRating: number | null;
  maxRating: number | null;
}

const DIFFICULTY_PRESETS: readonly DifficultyPreset[] = [
  { id: "all", labelZh: "全部难度", labelEn: "All Diff", minRating: null, maxRating: null },
  // Unified rating bands (G-2), the same as Core's `RatingBand`.
  { id: "lt1200", labelZh: "<1200", labelEn: "<1200", minRating: null, maxRating: 1199 },
  { id: "1200", labelZh: "1200–1599", labelEn: "1200–1599", minRating: 1200, maxRating: 1599 },
  { id: "1600", labelZh: "1600–1999", labelEn: "1600–1999", minRating: 1600, maxRating: 1999 },
  { id: "2000", labelZh: "2000–2399", labelEn: "2000–2399", minRating: 2000, maxRating: 2399 },
  { id: "2400", labelZh: "2400–2799", labelEn: "2400–2799", minRating: 2400, maxRating: 2799 },
  { id: "2800", labelZh: "2800+", labelEn: "2800+", minRating: 2800, maxRating: null },
];

function DropdownChip(props: {
  testID: string;
  label: string;
  active: boolean;
}) {
  return (
    <View
      testID={props.testID}
      class={
        props.active
          ? `bg-accent border border-foreground/40 active:opacity-90 ${FOCUS_RING}`
          : `bg-transparent border border-border/70 hover:bg-muted/80 active:bg-accent ${FOCUS_RING}`
      }
      style={{
        height: CONTROL.md,
        maxWidth: 200,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[6],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[4],
        flexShrink: 0,
        ...colorTransition(),
      }}
    >
      <Text
        style={{
          fontSize: FONT_SIZE.caption,
          fontWeight: FONT_WEIGHT.semibold,
          fontVariant: ["tabular-nums"],
          flexShrink: 1,
          minWidth: 0,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
        class={props.active ? "text-foreground" : "text-muted-foreground"}
      >
        {props.label}
      </Text>
      <Icon
        name="chevronDown"
        size="sm"
        tone={props.active ? "foreground" : "muted-foreground"}
      />
    </View>
  );
}

export function SubmissionsTab(props: {
  page: SubmissionsPage;
  platforms: readonly string[];
  filter: SubmissionsFilter;
  hasConfiguredAccounts?: boolean;
  /** Lowercase canonical keys currently open in 「做题」 (Phase 10.5 §1.5). */
  inPracticeKeys?: ReadonlySet<string>;
  /** Opens the recent official contest upsolve importer (Phase 10.5 §2.2). */
  onOpenImportContest?: () => void;
  /** Test seam for 「加入做题」. */
  submitRecord?: (reqJson: string) => { ok: boolean; error?: string | null };
  onFilterChange: (next: SubmissionsFilter) => void;
  onPageChange: (offset: number) => void;
  onReload: () => void;
  /** Skill-tree alias of an OJ tag (`segtree` -> 线段树); unmatched tags show as the OJ wrote them. */
  tagName?: (tag: string) => string | undefined;
}) {
  const tagLabel = (tag: string) => props.tagName?.(tag) ?? tag;
  const hoveredRowKey = signal<string | undefined>(undefined);

  const patch = (partial: Partial<SubmissionsFilter>) => {
    props.onFilterChange({ ...props.filter, ...partial, sortBy: "submitted_at" });
  };

  const currentMode = (): SubmissionMode => (props.filter.byProblem ? "byProblem" : "raw");

  const setMode = (mode: SubmissionMode) => {
    patch({ byProblem: mode === "byProblem" });
  };

  const currentResultFilter = (): ResultFilterKind => {
    if (props.filter.unsolvedOnly) return "failed";
    if (props.filter.verdict.trim().toUpperCase() === "AC") return "passed";
    return "all";
  };

  const setResultFilter = (kind: string) => {
    if (kind === "passed") {
      patch({ verdict: "AC", unsolvedOnly: false });
    } else if (kind === "failed") {
      // 「未通过的题」 (Phase 10 §3): one row per problem never accepted.
      patch({ verdict: "", unsolvedOnly: true, byProblem: true });
    } else {
      patch({ verdict: "", unsolvedOnly: false });
    }
  };

  const clearFilters = () => {
    props.onFilterChange({
      ...DEFAULT_SUBMISSIONS_FILTER,
      byProblem: props.filter.byProblem,
    });
  };

  const addRow = (row: SubmissionViewRow) => {
    addToPractice(
      {
        url: row.problem_url,
        platform: row.platform,
        problemKey: row.problem_key,
        title: row.problem_title,
        rating: row.raw_rating,
      },
      props.submitRecord,
    );
    props.onReload();
  };

  const openExternal = (url: string | null | undefined) => {
    if (!url) return;
    const res = Preview.openExternalUrl(url);
    if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
  };

  const verdictBadgeBgClass = (verdict: string) => {
    const tone = verdictTone(verdict);
    if (tone === "ac") return "bg-chart-2/15";
    if (tone === "wa") return "bg-destructive/12";
    if (tone === "tle" || tone === "attempted") return "bg-chart-4/15";
    return "bg-muted";
  };

  const verdictBadgeTextClass = (verdict: string) => {
    const tone = verdictTone(verdict);
    if (tone === "ac") return "text-chart-2";
    if (tone === "wa") return "text-destructive";
    if (tone === "tle" || tone === "attempted") return "text-chart-4";
    return "text-secondary-foreground";
  };

  const modeItems = computed(() => [
    { value: "raw" as const, label: t("training.submissions.modeRaw"), testID: "submissions-mode-raw" },
    { value: "byProblem" as const, label: t("training.submissions.modeByProblem"), testID: "submissions-mode-by-problem" },
  ]);

  const effectivePlatforms = computed(() => {
    const set = new Set<string>(props.platforms);
    for (const r of props.page.items) {
      if (r.platform) set.add(r.platform);
    }
    if (props.filter.platform) set.add(props.filter.platform);
    return [...set].sort();
  });

  // Single-platform context enables native difficulty filter (Phase 8E B-6).
  const singleActivePlatform = computed(() => {
    const p = props.filter.platform.trim().toLowerCase();
    if (p) return p;
    const all = effectivePlatforms();
    return all.length === 1 ? all[0].trim().toLowerCase() : "";
  });

  const selectedPlatformSpec = computed(() => {
    const plat = singleActivePlatform();
    if (!plat) return null;
    return ojPlatformsMetadataMap().get(plat)?.difficulty ?? null;
  });

  const platformMenuEntries = computed<MenuEntry[]>(() => [
    {
      id: "",
      label: t("training.submissions.allPlatforms"),
      checked: props.filter.platform === "",
    },
    ...effectivePlatforms().map((plat) => ({
      id: plat,
      label: platformDisplayName(plat, isEn()),
      checked: props.filter.platform === plat,
    })),
  ]);

  const platformChipLabel = () =>
    props.filter.platform
      ? platformDisplayName(props.filter.platform, isEn())
      : t("training.submissions.allPlatforms");

  const resultMenuEntries = computed<MenuEntry[]>(() => [
    {
      id: "all",
      label: t("training.submissions.allVerdicts"),
      checked: currentResultFilter() === "all",
    },
    {
      id: "passed",
      label: t("training.submissions.verdictPassed"),
      checked: currentResultFilter() === "passed",
    },
    {
      id: "failed",
      label: t("training.submissions.verdictFailed"),
      checked: currentResultFilter() === "failed",
    },
  ]);

  const resultChipLabel = () => {
    const cur = currentResultFilter();
    if (cur === "passed") return t("training.submissions.verdictPassed");
    if (cur === "failed") return t("training.submissions.verdictFailed");
    return t("training.submissions.allVerdicts");
  };

  const activeDifficultyPresets = computed<readonly DifficultyPreset[]>(() => {
    const spec = selectedPlatformSpec();
    if (!spec || spec.tiers.length === 0) return DIFFICULTY_PRESETS;
    if (spec.kind === "tiers") {
      return [
        { id: "all", labelZh: "全部难度", labelEn: "All Diff", minRating: null, maxRating: null },
        ...spec.tiers
          .filter((tier) => tier.value != null)
          .map((tier) => ({
            id: `tier-${tier.value}`,
            labelZh: tier.label,
            labelEn: tier.label_en?.trim() || tier.label,
            minRating: tier.value!,
            maxRating: tier.value!,
          })),
      ];
    }
    // kind === "rating": the unified bands (G-2).
    return DIFFICULTY_PRESETS;
  });

  const activeDifficultyPreset = () => {
    const f = props.filter;
    return activeDifficultyPresets().find((p) => p.minRating === f.minRating && p.maxRating === f.maxRating);
  };

  const hasDifficultyFilter = () =>
    props.filter.minRating !== null || props.filter.maxRating !== null;

  const difficultyChipLabel = () => {
    const preset = activeDifficultyPreset();
    if (preset && preset.id !== "all") {
      return zhEn(`难度：${preset.labelZh}`, `Diff: ${preset.labelEn}`);
    }
    if (hasDifficultyFilter()) {
      const { minRating, maxRating } = props.filter;
      const spec = selectedPlatformSpec();
      if (spec?.kind === "tiers" && minRating !== null && minRating === maxRating) {
        const matched = spec.tiers.find((tier) => tier.value === minRating);
        if (matched) {
          const lbl = localizedTierLabel(matched, isEn());
          return zhEn(`难度：${lbl}`, `Diff: ${lbl}`);
        }
      }
      const range =
        minRating !== null && maxRating !== null
          ? minRating === maxRating
            ? String(minRating)
            : `${minRating}–${maxRating}`
          : minRating !== null
            ? `≥${minRating}`
            : `<${maxRating}`;
      return zhEn(`难度：${range}`, `Diff: ${range}`);
    }
    return zhEn("难度：全部", "Diff: All");
  };

  const difficultyMenuEntries = computed<MenuEntry[]>(() =>
    activeDifficultyPresets().map((p) => ({
      id: p.id,
      label: p.id === "all" ? zhEn("全部", "All") : zhEn(p.labelZh, p.labelEn),
      checked: props.filter.minRating === p.minRating && props.filter.maxRating === p.maxRating,
    })),
  );

  const selectDifficultyPreset = (id: string) => {
    const preset = activeDifficultyPresets().find((p) => p.id === id);
    if (!preset) return;
    patch({ minRating: preset.minRating, maxRating: preset.maxRating });
  };

  const activeFilterCount = computed(() => hasActiveSubmissionsFilter(props.filter));
  const rangeStart = () => (props.page.total === 0 ? 0 : props.page.offset + 1);
  const rangeEnd = () => Math.min(props.page.total, props.page.offset + props.page.items.length);
  const hasPrev = () => props.page.offset > 0;
  const hasNext = () => props.page.offset + props.page.limit < props.page.total;

  return (
    <View
      testID="training-submissions-root"
      style={{ flex: 1, height: "100%", minHeight: 0, overflow: "hidden", flexDirection: "column" }}
    >
      {/* No records at all (no filter): the anchored empty state alone, no filter bar (Phase 9D G-3) */}
      <If
        when={props.page.items.length > 0 || Boolean(activeFilterCount())}
        else={
          <EmptyState
            testID="training-submissions-empty"
            inset={TOOLBAR}
            icon="activity"
            title={t("training.empty.title")}
            hint={
              props.hasConfiguredAccounts === false
                ? t("training.submissions.emptyDescNoAccount")
                : t("training.submissions.emptyDesc")
            }
          />
        }
      >
        {/* Single-row filter toolbar (Phase 8E B-6), inner row centered at maxWidth 1120 */}
        <View
          class="border-b border-border bg-card/50"
          style={{
            paddingTop: SPACE[12],
            paddingBottom: SPACE[12],
            paddingLeft: SPACE[20],
            paddingRight: SPACE[20],
            alignItems: "center",
            flexShrink: 0,
          }}
        >
          <View
            style={{
              width: "100%",
              maxWidth: 1120,
              flexDirection: "row",
              alignItems: "center",
              flexWrap: "wrap",
              gap: SPACE[8],
            }}
          >
          <SearchInput
            testID="submissions-search"
            value={props.filter.search}
            placeholder={t("training.submissions.searchPlaceholder")}
            onChange={(v) => patch({ search: v })}
            style={{ width: 220 }}
          />

          {/* Platform dropdown (hidden when <= 1 platform) */}
          <If when={effectivePlatforms().length > 1}>
            <AppMenu
              entries={platformMenuEntries()}
              onSelect={(plat) => patch({ platform: plat, minRating: null, maxRating: null })}
              minWidth={140}
              trigger={
                <DropdownChip
                  testID="submissions-platform-menu"
                  label={platformChipLabel()}
                  active={props.filter.platform !== ""}
                />
              }
            />
          </If>

          {/* Result dropdown (All / Passed / Not Passed) */}
          <AppMenu
            entries={resultMenuEntries()}
            onSelect={setResultFilter}
            minWidth={124}
            trigger={
              <DropdownChip
                testID="submissions-verdict-menu"
                label={resultChipLabel()}
                active={currentResultFilter() !== "all"}
              />
            }
          />

          {/* Native difficulty dropdown: shown ONLY when a single platform is active */}
          <If when={singleActivePlatform() !== ""}>
            <AppMenu
              entries={difficultyMenuEntries()}
              onSelect={selectDifficultyPreset}
              minWidth={148}
              trigger={
                <DropdownChip
                  testID="submissions-diff-menu"
                  label={difficultyChipLabel()}
                  active={hasDifficultyFilter()}
                />
              }
            />
          </If>

          <If when={props.filter.tag !== ""}>
            <View
              testID="submissions-active-tag-chip"
              onPress={() => patch({ tag: "" })}
              class={`bg-accent border border-foreground/40 active:opacity-90 ${FOCUS_RING}`}
              style={{
                height: CONTROL.md,
                maxWidth: 200,
                paddingLeft: SPACE[8],
                paddingRight: SPACE[6],
                borderRadius: RADIUS.sm,
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[4],
                flexShrink: 0,
                ...colorTransition(),
              }}
            >
              <Text
                style={{
                  fontSize: FONT_SIZE.caption,
                  fontWeight: FONT_WEIGHT.semibold,
                  fontVariant: ["tabular-nums"],
                  flexShrink: 1,
                  minWidth: 0,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
                class="text-foreground"
              >
                {`#${formatTagLabel(props.filter.tag, isEn())}`}
              </Text>
              <Icon name="x" size="sm" tone="foreground" />
            </View>
          </If>

          <If when={activeFilterCount()}>
            <Btn
              testID="submissions-clear-filters"
              label={t("training.submissions.clearFilters")}
              icon="filterX"
              variant="ghost"
              onPress={clearFilters}
            />
          </If>

          <View style={{ flex: 1 }} />

          <If when={!info().readOnly && Boolean(props.onOpenImportContest)}>
            <Btn
              testID="submissions-import-contest-btn"
              label={t("training.practice.importOfficialContest")}
              icon="listPlus"
              variant="outline"
              onPress={() => props.onOpenImportContest?.()}
            />
          </If>

          <Segmented
            items={modeItems()}
            value={currentMode()}
            onChange={setMode}
            autoWidth
          />
          </View>
        </View>

        {/* Submissions list */}
        <Scroll
          testID="training-submissions-scroll"
          style={{ flex: 1, minHeight: 0 }}
          contentStyle={{ alignItems: "center", padding: SPACE[20], paddingBottom: SPACE[32] }}
        >
          <View style={{ width: "100%", maxWidth: 1120, gap: SPACE[12] }}>
          <If
            when={props.page.items.length > 0}
            else={
              <View testID="training-submissions-filter-empty" style={{ flex: 1 }}>
                <FilterEmpty
                  message={t("training.submissions.emptyTitle")}
                  clearLabel={t("training.submissions.clearFilters")}
                  onClear={clearFilters}
                />
              </View>
            }
          >
            <View
              testID="training-submissions-table"
            >
              <Each of={props.page.items} key={(r) => `${r.platform}:${r.submission_id}:${r.problem_key}`}>
                {(row, idx) => {
                  const key = () => `${row().platform}:${row().submission_id}:${row().problem_key}`;
                  const isLocal = () => row().platform.trim().toLowerCase() === "local";
                  const libId = () => row().library_problem_id;
                  const readOnly = () => info().readOnly;
                  const isHovered = () => hoveredRowKey() === key();
                  const alreadyInPractice = () => {
                    const set = props.inPracticeKeys;
                    if (!set || set.size === 0) return false;
                    const ck = practiceCanonicalKey(row().platform, row().problem_key, row().library_problem_id);
                    return Boolean(ck && set.has(ck));
                  };
                  return (
                    <View>
                      <If when={idx() > 0}>
                        <View style={{ height: 1 }} class="bg-border" />
                      </If>
                      <View
                        testID={`submission-row-${row().platform}-${row().problem_key}`}
                        onMouseEnter={() => hoveredRowKey.set(key())}
                        onMouseLeave={() => {
                          if (hoveredRowKey() === key()) hoveredRowKey.set(undefined);
                        }}
                        class="hover:bg-muted/40"
                        style={{
                          height: ROW.table,
                          paddingLeft: SPACE[4],
                          paddingRight: SPACE[4],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[8],
                          ...colorTransition(),
                        }}
                      >
                        {/* P-1: fixed gray key column, title (no repeated key / contest letter), tags on the same line */}
                        <TruncText
                          style={{ width: 96, flexShrink: 0, fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
                          class="text-muted-foreground"
                        >
                          {formatSubmissionTitle(row()).key}
                        </TruncText>
                        <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <TruncText
                            onPress={row().problem_url ? () => openExternal(row().problem_url) : undefined}
                            style={{ fontSize: FONT_SIZE.body, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                            class={row().problem_url ? `text-foreground hover:text-ring ${FOCUS_RING}` : "text-foreground"}
                          >
                            {formatSubmissionTitle(row()).title}
                          </TruncText>
                          <If when={row().tags.filter((tg) => !isHiddenInternalTag(tg)).length > 0}>
                            <TruncText
                              style={{ fontSize: FONT_SIZE.caption, flexShrink: 2, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                              class="text-muted-foreground"
                            >
                              {row()
                                .tags.filter((tg) => !isHiddenInternalTag(tg))
                                .map((tag) => tagLabel(tag))
                                .join("  ")}
                            </TruncText>
                          </If>
                        </View>

                        {/* Native difficulty badge (read-only; no priority override modal, Phase 8E B-1) */}
                        <View
                          testID={`submission-diff-${row().platform}-${row().problem_key}`}
                          style={{
                            minWidth: 56,
                            maxWidth: 112,
                            alignItems: "center",
                            justifyContent: "center",
                            flexShrink: 0,
                          }}
                        >
                          <RatingBadge
                            tone="oj"
                            rating={row().raw_rating}
                            platform={row().platform}
                            label={row().difficulty_label}
                            labelEn={row().difficulty_label_en}
                            color={row().difficulty_color}
                          />
                        </View>

                        {/* Verdict + fixed-width attempt-count slot so verdict column stays 100% aligned */}
                        <View
                          tooltip={row().language ? tip(row().language!) : undefined}
                          style={{ width: 92, flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}
                        >
                          <View style={{ flex: 1, flexDirection: "row", justifyContent: "flex-end" }}>
                            <View
                              class={verdictBadgeBgClass(row().verdict)}
                              style={{ height: 20, paddingLeft: SPACE[6], paddingRight: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center" }} // token-exempt: compact verdict badge height
                            >
                              <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class={verdictBadgeTextClass(row().verdict)}>
                                {verdictDisplayLabel(row().verdict, isEn())}
                              </Text>
                            </View>
                          </View>
                          <View style={{ width: 28, alignItems: "flex-start", flexShrink: 0 }}>
                            <If when={props.filter.byProblem && row().attempt_count > 1}>
                              <Text style={{ fontSize: FONT_SIZE.micro, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                                {`×${row().attempt_count}`}
                              </Text>
                            </If>
                          </View>
                        </View>

                        {/* Submitted time */}
                        <View style={{ width: 116, flexShrink: 0, alignItems: "flex-end" }}>
                          <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                            {formatSubmissionTime(row().submitted_at)}
                          </Text>
                        </View>

                        {/* Hover-only 「加入做题」 on unsolved rows (or muted 「已在做题」 when already queued); a weak 「在出题中打开」 for library problems */}
                        <View style={{ width: 200, flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[4], flexShrink: 0 }}>
                          <If when={!row().solved && !isLocal() && alreadyInPractice()}>
                            <Text
                              testID={`submission-in-practice-${row().problem_key}`}
                              style={{ fontSize: FONT_SIZE.micro, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 0 }}
                              class="text-muted-foreground"
                            >
                              {t("training.practice.alreadyInPractice")}
                            </Text>
                          </If>
                          <View
                            style={{
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[4],
                              opacity: isHovered() ? 1 : 0,
                              pointerEvents: isHovered() ? "auto" : "none",
                              ...colorTransition(),
                            }}
                          >
                            <If when={!row().solved && !isLocal() && !readOnly() && !alreadyInPractice()}>
                              <Btn
                                testID={`submission-add-${row().problem_key}`}
                                label={t("training.practice.addToPractice")}
                                variant="ghost"
                                size="sm"
                                onPress={() => addRow(row())}
                              />
                            </If>
                            <If when={libId()}>
                              <Btn
                                testID={`submission-open-${row().problem_key}`}
                                label={t("training.practice.openInAuthoring")}
                                variant="ghost"
                                size="sm"
                                onPress={() => openStudio({ target: "problem", id: libId()! })}
                              />
                            </If>
                          </View>
                        </View>
                      </View>
                    </View>
                  );
                }}
              </Each>
            </View>

            {/* Pagination bar */}
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
              <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                {t("training.submissions.pageSummary", {
                  start: rangeStart(),
                  end: rangeEnd(),
                  total: props.page.total,
                })}
              </Text>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Btn
                  testID="submissions-prev-page"
                  label={t("training.submissions.prevPage")}
                  variant="outline"
                  disabled={!hasPrev()}
                  onPress={() => props.onPageChange(Math.max(0, props.page.offset - props.page.limit))}
                />
                <Btn
                  testID="submissions-next-page"
                  label={t("training.submissions.nextPage")}
                  variant="outline"
                  disabled={!hasNext()}
                  onPress={() => props.onPageChange(props.page.offset + props.page.limit)}
                />
              </View>
            </View>
          </If>
          </View>
        </Scroll>
      </If>
    </View>
  );
}
