// 训练 → 做题 右栏详情面板 (S2 / S10):
// 标题（第一行题号+限制 caption/muted，第二行题名 title）
// + 一行操作（主按钮「做题」+ 图标按钮：在编辑器中打开、在 OJ 打开、⋯）
// + 属性表（状态 ▾ / 难度 ▾ / 标签 / 样例 N 组，固定行高，无值显示「—」，切题不跳动）
// + 下方提交记录、笔记时间线与来源。

import { Clipboard, computed, effect, Scroll, signal, Text, View, type JSX } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, Chevron, createTransientFlag, DifficultyDot, FOCUS_RING, IconBtn, tip, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { asDifficulty, DIFFICULTY_LEVELS, difficultyLabel } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { notesListAsync } from "../notes/notesBridge";
import type { NoteView } from "../notes/types";
import { formatClockHms } from "../info/infoLogic";
import { practiceLocalRevision } from "../practice/companionStore";
import { notesEnabled, openNewSnippetModal, openNotes, preview, revision, spaceEnabled } from "../store";
import { MONO } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE, TYPE } from "../tokens";
import type { PracticeSourcePreview } from "../workspaceProfile";
import { isEn } from "./locale";
import type { PracticeEntry } from "./practiceGroups";
import { problemIdentity } from "./problemIdentity";
import { buildPracticeSnippetSeed } from "./promotePracticeSnippet";
import {
  formatTagLabel,
  isPracticeDone,
  type PracticeStatus,
  type SubmissionViewRow,
  verdictDisplayLabel,
  verdictTone,
} from "./types";

const STATUS_ORDER: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac"];
const PROP_LABEL_W = 56;
const CODE_PREVIEW_COLLAPSED_LINES = 18;
const CODE_PREVIEW_MAX_COLLAPSED_HEIGHT = 280;

function openExternal(url: string | null | undefined) {
  if (!url) return;
  Preview.openExternalUrl(url);
}

