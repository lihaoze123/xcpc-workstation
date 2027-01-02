// A local VP and its review (`docs/specs/info/board-vp.md` §2, §5).
// - Live (`ended_at == null`): one header row (back, title, clock, pause, ⋯, 结束) over a thin
//   progress line with the freeze window tinted; the scoreboard below pins the team's own row,
//   whose cells open a popover to record +AC / +WA and edit or delete earlier runs. Keys: a
//   problem letter opens its popover, Enter records AC, W records WA. Time up ends the VP and
//   opens the review; ending early asks once.
// - Review (`ended_at != null`): the unfrozen standings with one summary line (rank, medal,
//   solved, penalty) and an entry to the round's review notes (笔记, Phase 10 §4.4). What to
//   upsolve lives in 训练 → 做题 (Phase 10 §2.3), where this view opens.

import { cleanup, colorScheme, computed, effect, keymap, signal, Text, untracked, View } from "nsh";
import { Input } from "nsh/base";
import {
  Preview,
  type BoardRunStatusJs,
  type BoardStandingsJs,
  type VpRunJs,
  type VpSessionJs,
} from "xcpc-workstation/native";
import { t } from "../i18n";
import { ErrorDisplay } from "../ErrorDisplay";
import type { UiError } from "../errors";
import { Btn, DelayedSpinner, FOCUS_RING, IconBtn, tip } from "../kit";
import { toUiError } from "../logic";
import { DetailHeader } from "../layout";
import { AppMenu, MoreTrigger, type MenuEntry } from "../Menu";
import { ConfirmDeleteModal, DialogHeader, Modal } from "../Modal";
import { oklchToHex } from "../oklch";
import { bumpInfoRevision } from "./infoStore";
import { notesEnabled, openNotes } from "../notes/notesStore";
import { preview } from "../store/bridge";
import { hasWorkspace, info as workspaceInfo, refresh } from "../store/workspace";
import { noteCount } from "../notes/notesBridge";
import { showErrorToast, showToast } from "../Toast";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { BindUrlModal, type BindTarget, type ParsedBindContestReport } from "../training/BindUrlModal";
import {
  adjustVpElapsed,
  attachVpSession,
  markVpFinished,
  persistVpElapsed,
  runningVpElapsed,
  runningVpPaused,
  runningVpSession,
  runningVpSpeed,
  setVpDuration,
  setVpPaused,
  setVpSpeed,
  subscribeVpTick,
} from "../training/vpSessionStore";
import {
  computeVpProgress,
  formatClockHms,
  formatRunTimestamp,
  isVpFinished,
  isVpStandingsSpoilerSafe,
  resolveProblemLabels,
  vpRemainingSeconds,
} from "./infoLogic";
import { isPodiumMedal, medalAccentStyle, medalLabel, StandingsTable, type PinnedRowConfig } from "./StandingsTable";

const SPEEDS = [1, 2, 5, 10] as const;
const PROGRESS_H = 3;

