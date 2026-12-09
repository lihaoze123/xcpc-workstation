// 训练 → 做题 右栏详情面板 (Phase 11 §2.6):
// DetailHeader + 平铺区块（无卡片）：
// 1. 头部：平台题号、题名；右侧状态下拉 + 实色主按钮「做题」+ 描边「在编辑器中打开」+ ⋯
// 2. 难度：一行 5 档点选
// 3. 提交记录：该题的 OJ 提交时间线（时间 / 结果 / 语言）
// 4. 笔记：关联本题的笔记列表 + 末行「+ 记笔记」
// 5. 来源：所属题单章节 / 比赛分组，可跳转

import { computed, effect, Scroll, signal, Text, View } from "nsh";
import { Preview } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, Chevron, DifficultyDot, FOCUS_RING, IconBtn, tip, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { DIFFICULTY_LEVELS, difficultyLabel } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { notesListAsync } from "../notes/notesBridge";
import type { NoteView } from "../notes/types";
import { notesEnabled, openNotes, preview, revision } from "../store";
import { MONO } from "../theme";
import { colorTransition, CONTROL, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { isEn } from "./locale";
import type { PracticeEntry } from "./practiceGroups";
import { problemIdentity } from "./problemIdentity";
import {
  type PracticeStatus,
  type SubmissionViewRow,
  verdictDisplayLabel,
  verdictTone,
} from "./types";

const STATUS_ORDER: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac"];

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

export interface PracticeDetailPaneProps {
  entry: PracticeEntry | null;
  readOnly: boolean;
  onSetStatus: (key: string, status: PracticeStatus | "clear") => void;
  onSetDifficulty: (key: string, level: number | null) => void;
  onOpenBench?: (entry: PracticeEntry) => void;
  onOpenInEditor?: (entry: PracticeEntry) => void;
  onBindContest?: (contestId: string, currentUrl: string) => void;
  onOpenVp?: (sessionId: string) => void;
  onOpenLibrary?: (problemId: string) => void;
  fetchSubmissions?: (platform: string, problemKey: string) => SubmissionViewRow[];
}

interface LocalPracticeSummary {
  dir: string;
  log_key: string;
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

export function PracticeDetailPane(props: PracticeDetailPaneProps) {
  const entry = () => props.entry;
  const paneWidth = signal(340);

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

  /** B3: 5 difficulty pills stay on ONE line; tighten padding/gap when narrow, dots + tooltip at narrowest. */
  const diffDensity = computed<"normal" | "compact" | "dots">(() => {
    const innerW = paneWidth() - SPACE[20] * 2;
    if (isEn()) {
      if (innerW >= 380) return "normal";
      if (innerW >= 320) return "compact";
      return "dots";
    }
    if (innerW >= 330) return "normal";
    if (innerW >= 260) return "compact";
    return "dots";
  });

  const localByKey = computed<Map<string, LocalPracticeSummary>>(() => {
    revision();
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

  const limitsLabel = computed(() => {
    const meta = localEntry()?.meta;
    return formatLimits(meta?.time_limit_ms, meta?.memory_limit_mb);
  });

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

  const moreEntries = computed<MenuEntry[]>(() => {
    const e = entry();
    if (!e) return [];
    const items: MenuEntry[] = [];
    if (e.url) {
      items.push({ id: "page", label: t("bench.openPage"), icon: "externalLink" });
    }
    if (localEntry()?.dir) {
      items.push({ id: "reveal", label: t("bench.revealDir"), icon: "folderOpen" });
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
    if (tone === "wa") return "text-destructive";
    if (tone === "tle") return "text-chart-3";
    return "text-muted-foreground";
  };

  return (
    <View
      testID="practice-detail-pane"
      onLayout={(ev) => {
        const w = ev.bounds.size.width;
        if (w > 0 && Math.abs(w - paneWidth()) > 1) paneWidth.set(w);
      }}
      class="bg-card border-l border-border"
      style={{ flexBasis: 340, flexGrow: 0, flexShrink: 1, minWidth: 320, minHeight: 0, flexDirection: "column" }}
    >
      <If
        when={entry()}
        else={
          <View style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[24] }}>
            <SectionEmpty message={t("training.practice.detail.empty")} />
          </View>
        }
      >
        {() => {
          const e = () => entry()!;
          return (
            <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
              {/* 1. Header */}
              <View
                class="border-b border-border"
                style={{
                  paddingHorizontal: SPACE[20],
                  paddingVertical: SPACE[16],
                  gap: SPACE[8],
                  flexShrink: 0,
                }}
              >
                <View style={{ gap: SPACE[2], minWidth: 0 }}>
                  <If when={((e().vp ? e().code : identity()?.code) || "") !== "" || limitsLabel() !== ""}>
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], minWidth: 0 }}>
                      <If when={(e().vp ? e().code : identity()?.code) || ""}>
                        <Text
                          testID="practice-detail-code"
                          style={{ ...TYPE.caption, fontFamily: MONO, numberOfLines: 1 }}
                          class="text-muted-foreground"
                        >
                          {(e().vp ? e().code : identity()?.code) || ""}
                        </Text>
                      </If>
                      <If when={limitsLabel()}>
                        <Text
                          testID="practice-detail-limits"
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                          class="text-muted-foreground"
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
                    {identity()?.title || (e().vp ? e().code : identity()?.code) || e().title || e().code || e().key}
                  </TruncText>
                </View>

                <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}>
                  <If when={!props.readOnly}>
                    <AppMenu
                      entries={statusMenuEntries()}
                      align="start"
                      minWidth={140}
                      onSelect={(id) => props.onSetStatus(e().key, id as PracticeStatus)}
                      trigger={
                        <View
                          testID="practice-detail-status"
                          class={`border border-border hover:bg-muted ${FOCUS_RING}`}
                          style={{
                            height: CONTROL.md,
                            paddingHorizontal: SPACE[8],
                            borderRadius: RADIUS.sm,
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[6],
                            ...colorTransition(),
                          }}
                        >
                          <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                            {statusLabel(e().status)}
                          </Text>
                          <Chevron />
                        </View>
                      }
                    />
                  </If>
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
                    <Btn
                      testID="practice-detail-editor"
                      variant="outline"
                      icon="squareCode"
                      label={t("bench.openEditor")}
                      onPress={() => props.onOpenInEditor?.(e())}
                    />
                  </If>
                  <If when={moreEntries().length > 0}>
                    <AppMenu
                      entries={moreEntries()}
                      align="end"
                      minWidth={180}
                      onSelect={(id) => {
                        if (id === "page") openExternal(e().url);
                        else if (id === "reveal") {
                          const dir = localEntry()?.dir;
                          if (dir) void preview.revealInFolder?.(dir);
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
                {/* 2. Difficulty 5-level row (B3: single line, never wraps) */}
                <View class="border-b border-border" style={{ paddingHorizontal: SPACE[20], paddingVertical: SPACE[16], gap: SPACE[8] }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
                    {t("difficulty.title")}
                  </Text>
                  <View
                    testID="practice-detail-diff-row"
                    style={{
                      flexDirection: "row",
                      flexWrap: "nowrap",
                      alignItems: "center",
                      gap: diffDensity() === "compact" ? SPACE[4] : SPACE[6],
                    }}
                  >
                    <Each of={[...DIFFICULTY_LEVELS]} key={(d) => String(d)}>
                      {(d) => {
                        const active = () => e().difficulty === d();
                        const dotsOnly = () => diffDensity() === "dots";
                        const compact = () => diffDensity() === "compact";
                        return (
                          <View
                            testID={`practice-detail-diff-${d()}`}
                            tooltip={dotsOnly() ? tip(difficultyLabel(d())) : undefined}
                            onPress={
                              props.readOnly
                                ? undefined
                                : () => props.onSetDifficulty(e().key, active() ? null : d())
                            }
                            class={`${active() ? "bg-accent border-border" : "border-transparent hover:bg-muted"} border ${FOCUS_RING}`}
                            style={{
                              height: CONTROL.sm,
                              width: dotsOnly() ? CONTROL.sm : undefined,
                              paddingHorizontal: dotsOnly() ? 0 : compact() ? SPACE[4] : SPACE[8],
                              borderRadius: RADIUS.sm,
                              flexDirection: "row",
                              alignItems: "center",
                              justifyContent: dotsOnly() ? "center" : undefined,
                              gap: compact() ? SPACE[4] : SPACE[6],
                              flexShrink: dotsOnly() ? 0 : 1,
                              minWidth: 0,
                              ...colorTransition(),
                            }}
                          >
                            <DifficultyDot level={d()} />
                            <If when={!dotsOnly()}>
                              <Text
                                style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                                class={active() ? "text-foreground" : "text-muted-foreground"}
                              >
                                {difficultyLabel(d())}
                              </Text>
                            </If>
                          </View>
                        );
                      }}
                    </Each>
                  </View>
                </View>

                {/* 3. Submissions timeline */}
                <View class="border-b border-border" style={{ paddingHorizontal: SPACE[20], paddingVertical: SPACE[16], gap: SPACE[8] }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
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
                        {(s) => (
                          <View
                            class="border-b border-border/60"
                            style={{
                              height: CONTROL.md,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[8],
                            }}
                          >
                            <Text
                              style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, width: 52, flexShrink: 0, numberOfLines: 1 }}
                              class={verdictColorClass(s().verdict)}
                            >
                              {verdictDisplayLabel(s().verdict, isEn())}
                            </Text>
                            <Text
                              style={{ ...TYPE.caption, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                              class="text-muted-foreground"
                            >
                              {s().language ?? ""}
                            </Text>
                            <Text
                              style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }}
                              class="text-muted-foreground"
                            >
                              {s().submitted_at > 0 ? formatRelUnix(s().submitted_at, isEn()) : ""}
                            </Text>
                          </View>
                        )}
                      </Each>
                    </View>
                  </If>
                </View>

                {/* 4. Linked Notes */}
                <If when={notesEnabled()}>
                  <View class="border-b border-border" style={{ paddingHorizontal: SPACE[20], paddingVertical: SPACE[16], gap: SPACE[8] }}>
                    <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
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

                {/* 5. Sources (contest / sheet) */}
                <If when={Boolean(e().contest || e().sheet || e().vp)}>
                  <View style={{ paddingHorizontal: SPACE[20], paddingVertical: SPACE[16], gap: SPACE[8] }}>
                    <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-muted-foreground">
                      {t("training.practice.detail.sources")}
                    </Text>
                    <View style={{ gap: SPACE[4] }}>
                      <If when={e().vp}>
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
                            alignSelf: "flex-start",
                            ...colorTransition(),
                          }}
                        >
                          <Icon name="trophy" size="sm" tone="muted-foreground" />
                          <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                            {e().contest?.title ?? e().vp!.contestId}
                          </Text>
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