function formatRelUnix(unixSec: number, english: boolean): string {
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSec);
  if (diff < 60) return english ? "Just now" : "刚刚";
  if (diff < 3600) return english ? `${Math.floor(diff / 60)}m ago` : `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return english ? `${Math.floor(diff / 3600)}h ago` : `${Math.floor(diff / 3600)} 小时前`;
  const days = Math.floor(diff / 86400);
  if (days < 30) return english ? `${days}d ago` : `${days} 天前`;
  const d = new Date(unixSec * 1000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function noteSummary(body: string): string {
  const first = body
    .split("\n")
    .map((l) => l.replace(/^#+\s*/, "").trim())
    .find((l) => l.length > 0);
  return first || body.trim().slice(0, 80);
}

export interface VpGroupDetailContext {
  sessionId: string;
  contestId: string;
  title: string;
  active: boolean;
  remainingSec: number;
}

export interface PracticeDetailPaneProps {
  entry: PracticeEntry | null;
  readOnly: boolean;
  /** S10: selected VP group info so 「结束 VP」 lives in the VP group's detail. */
  vpGroupContext?: VpGroupDetailContext | null;
  onSetStatus: (key: string, status: PracticeStatus | "clear") => void;
  onSetDifficulty: (key: string, level: number | null) => void;
  onOpenBench?: (entry: PracticeEntry) => void;
  onOpenInEditor?: (entry: PracticeEntry) => void;
  onBindContest?: (contestId: string, currentUrl: string) => void;
  onOpenVp?: (sessionId: string) => void;
  onFinishVp?: (sessionId: string) => void;
  onOpenLibrary?: (problemId: string) => void;
  fetchSubmissions?: (platform: string, problemKey: string) => SubmissionViewRow[];
  /** Test seam for reading local source preview (`practiceReadSource`). */
  readLocalSource?: (dir: string) => PracticeSourcePreview | null;
}

interface LocalPracticeSummary {
  dir: string;
  log_key: string;
  sample_count?: number;
  meta?: {
    time_limit_ms?: number | null;
    memory_limit_mb?: number | null;
  };
}

function formatTimeLimit(ms: number | null | undefined): string {
  if (!ms || ms <= 0) return "";
  return ms % 1000 === 0 ? `${ms / 1000} s` : `${(ms / 1000).toFixed(1)} s`;
}

function formatLimits(ms: number | null | undefined, mb: number | null | undefined): string {
  const parts: string[] = [];
  const tStr = formatTimeLimit(ms);
  if (tStr) parts.push(tStr);
  if (mb && mb > 0) parts.push(`${mb} MB`);
  return parts.join("  ");
}

function PropRow(props: { label: string; testID?: string; children: JSX.Element }) {
  return (
    <View
      testID={props.testID}
      style={{
        height: ROW.table,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[12],
      }}
    >
      <Text
        style={{ ...TYPE.caption, width: PROP_LABEL_W, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
        class="text-secondary-foreground"
      >
        {props.label}
      </Text>
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center" }}>
        {props.children}
      </View>
    </View>
  );
}

export function PracticeDetailPane(props: PracticeDetailPaneProps) {
  const entry = () => props.entry;

  const identity = computed(() => {
    const e = entry();
    if (!e) return null;
    return problemIdentity({
      platform: e.platform,
      problemKey: e.problemKey,
      title: e.title,
      slug: e.slug ?? e.key,
      isEn: isEn(),
    });
  });

  const localByKey = computed<Map<string, LocalPracticeSummary>>(() => {
    revision();
    practiceLocalRevision();
    const map = new Map<string, LocalPracticeSummary>();
    try {
      const res = preview.practiceLocalList?.();
      if (!res || !res.ok || !res.reportJson) return map;
      const parsed = JSON.parse(res.reportJson) as { problems?: LocalPracticeSummary[] };
      for (const item of parsed.problems ?? []) {
        if (item.log_key) map.set(item.log_key.trim().toLowerCase(), item);
      }
    } catch {
      // Ignore in headless tests without a native bridge.
    }
    return map;
  });

  const localEntry = computed<LocalPracticeSummary | undefined>(() => {
    const e = entry();
    if (!e) return undefined;
    return localByKey().get(e.key.trim().toLowerCase());
  });

  const codeExpanded = signal(false);
  const codeCopied = createTransientFlag(1200);

  effect(() => {
    void entry()?.key;
    codeExpanded.set(false);
  });

  const localSource = computed<PracticeSourcePreview | null>(() => {
    revision();
    practiceLocalRevision();
    const dir = localEntry()?.dir;
    if (!dir) return null;
    try {
      if (props.readLocalSource) {
        const custom = props.readLocalSource(dir);
        return custom && custom.exists && custom.code.trim().length > 0 ? custom : null;
      }
      const res = preview.practiceReadSource?.(dir);
      if (!res || !res.ok || !res.reportJson) return null;
      const parsed = JSON.parse(res.reportJson) as Partial<PracticeSourcePreview>;
      if (!parsed.exists || typeof parsed.code !== "string" || parsed.code.trim().length === 0) {
        return null;
      }
      const lines = parsed.code.replace(/\r\n/g, "\n").split("\n");
      return {
        exists: true,
        file_name: parsed.file_name || "main.cpp",
        code: parsed.code,
        total_lines: typeof parsed.total_lines === "number" && parsed.total_lines > 0 ? parsed.total_lines : lines.length,
        truncated: Boolean(parsed.truncated),
      };
    } catch {
      return null;
    }
  });

  const canPromoteSnippet = computed(() =>
    Boolean(localSource()) && spaceEnabled("snippets") && !props.readOnly,
  );

  const resolveDetailTitle = (e: PracticeEntry): string => {
    const id = identity();
    const rawCode = (e.vp ? e.code : id?.code) || "";
    let base = (id?.title || e.title || "").trim();
    const c = rawCode.trim();
    if (base && c && base.toLowerCase().startsWith(c.toLowerCase())) {
      const rest = base.slice(c.length).replace(/^[\s.:：\-—]+/, "").trim();
      if (rest) base = rest;
    }
    if (e.vp && base) {
      const lbl = e.vp.label.trim();
      if (lbl && base.toLowerCase().startsWith(lbl.toLowerCase())) {
        const rest = base.slice(lbl.length).replace(/^[\s.:：\-—]+/, "").trim();
        if (rest) base = rest;
      }
    }
    return base || c || e.code || e.key;
  };

  const promoteCurrentSource = () => {
    const e = entry();
    const src = localSource();
    if (!e || !src || !canPromoteSnippet()) return;
    openNewSnippetModal(
      buildPracticeSnippetSeed({
        code: src.code,
        title: resolveDetailTitle(e),
        sourceProblem: e.key,
      }),
    );
  };

  const copyCurrentSource = () => {
    const src = localSource();
    if (!src) return;
    void Clipboard.writeText(src.code);
    codeCopied.trigger();
  };

  const limitsLabel = computed(() => {
    const meta = localEntry()?.meta;
    return formatLimits(meta?.time_limit_ms, meta?.memory_limit_mb);
  });

  const sampleCount = computed(() => localEntry()?.sample_count ?? 0);

  const submissions = computed<SubmissionViewRow[]>(() => {
    revision();
    const e = entry();
    if (!e || !e.platform || !e.problemKey) return [];
    if (props.fetchSubmissions) return props.fetchSubmissions(e.platform, e.problemKey);
    try {
      const res = preview.trainingSubmissions({
        platform: e.platform,
        problemKey: e.problemKey,
        limit: 50,
        offset: 0,
      });
      if (!res.ok || !res.reportJson) return [];
      const page = JSON.parse(res.reportJson) as { items?: SubmissionViewRow[] };
      return page.items ?? [];
    } catch {
      return [];
    }
  });

  const problemTags = computed<string[]>(() => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const s of submissions()) {
      for (const raw of s.tags ?? []) {
        const label = formatTagLabel(raw, isEn());
        const key = label.toLowerCase();
        if (label && !seen.has(key)) {
          seen.add(key);
          out.push(label);
        }
      }
    }
    return out;
  });

  const linkedNotes = signal<NoteView[]>([]);
  let notesReqSeq = 0;
  effect(() => {
    void revision();
    const e = entry();
    const enabled = notesEnabled();
    if (!e || !enabled) {
      notesReqSeq += 1;
      linkedNotes.set([]);
      return;
    }
    const seq = ++notesReqSeq;
    const linkKey = `problems:${e.key}`;
    queueMicrotask(() => {
      void notesListAsync({ link: linkKey, limit: 10 }).then((res) => {
        if (seq !== notesReqSeq) return;
        linkedNotes.set(res.notes);
      });
    });
  });

  const statusLabel = (s: PracticeStatus) =>
    s === "none" ? t("training.practice.status.todo") : t(`training.practice.status.${s}`);

  const statusMenuEntries = computed<MenuEntry[]>(() => {
    const e = entry();
    if (!e) return [];
    return STATUS_ORDER.map((s) => ({
      id: s,
      label: statusLabel(s),
      checked: e.status === s,
    }));
  });

  const difficultyMenuEntries = computed<MenuEntry[]>(() => {
    const e = entry();
    if (!e) return [];
    const items: MenuEntry[] = DIFFICULTY_LEVELS.map((d) => ({
      id: String(d),
      label: difficultyLabel(d),
      checked: e.difficulty === d,
      swatch: <DifficultyDot level={d} />,
    }));
    if (e.difficulty != null) {
      items.push({ separator: true, id: "sep-clear-diff" });
      items.push({ id: "clear", label: t("difficulty.clear") });
    }
    return items;
  });

  const moreEntries = computed<MenuEntry[]>(() => {
    const e = entry();
    if (!e) return [];
    const items: MenuEntry[] = [];
    if (localEntry()?.dir) {
      items.push({ id: "reveal", label: t("bench.revealDir"), icon: "folderOpen" });
    }
    if (canPromoteSnippet()) {
      items.push({ id: "promote-snippet", label: t("snippets.action.promoteToSnippet"), icon: "codeXml" });
    }
    if (e.vp && props.onBindContest && !props.readOnly) {
      items.push({ id: "bind-contest", label: t("training.practice.bindContest"), icon: "link" });
    }
    if (e.libraryProblemId && props.onOpenLibrary) {
      items.push({ id: "library", label: t("training.practice.openInAuthoring"), icon: "fileText" });
    }
    if (!props.readOnly) {
      if (items.length > 0) items.push({ separator: true, id: "sep-remove" });
      items.push({
        id: "remove",
        label: t("bench.removeFromPractice"),
        icon: "trash",
        destructive: true,
      });
    }
    return items;
  });

  const verdictColorClass = (v: string) => {
    const tone = verdictTone(v);
    if (tone === "ac") return "text-chart-2";
    if (tone === "wa" || tone === "tle") return "text-destructive";
    return "text-secondary-foreground";
  };

  return (
    <View
      testID="practice-detail-pane"
      class="bg-card border-l border-border"
      style={{ flexBasis: 340, flexGrow: 0, flexShrink: 1, minWidth: 320, minHeight: 0, flexDirection: "column" }}
    >
      <If
        when={entry()}
        else={
          <If
            when={props.vpGroupContext}
            else={
              <View style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[24] }}>
                <SectionEmpty message={t("training.practice.detail.empty")} style={{ maxWidth: 240 }} />
              </View>
            }
          >
            {(vp) => (
              <View style={{ flex: 1, padding: SPACE[20], gap: SPACE[16] }}>
                <View style={{ gap: SPACE[4] }}>
                  <If when={vp().active}>
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-secondary-foreground">
                        {t("training.practice.remaining", { time: formatClockHms(vp().remainingSec) })}
                      </Text>
                    </View>
                  </If>
                  <TruncText style={{ ...TYPE.title, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 2, textOverflow: "ellipsis" }} class="text-foreground">
                    {vp().title}
                  </TruncText>
                </View>
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                  <If when={props.onOpenVp}>
                    <Btn
                      testID="practice-vp-detail-board"
                      variant="outline"
                      icon="trophy"
                      label={t("training.practice.viewContest")}
                      onPress={() => props.onOpenVp?.(vp().sessionId)}
                    />
                  </If>
                  <If when={vp().active && props.onFinishVp}>
                    <Btn
                      testID="practice-vp-detail-finish"
                      variant="outline"
                      label={t("training.practice.vp.finish")}
                      onPress={() => props.onFinishVp?.(vp().sessionId)}
                    />
                  </If>
                </View>
              </View>
            )}
          </If>
        }
      >
        {() => {
          const e = () => entry()!;
          const rawCode = () => (e().vp ? e().code : identity()?.code) || "";
          const detailTitle = () => {
            let base = (identity()?.title || e().title || "").trim();
            const c = rawCode().trim();
            if (base && c && base.toLowerCase().startsWith(c.toLowerCase())) {
              const rest = base.slice(c.length).replace(/^[\s.:：\-—]+/, "").trim();
              if (rest) base = rest;
            }
            if (e().vp && base) {
              const lbl = e().vp!.label.trim();
              if (lbl && base.toLowerCase().startsWith(lbl.toLowerCase())) {
                const rest = base.slice(lbl.length).replace(/^[\s.:：\-—]+/, "").trim();
                if (rest) base = rest;
              }
            }
            return base || c || e().code || e().key;
          };
          // R7: small identity line only when distinct from the large title (omitted for local/manual problems).
          const codeText = () => {
            const c = rawCode().trim();
            if (!c) return "";
            return c.toLowerCase() === detailTitle().trim().toLowerCase() ? "" : c;
          };
          return (
            <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
              {/* 1. Title + single-line actions (S2 / R7) */}
              <View
                class="border-b border-border"
                style={{
                  paddingHorizontal: SPACE[20],
                  paddingVertical: SPACE[16],
                  gap: SPACE[12],
                  flexShrink: 0,
                }}
              >
                <View style={{ gap: SPACE[2], minWidth: 0 }}>
                  <If when={codeText() || limitsLabel()}>
                    <View style={{ minHeight: 16, flexDirection: "row", alignItems: "center", gap: SPACE[12], minWidth: 0 }}>
                      <If when={codeText()}>
                        <Text
                          testID="practice-detail-code"
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }}
                          class="text-secondary-foreground"
                        >
                          {codeText()}
                        </Text>
                      </If>
                      <If when={limitsLabel()}>
                        <Text
                          testID="practice-detail-limits"
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                          class="text-secondary-foreground"
                        >
                          {limitsLabel()}
                        </Text>
                      </If>
                    </View>
                  </If>
                  <TruncText
                    testID="practice-detail-title"
                    tooltip={
                      !e().vp && identity()?.isManual && identity()?.slug && identity()?.slug !== identity()?.title
                        ? tip(identity()!.slug)
                        : undefined
                    }
                    style={{ ...TYPE.title, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 2, textOverflow: "ellipsis" }}
                    class="text-foreground"
                  >
                    {detailTitle()}
                  </TruncText>
                </View>

                <View testID="practice-detail-actions" style={{ flexDirection: "row", flexWrap: "nowrap", alignItems: "center", gap: SPACE[8] }}>
                  <If when={props.onOpenBench}>
                    <Btn
                      testID="practice-detail-solve"
                      variant="primary"
                      icon="play"
                      label={t("training.practice.openBench")}
                      onPress={() => props.onOpenBench?.(e())}
                    />
                  </If>
                  <If when={props.onOpenInEditor}>
                    <IconBtn
                      testID="practice-detail-editor"
                      icon="squareCode"
                      tooltip={tip(t("bench.openEditor"))}
                      onPress={() => props.onOpenInEditor?.(e())}
                    />
                  </If>
                  <IconBtn
                    testID="practice-detail-oj"
                    icon="externalLink"
                    disabled={!e().url}
                    tooltip={tip(t("bench.openPage"))}
                    onPress={() => openExternal(e().url)}
                  />
                  <If when={moreEntries().length > 0}>
                    <AppMenu
                      entries={moreEntries()}
                      align="end"
                      minWidth={180}
                      onSelect={(id) => {
                        if (id === "reveal") {
                          const dir = localEntry()?.dir;
                          if (dir) void preview.revealInFolder?.(dir);
                        } else if (id === "promote-snippet") {
                          promoteCurrentSource();
                        } else if (id === "bind-contest" && e().vp) {
                          props.onBindContest?.(e().vp!.contestId, e().vp!.bindingUrl ?? "");
                        } else if (id === "library" && e().libraryProblemId) {
                          props.onOpenLibrary?.(e().libraryProblemId!);
                        } else if (id === "remove") {
                          props.onSetStatus(e().key, "clear");
                        }
                      }}
                      trigger={<IconBtn testID="practice-detail-more" icon="ellipsis" tooltip={tip(t("bench.more"))} />}
                    />
                  </If>
                </View>
              </View>

              {/* Scrollable flat sections */}
              <Scroll smoothWheel style={{ flex: 1, minHeight: 0 }} contentStyle={{ paddingBottom: SPACE[32] }}>
                {/* 2. Property table: fixed row heights, "—" for empty values (S2) */}
                <View
                  testID="practice-detail-props"
                  class="border-b border-border"
                  style={{ paddingHorizontal: SPACE[20], paddingVertical: SPACE[12] }}
                >
                  {/* Status (R5: circle-dashed secondary-foreground for attempted, check chart-2 0.7 for ac, none for todo) */}
                  <PropRow label={t("training.practice.prop.status")} testID="practice-detail-prop-status">
                    <If
                      when={!props.readOnly}
                      else={
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                          <If when={e().status === "attempted"}>
                            <Icon name="circleDashed" size="sm" tone="secondary-foreground" />
                          </If>
                          <If when={isPracticeDone(e().status)}>
                            <View style={{ opacity: 0.7 }}>
                              <Icon name="check" size="sm" tone="chart-2" />
                            </View>
                          </If>
                          <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                            {statusLabel(e().status)}
                          </Text>
                        </View>
                      }
                    >
                      <AppMenu
                        entries={statusMenuEntries()}
                        align="start"
                        minWidth={140}
                        onSelect={(id) => props.onSetStatus(e().key, id as PracticeStatus)}
                        trigger={
                          <View
                            testID="practice-detail-status"
                            class={`hover:bg-muted ${FOCUS_RING}`}
                            style={{
                              height: CONTROL.sm,
                              paddingHorizontal: SPACE[8],
                              marginLeft: -SPACE[8],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[6],
                              ...colorTransition(),
                            }}
                          >
                            <If when={e().status === "attempted"}>
                              <Icon name="circleDashed" size="sm" tone="secondary-foreground" />
                            </If>
                            <If when={isPracticeDone(e().status)}>
                              <View style={{ opacity: 0.7 }}>
                                <Icon name="check" size="sm" tone="chart-2" />
                              </View>
                            </If>
                            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                              {statusLabel(e().status)}
                            </Text>
                            <Chevron />
                          </View>
                        }
                      />
                    </If>
                  </PropRow>

                  {/* Difficulty: rated = single pill opening 5-level menu; unrated = 5 clickable dots */}
                  <PropRow label={t("difficulty.title")} testID="practice-detail-prop-difficulty">
                    <If
                      when={asDifficulty(e().difficulty) != null}
                      else={
                        <View
                          testID="practice-detail-diff-dots"
                          style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], marginLeft: -SPACE[4] }}
                        >
                          <Each of={[...DIFFICULTY_LEVELS]} key={(d) => String(d)}>
                            {(d) => (
                              <View
                                testID={`practice-detail-diff-${d()}`}
                                tooltip={tip(difficultyLabel(d()))}
                                onPress={props.readOnly ? undefined : () => props.onSetDifficulty(e().key, d())}
                                class={`hover:bg-muted ${FOCUS_RING}`}
                                style={{
                                  width: CONTROL.sm,
                                  height: CONTROL.sm,
                                  borderRadius: RADIUS.sm,
                                  alignItems: "center",
                                  justifyContent: "center",
                                  ...colorTransition(),
                                }}
                              >
                                <DifficultyDot level={d()} />
                              </View>
                            )}
                          </Each>
                        </View>
                      }
                    >
                      <If
                        when={!props.readOnly}
                        else={
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                            <DifficultyDot level={asDifficulty(e().difficulty)!} />
                            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                              {difficultyLabel(asDifficulty(e().difficulty)!)}
                            </Text>
                          </View>
                        }
                      >
                        <AppMenu
                          entries={difficultyMenuEntries()}
                          align="start"
                          minWidth={160}
                          onSelect={(id) => {
                            if (id === "clear") props.onSetDifficulty(e().key, null);
                            else props.onSetDifficulty(e().key, Number(id));
                          }}
                          trigger={
                            <View
                              testID="practice-detail-diff-pill"
                              class={`hover:bg-muted ${FOCUS_RING}`}
                              style={{
                                height: CONTROL.sm,
                                paddingHorizontal: SPACE[8],
                                marginLeft: -SPACE[8],
                                borderRadius: RADIUS.sm,
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[6],
                                ...colorTransition(),
                              }}
                            >
                              <DifficultyDot level={asDifficulty(e().difficulty)!} />
                              <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                                {difficultyLabel(asDifficulty(e().difficulty)!)}
                              </Text>
                              <Chevron />
                            </View>
                          }
                        />
                      </If>
                    </If>
                  </PropRow>

                  {/* Tags */}
                  <PropRow label={t("training.practice.prop.tags")} testID="practice-detail-prop-tags">
                    <If
                      when={problemTags().length > 0}
                      else={
                        <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
                          {"—"}
                        </Text>
                      }
                    >
                      <TruncText
                        style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-foreground"
                      >
                        {problemTags().join("  ")}
                      </TruncText>
                    </If>
                  </PropRow>

                  {/* Samples */}
                  <PropRow label={t("training.practice.prop.samples")} testID="practice-detail-prop-samples">
                    <Text
                      style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                      class={sampleCount() > 0 ? "text-foreground" : "text-muted-foreground"}
                    >
                      {sampleCount() > 0 ? t("training.practice.prop.samplesCount", { count: sampleCount() }) : "—"}
                    </Text>
                  </PropRow>
                </View>

                {/* 3. Submissions timeline (R7: caption semibold secondary-foreground, no section dividers) */}
                <View style={{ paddingHorizontal: SPACE[20], paddingTop: SPACE[20], paddingBottom: SPACE[8], gap: SPACE[8] }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-secondary-foreground">
                    {t("training.practice.detail.submissions")}
                  </Text>
                  <If
                    when={submissions().length > 0}
                    else={
                      <Text style={{ ...TYPE.caption }} class="text-muted-foreground">
                        {t("training.practice.detail.noSubmissions")}
                      </Text>
                    }
                  >
                    <View style={{ gap: SPACE[2] }}>
                      <Each of={submissions()} key={(s) => s.submission_id}>
                        {(s) => {
                          const tone = () => verdictTone(s().verdict);
                          return (
                            <View
                              class="border-b border-border/60"
                              style={{
                                height: CONTROL.md,
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[8],
                              }}
                            >
                              <View style={{ width: 14, alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
                                <If when={tone() === "ac"}>
                                  <Icon name="check" size="sm" tone="chart-2" />
                                </If>
                                <If when={tone() === "wa" || tone() === "tle"}>
                                  <Icon name="x" size="sm" tone="destructive" />
                                </If>
                              </View>
                              <Text
                                style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, width: 44, flexShrink: 0, numberOfLines: 1 }}
                                class={verdictColorClass(s().verdict)}
                              >
                                {verdictDisplayLabel(s().verdict, isEn())}
                              </Text>
                              <Text
                                style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                                class="text-secondary-foreground"
                              >
                                {s().language ?? ""}
                              </Text>
                              <Text
                                style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }}
                                class="text-secondary-foreground"
                              >
                                {s().submitted_at > 0 ? formatRelUnix(s().submitted_at, isEn()) : ""}
                              </Text>
                            </View>
                          );
                        }}
                      </Each>
                    </View>
                  </If>
                </View>

                {/* 3.5. Local source code preview (Spec §4.2 & §4.3) */}
                <If when={localSource()}>
                  {(src) => {
                    const allLines = () => src().code.replace(/\r\n/g, "\n").split("\n");
                    const isLong = () => allLines().length > CODE_PREVIEW_COLLAPSED_LINES || src().truncated;
                    const visibleLines = () =>
                      codeExpanded() ? allLines() : allLines().slice(0, CODE_PREVIEW_COLLAPSED_LINES);
                    const lineNumbersText = () =>
                      visibleLines()
                        .map((_, idx) => String(idx + 1))
                        .join("\n");
                    const codeTextBlock = () => visibleLines().join("\n");
                    const gutterWidth = () => Math.max(24, String(visibleLines().length).length * 8 + 8);
                    return (
                      <View
                        testID="practice-detail-local-code"
                        style={{ paddingHorizontal: SPACE[20], paddingTop: SPACE[20], paddingBottom: SPACE[8], gap: SPACE[8] }}
                      >
                        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flex: 1, minWidth: 0 }}>
                            <Text
                              style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, flexShrink: 0 }}
                              class="text-secondary-foreground"
                            >
                              {t("training.practice.detail.localCode")}
                            </Text>
                            <Text
                              testID="practice-detail-code-filename"
                              style={{
                                ...TYPE.caption,
                                fontFamily: MONO,
                                numberOfLines: 1,
                                textOverflow: "ellipsis",
                                flexShrink: 1,
                                minWidth: 0,
                              }}
                              class="text-muted-foreground"
                            >
                              {src().file_name}
                            </Text>
                          </View>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
                            <IconBtn
                              testID="practice-detail-code-copy"
                              icon={codeCopied.active() ? "check" : "copy"}
                              size="sm"
                              tone={codeCopied.active() ? "chart-2" : "muted-foreground"}
                              tooltip={tip(
                                codeCopied.active()
                                  ? t("common.copied")
                                  : t("training.practice.detail.copyCode"),
                              )}
                              onPress={copyCurrentSource}
                            />
                            <If when={canPromoteSnippet()}>
                              <IconBtn
                                testID="practice-detail-code-promote"
                                icon="codeXml"
                                size="sm"
                                tone="muted-foreground"
                                tooltip={tip(t("snippets.action.promoteToSnippet"))}
                                onPress={promoteCurrentSource}
                              />
                            </If>
                          </View>
                        </View>

                        <View
                          testID="practice-detail-code-body"
                          class="bg-muted"
                          style={{
                            borderRadius: RADIUS.sm,
                            paddingVertical: SPACE[8],
                            paddingHorizontal: SPACE[12],
                            maxHeight: codeExpanded() ? undefined : CODE_PREVIEW_MAX_COLLAPSED_HEIGHT,
                            overflow: "hidden",
                          }}
                        >
                          <Scroll horizontal>
                            <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[12] }}>
                              <Text
                                style={{
                                  fontFamily: MONO,
                                  fontSize: FONT_SIZE.caption,
                                  lineHeight: LINE_HEIGHT.caption,
                                  textAlign: "right",
                                  width: gutterWidth(),
                                  flexShrink: 0,
                                }}
                                class="text-muted-foreground"
                              >
                                {lineNumbersText()}
                              </Text>
                              <Text
                                testID="practice-detail-code-content"
                                style={{
                                  fontFamily: MONO,
                                  fontSize: FONT_SIZE.caption,
                                  lineHeight: LINE_HEIGHT.caption,
                                }}
                                class="text-foreground"
                              >
                                {codeTextBlock()}
                              </Text>
                            </View>
                          </Scroll>
                        </View>

                        <If when={isLong()}>
                          <View
                            testID="practice-detail-code-footer"
                            style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}
                          >
                            <View
                              testID="practice-detail-code-toggle"
                              onPress={() => codeExpanded.set(!codeExpanded())}
                              class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                              style={{
                                height: CONTROL.sm,
                                paddingHorizontal: SPACE[6],
                                marginLeft: -SPACE[6],
                                borderRadius: RADIUS.sm,
                                justifyContent: "center",
                                ...colorTransition(),
                              }}
                            >
                              <Text
                                style={{
                                  ...TYPE.caption,
                                  fontVariant: ["tabular-nums"],
                                  numberOfLines: 1,
                                  textOverflow: "ellipsis",
                                }}
                                class="text-secondary-foreground"
                              >
                                {codeExpanded()
                                  ? t("training.practice.detail.collapseCode")
                                  : t("training.practice.detail.expandCode", { count: src().total_lines })}
                              </Text>
                            </View>
                            <If when={props.onOpenInEditor}>
                              <View
                                testID="practice-detail-code-open-editor"
                                onPress={() => props.onOpenInEditor?.(e())}
                                class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                                style={{
                                  height: CONTROL.sm,
                                  paddingHorizontal: SPACE[6],
                                  marginRight: -SPACE[6],
                                  borderRadius: RADIUS.sm,
                                  justifyContent: "center",
                                  ...colorTransition(),
                                }}
                              >
                                <Text
                                  style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                                  class="text-secondary-foreground"
                                >
                                  {t("bench.openEditor")}
                                </Text>
                              </View>
                            </If>
                          </View>
                        </If>
                      </View>
                    );
                  }}
                </If>

                {/* 4. Linked Notes (R7: caption semibold secondary-foreground, no section dividers) */}
                <If when={notesEnabled()}>
                  <View style={{ paddingHorizontal: SPACE[20], paddingTop: SPACE[20], paddingBottom: SPACE[8], gap: SPACE[8] }}>
                    <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-secondary-foreground">
                      {t("training.practice.detail.notes")}
                    </Text>
                    <View style={{ gap: SPACE[4] }}>
                      <Each of={linkedNotes()} key={(n) => n.id}>
                        {(n) => (
                          <View
                            testID={`practice-detail-note-${n().id}`}
                            onPress={() => openNotes({ link: `problems:${e().key}` })}
                            class={`hover:bg-muted ${FOCUS_RING}`}
                            style={{
                              paddingHorizontal: SPACE[8],
                              paddingVertical: SPACE[6],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[8],
                              ...colorTransition(),
                            }}
                          >
                            <Icon name="notebookPen" size="sm" tone="muted-foreground" />
                            <TruncText style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                              {noteSummary(n().body)}
                            </TruncText>
                          </View>
                        )}
                      </Each>
                      <View
                        testID="practice-detail-add-note"
                        onPress={() => openNotes({ link: `problems:${e().key}` })}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.md,
                          paddingHorizontal: SPACE[8],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[6],
                          alignSelf: "flex-start",
                          ...colorTransition(),
                        }}
                      >
                        <Icon name="plus" size="sm" tone="muted-foreground" />
                        <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
                          {t("training.practice.detail.addNote")}
                        </Text>
                      </View>
                    </View>
                  </View>
                </If>

                {/* 5. Sources (contest / sheet / active VP finish) */}
                <If when={Boolean(e().contest || e().sheet || e().vp)}>
                  <View style={{ paddingHorizontal: SPACE[20], paddingTop: SPACE[20], paddingBottom: SPACE[8], gap: SPACE[8] }}>
                    <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-secondary-foreground">
                      {t("training.practice.detail.sources")}
                    </Text>
                    <View style={{ gap: SPACE[4] }}>
                      <If when={e().vp}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                          <View
                            testID="practice-detail-source-vp"
                            onPress={() => props.onOpenVp?.(e().vp!.sessionId)}
                            class={`hover:bg-muted ${FOCUS_RING}`}
                            style={{
                              height: CONTROL.md,
                              paddingHorizontal: SPACE[8],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[8],
                              flexShrink: 1,
                              minWidth: 0,
                              ...colorTransition(),
                            }}
                          >
                            <Icon name="trophy" size="sm" tone="muted-foreground" />
                            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                              {e().contest?.title ?? e().vp!.contestId}
                            </Text>
                          </View>
                          <If when={props.vpGroupContext?.active && props.vpGroupContext.sessionId === e().vp!.sessionId && props.onFinishVp}>
                            <Btn
                              testID="practice-detail-vp-finish"
                              size="sm"
                              variant="outline"
                              label={t("training.practice.vp.finish")}
                              onPress={() => props.onFinishVp?.(e().vp!.sessionId)}
                            />
                          </If>
                        </View>
                      </If>
                      <If when={e().contest && !e().vp}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingHorizontal: SPACE[8], height: CONTROL.sm }}>
                          <Icon name="trophy" size="sm" tone="muted-foreground" />
                          <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                            {e().contest!.title}
                          </Text>
                        </View>
                      </If>
                      <If when={e().sheet}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingHorizontal: SPACE[8], height: CONTROL.sm }}>
                          <Icon name="bookOpen" size="sm" tone="muted-foreground" />
                          <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                            {e().sheet!}
                          </Text>
                        </View>
                      </If>
                    </View>
                  </View>
                </If>
              </Scroll>
            </View>
          );
        }}
      </If>
    </View>
  );
}