export function VpView(props: { sessionId: string; active: boolean; onBack: () => void }) {
  const session = signal<VpSessionJs | null>(null);
  const runs = signal<VpRunJs[]>([]);
  const standings = signal<BoardStandingsJs | null>(null);
  const loadingStandings = signal(false);
  const standingsError = signal<UiError | null>(null);
  /** The contest left its source (the source was removed): nothing to retry. */
  const contestGone = signal(false);

  const localElapsed = signal(0);
  const problemUrls = signal<Record<string, string>>({});
  const boundContestUrl = signal("");
  const bindTarget = signal<BindTarget | null>(null);
  const canBindContest = computed(() => hasWorkspace() && !workspaceInfo().readOnly);

  const openProblemIdx = signal<number | null>(null);
  const editingRunId = signal<string | null>(null);
  const editMinuteDraft = signal("");
  const pendingDeleteRun = signal<VpRunJs | null>(null);
  let suppressPopoverClose = false;
  let suppressPopoverTimer: ReturnType<typeof setTimeout> | undefined;
  const dismissDeleteRunModal = () => {
    suppressPopoverClose = true;
    clearTimeout(suppressPopoverTimer);
    pendingDeleteRun.set(null);
    suppressPopoverTimer = setTimeout(() => {
      suppressPopoverClose = false;
    }, 50);
  };
  cleanup(() => clearTimeout(suppressPopoverTimer));

  const teamQuery = signal("");
  const officialOnly = signal(true);

  const finishConfirmOpen = signal(false);
  const finishing = signal(false);

  const finished = computed(() => isVpFinished(session()));
  const attachedToBg = computed(() => !finished() && runningVpSession()?.id === props.sessionId);
  const elapsed = computed(() => (attachedToBg() ? runningVpElapsed() : localElapsed()));
  const paused = computed(() => (attachedToBg() ? runningVpPaused() : false));
  const speed = computed(() => (attachedToBg() ? runningVpSpeed() : 1));
  /** Notes about this round (any of its VPs or problems). */
  const notesCount = () => noteCount(`contest:${session()?.contestId ?? ""}`);
  const durationSeconds = computed(() => standings()?.durationSeconds ?? 18000);
  const frozenSeconds = computed(() => standings()?.frozenSeconds ?? 3600);
  const remaining = computed(() => vpRemainingSeconds(elapsed(), durationSeconds()));
  const progress = computed(() =>
    computeVpProgress(elapsed(), durationSeconds(), frozenSeconds(), session()?.applyFreeze ?? true),
  );
  const problemLabels = computed(() => {
    const st = standings();
    if (st && st.problemStats.length > 0) return st.problemStats.map((p) => p.label);
    return resolveProblemLabels(undefined, 13);
  });

  let standingsRequestSeq = 0;
  let bindingRequestSeq = 0;

  function loadBoundProblemUrls(contestId: string | undefined, immediateReport?: ParsedBindContestReport | null) {
    const seq = ++bindingRequestSeq;
    if (!contestId) {
      problemUrls.set({});
      boundContestUrl.set("");
      return;
    }
    if (immediateReport !== undefined) {
      const binding = immediateReport?.binding;
      if (!binding) {
        problemUrls.set({});
        boundContestUrl.set("");
      } else {
        const map: Record<string, string> = {};
        for (const [label, entry] of Object.entries(binding.problems ?? {})) {
          if (entry.url) map[label] = entry.url;
        }
        problemUrls.set(map);
        boundContestUrl.set(binding.url?.trim() ?? "");
      }
    }
    if (typeof preview.trainingContestBindingAsync !== "function") {
      if (immediateReport === undefined) {
        problemUrls.set({});
        boundContestUrl.set("");
      }
      return;
    }
    void preview
      .trainingContestBindingAsync(contestId)
      .then((res) => {
        if (seq !== bindingRequestSeq) return;
        if (res.ok && res.binding) {
          const view = res.binding;
          const map: Record<string, string> = {};
          for (const p of view.problems) {
            if (p.label && p.url) map[p.label] = p.url;
          }
          problemUrls.set(map);
          boundContestUrl.set(view.bindingUrl?.trim() ?? "");
          return;
        }
        if (immediateReport === undefined) {
          problemUrls.set({});
          boundContestUrl.set("");
        }
      })
      .catch(() => {
        if (seq !== bindingRequestSeq) return;
        if (immediateReport === undefined) {
          problemUrls.set({});
          boundContestUrl.set("");
        }
      });
  }

  /** `syncClock` only on first load: later reloads must not pull the running clock back to its last saved value. */
  function loadSessionAndRuns(syncClock = false) {
    if (!props.sessionId) return;
    const sessionRes = preview.infoGetVpSession(props.sessionId);
    const loaded = sessionRes.ok ? (sessionRes.session ?? null) : null;
    if (loaded) {
      session.set(loaded);
      if (isVpFinished(loaded)) {
        localElapsed.set(loaded.elapsedSeconds);
        markVpFinished(loaded);
      } else if (syncClock || runningVpSession()?.id !== loaded.id) {
        attachVpSession(loaded, standings()?.durationSeconds);
      }
      loadBoundProblemUrls(loaded.contestId);
    }
    const runsRes = preview.infoListVpRuns(props.sessionId);
    runs.set(runsRes.ok ? runsRes.runs : []);
  }

  async function recomputeStandings() {
    if (!props.sessionId) return;
    const seq = ++standingsRequestSeq;
    loadingStandings.set(true);
    standingsError.set(null);
    try {
      const res = await preview.infoComputeVpStandingsAsync(props.sessionId, null, null, null);
      if (seq !== standingsRequestSeq) return;
      if (!res.ok) {
        const gone = res.code === "not_found";
        contestGone.set(gone);
        standingsError.set(gone ? { error: res.error } : toUiError(res));
        return;
      }
      const next = res.standings ?? null;
      if (next) {
        standings.set(next);
        setVpDuration(props.sessionId, next.durationSeconds);
      }
    } finally {
      if (seq === standingsRequestSeq) loadingStandings.set(false);
    }
  }

  function persistElapsed(nextSec: number, refreshBoard = false) {
    const clamped = Math.max(0, Math.min(durationSeconds(), Math.floor(nextSec)));
    if (attachedToBg()) {
      adjustVpElapsed(props.sessionId, clamped);
      const updated = runningVpSession();
      if (updated) session.set(updated);
    } else {
      localElapsed.set(clamped);
    }
    if (refreshBoard) void recomputeStandings();
  }

  function togglePause() {
    if (finished()) return;
    const next = !paused();
    setVpPaused(next);
    if (next) void recomputeStandings();
  }

  function recordRun(problemIndex: number, status: BoardRunStatusJs) {
    if (finished() || !props.sessionId) return;
    persistElapsed(elapsed(), false);
    const res = preview.infoAddVpRun(props.sessionId, {
      problemIndex,
      timestampSeconds: elapsed(),
      status,
      source: "manual",
    });
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "info.vp.recordFailed" });
      return;
    }
    openProblemIdx.set(null);
    loadSessionAndRuns();
    void recomputeStandings();
  }

  function saveRunMinute(run: VpRunJs) {
    if (editingRunId() !== run.id) return;
    editingRunId.set(null);
    const mins = Number.parseInt(editMinuteDraft().trim(), 10);
    if (!Number.isFinite(mins) || mins < 0 || mins * 60 === run.timestampSeconds) return;
    const res = preview.infoUpdateVpRun(run.id, { timestampSeconds: mins * 60 });
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "info.vp.recordFailed" });
      return;
    }
    loadSessionAndRuns();
    void recomputeStandings();
  }

  function deleteRun(run: VpRunJs) {
    if (!props.sessionId) return;
    const res = preview.infoDeleteVpRun(props.sessionId, run.id);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.vp.deleteRun") });
      return;
    }
    loadSessionAndRuns();
    void recomputeStandings();
  }

  function renameTeam(name: string) {
    if (!props.sessionId) return;
    const res = preview.infoUpdateVpSettings(props.sessionId, { teamName: name });
    if (!res.ok) {
      showErrorToast(res, { fallbackKey: "info.vp.renameFailed" });
      return;
    }
    if (res.session) session.set(res.session);
    void recomputeStandings();
  }

  async function finishVp() {
    if (finishing() || !props.sessionId) return;
    finishing.set(true);
    try {
      const res = await preview.infoFinishVpAsync(props.sessionId, elapsed());
      if (!res.ok) {
        showErrorToast(res, { context: t("info.vp.finish") });
        return;
      }
      const summary = res.summary ?? null;
      if (summary) {
        session.set(summary.session);
        standings.set(summary.standings);
        localElapsed.set(summary.session.elapsedSeconds);
        markVpFinished(summary.session);
      } else {
        loadSessionAndRuns();
        void recomputeStandings();
      }
      openProblemIdx.set(null);
      finishConfirmOpen.set(false);
      // Finishing records the VP's AC problems in training.
      refresh();
      bumpInfoRevision();
    } finally {
      finishing.set(false);
    }
  }

  function requestFinish() {
    if (remaining() > 0) finishConfirmOpen.set(true);
    else void finishVp();
  }


  effect(() => {
    const sid = props.sessionId;
    if (!sid) return;
    untracked(() => {
      loadSessionAndRuns(true);
      void recomputeStandings();
    });
  });

  // Refresh standings whenever the background clock persists a periodic tick.
  effect(() => {
    if (finished() || !session()) return;
    const unsub = subscribeVpTick(() => {
      if (untracked(attachedToBg)) void recomputeStandings();
    });
    cleanup(unsub);
  });

  // Time up: the VP ends by itself and opens the review.
  effect(() => {
    if (!session() || !standings() || finished() || finishing()) return;
    if (remaining() <= 0) untracked(() => void finishVp());
  });

  cleanup(() => {
    // Keep the background clock ticking when navigating away; only flush current elapsed.
    if (!finished() && attachedToBg()) {
      persistVpElapsed();
    }
  });

  const canScoreKeys = () => props.active && !finished() && !finishConfirmOpen() && !bindTarget() && !pendingDeleteRun();
  const letterBindings: Record<string, () => void> = {};
  for (let i = 0; i < 26; i++) {
    const letter = String.fromCharCode(97 + i);
    letterBindings[letter] = () => {
      if (!canScoreKeys()) return;
      if (letter === "w" && openProblemIdx() !== null) {
        recordRun(openProblemIdx()!, "WA");
        return;
      }
      const idx = problemLabels().findIndex((l) => l.toLowerCase() === letter);
      if (idx >= 0) openProblemIdx.set(openProblemIdx() === idx ? null : idx);
    };
  }
  keymap.bind(
    {
      ...letterBindings,
      enter: () => {
        if (canScoreKeys() && openProblemIdx() !== null) recordRun(openProblemIdx()!, "AC");
      },
    },
    { when: "notEditing" },
  );

  const moreEntries = computed<MenuEntry[]>(() => {
    const items: MenuEntry[] = [
      ...SPEEDS.map((s): MenuEntry => ({ id: `speed:${s}`, label: t("info.vp.speedOption", { speed: s }), checked: speed() === s })),
      { separator: true, id: "sep" },
      { id: "minus5", label: t("info.vp.minusFiveMin") },
      { id: "plus5", label: t("info.vp.plusFiveMin") },
    ];
    if (canBindContest() && session()?.contestId) {
      items.push(
        { separator: true, id: "sep-bind" },
        { id: "bind-contest", label: t("info.vp.bindContest"), icon: "link" },
      );
    }
    return items;
  });

  const safeStandings = computed(() => {
    const st = standings();
    const s = session();
    if (!st || !s) return null;
    return isVpStandingsSpoilerSafe(s, st, st.frozenSeconds ?? 3600) ? st : null;
  });
  const virtualRow = computed(() => safeStandings()?.virtualRow ?? null);

  const medalGapText = computed(() => {
    const next = safeStandings()?.virtualNextMedal;
    if (next) {
      return next.solvedGap > 0
        ? t("info.vp.nextMedalGap", { medal: medalLabel(next.targetMedal), solved: next.solvedGap })
        : t("info.vp.nextMedalPenalty", { medal: medalLabel(next.targetMedal), penalty: Math.max(0, next.penaltyGapMinutes) });
    }
    return virtualRow()?.medal === "gold" ? t("info.vp.inGold") : "";
  });



  const frozenTint = () => oklchToHex({ l: colorScheme() === "dark" ? 0.74 : 0.5, c: 0.09, h: 235 });

  function ProblemPopover(p: { index: number }) {
    const problemRuns = () => runs().filter((r) => r.problemIndex === p.index);
    return (
      <View style={{ gap: SPACE[8] }} testID={`vp-cell-popover-${p.index}`}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingHorizontal: SPACE[4] }}>
          <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {problemLabels()[p.index] ?? ""}
          </Text>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
            {formatRunTimestamp(elapsed())}
          </Text>
        </View>
        <View style={{ flexDirection: "row", gap: SPACE[6] }}>
          <View style={{ flex: 1 }}>
            <Btn testID="vp-record-ac" variant="primary" label={t("info.vp.recordAc")} tooltip={tip(t("info.vp.recordAc"), "enter")} onPress={() => recordRun(p.index, "AC")} />
          </View>
          <View style={{ flex: 1 }}>
            <Btn testID="vp-record-wa" variant="outline" label={t("info.vp.recordWa")} tooltip={tip(t("info.vp.recordWa"), "w")} onPress={() => recordRun(p.index, "WA")} />
          </View>
        </View>
        {problemRuns().length > 0 ? (
          <View class="border-t border-border" style={{ paddingTop: SPACE[4], gap: SPACE[2] }}>
            {problemRuns().map((r) => (
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], height: CONTROL.md, paddingLeft: SPACE[4] }}>
                <Text
                  style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, width: 32, numberOfLines: 1 }}
                  class={r.status === "AC" ? "text-ring" : "text-destructive"}
                >
                  {r.status}
                </Text>
                <If
                  when={editingRunId() === r.id}
                  else={
                    <Btn
                      size="sm"
                      variant="ghost"
                      label={formatRunTimestamp(r.timestampSeconds)}
                      tooltip={tip(t("info.vp.editRunTime"))}
                      onPress={() => {
                        editMinuteDraft.set(String(Math.floor(r.timestampSeconds / 60)));
                        editingRunId.set(r.id);
                      }}
                    />
                  }
                >
                  <View
                    class={`bg-card border border-primary ${FOCUS_RING}`}
                    style={{ width: 64, height: CONTROL.sm, borderRadius: RADIUS.xs, paddingHorizontal: SPACE[4], justifyContent: "center" }}
                  >
                    <Input
                      autoFocus
                      value={editMinuteDraft()}
                      onChange={(e) => editMinuteDraft.set(e.value)}
                      onSubmit={() => saveRunMinute(r)}
                      onBlur={() => saveRunMinute(r)}
                      class="bg-transparent text-foreground"
                      style={{ height: CONTROL.sm - 4, fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
                    />
                  </View>
                </If>
                <View style={{ flex: 1 }} />
                <IconBtn
                  testID={`vp-run-delete-${r.id}`}
                  size="sm"
                  icon="trash"
                  tone="muted-foreground"
                  tooltip={tip(t("info.vp.deleteRun"))}
                  onPress={() => {
                    editingRunId.set(null);
                    pendingDeleteRun.set(r);
                  }}
                />
              </View>
            ))}
          </View>
        ) : null}
      </View>
    );
  }

  const pinned = computed((): PinnedRowConfig | null => {
    const row = virtualRow();
    if (!row) return null;
    return {
      row,
      subtitle: finished() ? undefined : medalGapText() || undefined,
      onRename: renameTeam,
      openIndex: finished() ? null : openProblemIdx(),
      onOpenIndexChange: (idx) => {
        if ((pendingDeleteRun() || suppressPopoverClose) && idx === null) return;
        openProblemIdx.set(idx);
      },
      renderPopover: finished() ? undefined : (idx) => <ProblemPopover index={idx} />,
    };
  });

  return (
    <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} class="bg-card" testID="vp-view">
      {/* Header (Phase 9D G-6: the shared DetailHeader, never a hand-built 52pt row) */}
      <DetailHeader
        bordered={finished()}
        leading={
          <IconBtn
            testID="vp-back-btn"
            icon="arrowLeft"
            tooltip={tip(t("info.vp.backToBoards"))}
            onPress={() => {
              if (!finished()) persistElapsed(elapsed(), false);
              props.onBack();
            }}
          />
        }
        title={session()?.contestTitle ?? ""}
        actions={
          <>
            <If when={!finished()}>
              <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[4], flexShrink: 0 }}>
                <Text
                  testID="vp-elapsed-clock"
                  style={{
                    fontSize: FONT_SIZE.strong,
                    fontWeight: FONT_WEIGHT.semibold,
                    fontVariant: ["tabular-nums"],
                    numberOfLines: 1,
                    color: !paused() && progress().inFreezeWindow ? frozenTint() : undefined,
                  }}
                  class={paused() ? "text-muted-foreground" : "text-foreground"}
                  tooltip={tip(progress().inFreezeWindow ? t("info.vp.clockFrozen", { remaining: formatClockHms(remaining()) }) : t("info.vp.clockRemaining", { remaining: formatClockHms(remaining()) }))}
                >
                  {formatClockHms(elapsed())}
                </Text>
                <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
                  {`/ ${formatClockHms(durationSeconds())}`}
                </Text>
              </View>
              <IconBtn
                testID="vp-pause-toggle"
                icon={paused() ? "play" : "pause"}
                tooltip={tip(paused() ? t("info.vp.resume") : t("info.vp.pause"))}
                onPress={togglePause}
              />
              <AppMenu
                entries={moreEntries()}
                align="end"
                minWidth={168}
                onSelect={(id) => {
                  if (id.startsWith("speed:")) setVpSpeed(Number.parseInt(id.slice(6), 10) || 1);
                  else if (id === "minus5") persistElapsed(elapsed() - 300, true);
                  else if (id === "plus5") persistElapsed(elapsed() + 300, true);
                  else if (id === "bind-contest") {
                    const cid = session()?.contestId;
                    if (cid) bindTarget.set({ kind: "contest", contestId: cid, current: boundContestUrl() });
                  }
                }}
                trigger={<MoreTrigger testID="vp-more-menu" />}
              />
              <Btn testID="vp-finish-btn" variant="outline" icon="flag" label={t("info.vp.finish")} onPress={requestFinish} />
            </If>

            <If when={finished()}>
              <View testID="vp-review-summary" style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[12], flexShrink: 0 }}>
                <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-foreground">
                  {session()?.finalRank != null ? `#${session()!.finalRank}` : "—"}
                </Text>
                {isPodiumMedal(session()?.finalMedal) ? (
                  <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, color: medalAccentStyle(session()?.finalMedal)?.fg }}>
                    {medalLabel(session()?.finalMedal)}
                  </Text>
                ) : null}
                <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                  {t("info.vp.review.solvedCount", { count: session()?.solvedCount ?? 0 })}
                </Text>
                <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                  {t("info.vp.review.penaltyValue", { penalty: session()?.penaltyMinutes ?? 0 })}
                </Text>
              </View>
              <If when={notesEnabled()}>
                <Btn
                  testID="vp-notes-entry"
                  size="sm"
                  variant="ghost"
                  icon="notebookPen"
                  label={notesCount() > 0 ? t("notes.entry.review", { count: notesCount() }) : t("notes.entry.reviewEmpty")}
                  onPress={() => {
                    const cid = session()?.contestId;
                    if (cid) openNotes({ link: `contest:${cid}` });
                  }}
                />
              </If>
            </If>
          </>
        }
      />

      {/* Progress line on the header's bottom edge: elapsed fill over a neutral-gray freeze window (B40). */}
      <If when={!finished()}>
        <View testID="vp-progress-bar" class="bg-border" style={{ height: PROGRESS_H, flexShrink: 0, flexDirection: "row", position: "relative" }}>
          {progress().freezeWidthRatio > 0 ? (
            <View style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, flexDirection: "row" }}>
              <View style={{ flex: progress().freezeStartRatio }} />
              <View testID="vp-progress-freeze-segment" class="bg-input" style={{ flex: progress().freezeWidthRatio }} />
            </View>
          ) : null}
          <View
            testID="vp-progress-fill"
            class={paused() ? "bg-muted-foreground" : "bg-primary"}
            style={{ height: PROGRESS_H, flex: progress().elapsedRatio }}
          />
          <View style={{ flex: Math.max(0, 1 - progress().elapsedRatio) }} />
        </View>
      </If>

      {/* Body */}
      <View style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
        <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
          <If
            when={Boolean(safeStandings())}
            else={
              <View style={{ flex: 1, alignItems: "center", justifyContent: "center", gap: SPACE[8] }}>
                <If when={Boolean(standingsError())}>
                  <ErrorDisplay
                    error={standingsError() ?? undefined}
                    fallbackKey={contestGone() ? "info.vp.contestGone" : "info.board.standingsError"}
                    align="center"
                  />
                  <If when={!contestGone()}>
                    <Btn size="sm" variant="outline" label={t("info.board.retry")} onPress={() => void recomputeStandings()} />
                  </If>
                </If>
                <If when={!standingsError()}>
                  <DelayedSpinner active={loadingStandings()} size={18} />
                </If>
              </View>
            }
          >
            <StandingsTable
              standings={safeStandings()!}
              officialOnly={officialOnly()}
              onOfficialOnlyChange={(v) => officialOnly.set(v)}
              teamQuery={teamQuery()}
              onTeamQueryChange={(v) => teamQuery.set(v)}
              loading={loadingStandings()}
              pinned={pinned()}
              problemUrls={problemUrls()}
              onOpenProblemUrl={(url) => {
                const res = Preview.openExternalUrl(url);
                if (!res.ok && res.error) showErrorToast(res);
              }}
            />
          </If>
        </View>

      </View>

      <Modal open={finishConfirmOpen()} onClose={() => finishConfirmOpen.set(false)} width={400} testID="vp-finish-confirm-modal">
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader
            icon="flag"
            title={t("info.vp.finishEarlyTitle")}
            description={t("info.vp.finishEarlyDesc", { remaining: formatClockHms(remaining()) })}
          />
          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn variant="outline" label={t("common.cancel")} onPress={() => finishConfirmOpen.set(false)} />
            <Btn testID="vp-finish-confirm-btn" variant="primary" label={t("info.vp.finish")} disabled={finishing()} onPress={() => void finishVp()} />
          </View>
        </View>
      </Modal>
      <BindUrlModal
        target={bindTarget()}
        onClose={() => bindTarget.set(null)}
        onSuccess={({ report }) => {
          loadBoundProblemUrls(session()?.contestId, report);
        }}
      />
      <ConfirmDeleteModal
        open={Boolean(pendingDeleteRun())}
        onClose={dismissDeleteRunModal}
        testID="vp-delete-run-modal"
        confirmTestID="vp-delete-run-confirm"
        cancelTestID="vp-delete-run-cancel"
        title={t("info.vp.deleteRunTitle")}
        description={
          pendingDeleteRun()
            ? t("info.vp.deleteRunDesc", {
                status: pendingDeleteRun()!.status,
                time: formatRunTimestamp(pendingDeleteRun()!.timestampSeconds),
              })
            : undefined
        }
        onConfirm={() => {
          const target = pendingDeleteRun();
          dismissDeleteRunModal();
          if (target) deleteRun(target);
        }}
      />
    </View>
  );
}
