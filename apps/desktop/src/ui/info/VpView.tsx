// A local VP and its review (`docs/specs/info/board-vp.md` §2, §5).
// - Live (`ended_at == null`): one header row (back, title, clock, pause, ⋯, 结束) over a thin
//   progress line with the freeze window tinted; the scoreboard below pins the team's own row,
//   whose cells open a popover to record +AC / +WA and edit or delete earlier runs. Keys: a
//   problem letter opens its popover, Enter records AC, W records WA. Time up ends the VP and
//   opens the review; ending early asks once.
// - Review (`ended_at != null`): the unfrozen standings with one summary line (rank, medal,
//   solved, penalty), upsolve order as numbered badges on the problem headers, notes in a
//   right drawer that save themselves, and an explicit sync to the workspace training log.

import { cleanup, colorScheme, computed, effect, keymap, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Btn, DelayedSpinner, FOCUS_RING, IconBtn, tip } from "../kit";
import { DetailHeader } from "../layout";
import { AppMenu, MoreTrigger, type MenuEntry } from "../Menu";
import { DialogHeader, Modal } from "../Modal";
import { oklchToHex } from "../oklch";
import { bumpInfoRevision, preview, refresh } from "../store";
import { showToast } from "../Toast";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import {
  computeVpProgress,
  formatClockHms,
  formatRunTimestamp,
  isVpFinished,
  isVpStandingsSpoilerSafe,
  parseInfoReport,
  resolveProblemLabels,
  vpRemainingSeconds,
} from "./infoLogic";
import { isPodiumMedal, medalAccentStyle, medalLabel, StandingsTable, type PinnedRowConfig } from "./StandingsTable";
import type { BoardRunStatus, BoardStandings, VpFinishSummary, VpRun, VpSession } from "./types";

const SPEEDS = [1, 2, 5, 10] as const;
const NOTES_DRAWER_W = 320;
const NOTES_SAVE_DELAY_MS = 1000;
const PROGRESS_H = 3;

export function VpView(props: { sessionId: string; active: boolean; onBack: () => void }) {
  const session = signal<VpSession | null>(null);
  const runs = signal<VpRun[]>([]);
  const standings = signal<BoardStandings | null>(null);
  const loadingStandings = signal(false);
  const standingsError = signal<string | null>(null);
  /** The contest left its source (the source was removed): nothing to retry. */
  const contestGone = signal(false);

  const elapsed = signal(0);
  const paused = signal(false);
  const speed = signal<number>(1);

  const openProblemIdx = signal<number | null>(null);
  const editingRunId = signal<string | null>(null);
  const editMinuteDraft = signal("");

  const teamQuery = signal("");
  const officialOnly = signal(true);

  const finishConfirmOpen = signal(false);
  const finishing = signal(false);

  const notesOpen = signal(false);
  const notesDraft = signal("");
  const notesDirty = signal(false);

  const finished = computed(() => isVpFinished(session()));
  const durationSeconds = computed(() => standings()?.duration_seconds ?? 18000);
  const frozenSeconds = computed(() => standings()?.frozen_seconds ?? 3600);
  const remaining = computed(() => vpRemainingSeconds(elapsed(), durationSeconds()));
  const progress = computed(() =>
    computeVpProgress(elapsed(), durationSeconds(), frozenSeconds(), session()?.apply_freeze ?? true),
  );
  const problemLabels = computed(() => {
    const st = standings();
    if (st && st.problem_stats.length > 0) return st.problem_stats.map((p) => p.label);
    return resolveProblemLabels(undefined, 13);
  });

  let standingsRequestSeq = 0;
  let lastPersistedElapsed = 0;

  /** `syncClock` only on first load: later reloads must not pull the running clock back to its last saved value. */
  function loadSessionAndRuns(syncClock = false) {
    if (!props.sessionId) return;
    const loaded = parseInfoReport<VpSession | null>(preview.infoGetVpSession(props.sessionId), null);
    if (loaded) {
      session.set(loaded);
      if (syncClock || isVpFinished(loaded)) {
        elapsed.set(loaded.elapsed_seconds);
        lastPersistedElapsed = loaded.elapsed_seconds;
      }
      if (!notesDirty()) notesDraft.set(loaded.notes_md ?? "");
    }
    runs.set(parseInfoReport<VpRun[]>(preview.infoListVpRuns(props.sessionId), []));
  }

  async function recomputeStandings() {
    if (!props.sessionId) return;
    const seq = ++standingsRequestSeq;
    loadingStandings.set(true);
    standingsError.set(null);
    try {
      const q = teamQuery().trim() || null;
      const res = await preview.infoComputeVpStandingsAsync(props.sessionId, null, q, q);
      if (seq !== standingsRequestSeq) return;
      if (!res.ok) {
        contestGone.set(res.code === "not_found");
        standingsError.set(res.code === "not_found" ? t("info.vp.contestGone") : (res.error ?? t("info.board.standingsError")));
        return;
      }
      const next = parseInfoReport<BoardStandings | null>(res, null);
      if (next) standings.set(next);
    } finally {
      if (seq === standingsRequestSeq) loadingStandings.set(false);
    }
  }

  function persistElapsed(nextSec: number, refreshBoard = false) {
    const clamped = Math.max(0, Math.min(durationSeconds(), Math.floor(nextSec)));
    elapsed.set(clamped);
    if (clamped !== lastPersistedElapsed && props.sessionId) {
      const res = preview.infoUpdateVpElapsed(props.sessionId, clamped);
      if (res.ok) {
        const updated = parseInfoReport<VpSession | null>(res, null);
        if (updated) session.set(updated);
        lastPersistedElapsed = clamped;
      }
    }
    if (refreshBoard) void recomputeStandings();
  }

  function togglePause() {
    if (finished()) return;
    const next = !paused();
    paused.set(next);
    if (next) persistElapsed(elapsed(), true);
  }

  function recordRun(problemIndex: number, status: BoardRunStatus) {
    if (finished() || !props.sessionId) return;
    persistElapsed(elapsed(), false);
    const payload = { problem_index: problemIndex, timestamp_seconds: elapsed(), status, source: "manual" };
    const res = preview.infoAddVpRun(props.sessionId, JSON.stringify(payload));
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("info.vp.recordFailed") });
      return;
    }
    openProblemIdx.set(null);
    loadSessionAndRuns();
    void recomputeStandings();
  }

  function saveRunMinute(run: VpRun) {
    if (editingRunId() !== run.id) return;
    editingRunId.set(null);
    const mins = Number.parseInt(editMinuteDraft().trim(), 10);
    if (!Number.isFinite(mins) || mins < 0 || mins * 60 === run.timestamp_seconds) return;
    const res = preview.infoUpdateVpRun(run.id, JSON.stringify({ timestamp_seconds: mins * 60 }));
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("info.vp.recordFailed") });
      return;
    }
    loadSessionAndRuns();
    void recomputeStandings();
  }

  function deleteRun(run: VpRun) {
    if (!props.sessionId) return;
    const res = preview.infoDeleteVpRun(props.sessionId, run.id);
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("info.vp.deleteRun") });
      return;
    }
    loadSessionAndRuns();
    void recomputeStandings();
  }

  function renameTeam(name: string) {
    if (!props.sessionId) return;
    const res = preview.infoUpdateVpSettings(props.sessionId, JSON.stringify({ team_name: name }));
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("info.vp.renameFailed") });
      return;
    }
    const updated = parseInfoReport<VpSession | null>(res, null);
    if (updated) session.set(updated);
    void recomputeStandings();
  }

  async function finishVp() {
    if (finishing() || !props.sessionId) return;
    finishing.set(true);
    try {
      const res = await preview.infoFinishVpAsync(props.sessionId, elapsed());
      if (!res.ok) {
        showToast({ tone: "issues", text: res.error ?? t("info.vp.finish") });
        return;
      }
      const summary = parseInfoReport<VpFinishSummary | null>(res, null);
      if (summary) {
        session.set(summary.session);
        standings.set(summary.standings);
        elapsed.set(summary.session.elapsed_seconds);
        lastPersistedElapsed = summary.session.elapsed_seconds;
        notesDraft.set(summary.session.notes_md ?? "");
        notesDirty.set(false);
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

  let notesTimer: ReturnType<typeof setTimeout> | undefined;
  function saveNotesNow() {
    if (notesTimer) clearTimeout(notesTimer);
    notesTimer = undefined;
    if (!notesDirty() || !props.sessionId) return;
    const res = preview.infoUpdateVpNotes(props.sessionId, notesDraft());
    if (!res.ok) {
      showToast({ tone: "issues", text: res.error ?? t("info.vp.review.notesSaveFailed") });
      return;
    }
    notesDirty.set(false);
  }
  function scheduleNotesSave() {
    if (notesTimer) clearTimeout(notesTimer);
    notesTimer = setTimeout(saveNotesNow, NOTES_SAVE_DELAY_MS);
  }


  effect(() => {
    if (!props.sessionId) return;
    loadSessionAndRuns(true);
    void recomputeStandings();
  });

  let filterTimer: ReturnType<typeof setTimeout> | undefined;
  effect(() => {
    void teamQuery();
    if (filterTimer) clearTimeout(filterTimer);
    filterTimer = setTimeout(() => void recomputeStandings(), 120);
  });

  // Monotonic clock while running; persisted every 15 ticks and refreshes the board.
  effect(() => {
    if (finished() || paused() || !session()) return;
    let lastTickMs = Date.now();
    let ticksSinceSync = 0;
    const id = setInterval(() => {
      const now = Date.now();
      const deltaRealSec = Math.max(0, (now - lastTickMs) / 1000);
      lastTickMs = now;
      const step = Math.max(1, Math.round(deltaRealSec * speed()));
      const next = Math.min(durationSeconds(), elapsed() + step);
      elapsed.set(next);
      ticksSinceSync += 1;
      if (ticksSinceSync >= 15 || next >= durationSeconds()) {
        ticksSinceSync = 0;
        persistElapsed(next, true);
      }
    }, 1000);
    cleanup(() => clearInterval(id));
  });

  // Time up: the VP ends by itself and opens the review.
  effect(() => {
    if (!session() || !standings() || finished() || finishing()) return;
    if (remaining() <= 0) void finishVp();
  });

  cleanup(() => {
    if (filterTimer) clearTimeout(filterTimer);
    saveNotesNow();
    if (!finished() && props.sessionId && elapsed() !== lastPersistedElapsed) {
      preview.infoUpdateVpElapsed(props.sessionId, elapsed());
    }
  });

  const canScoreKeys = () => props.active && !finished() && !finishConfirmOpen();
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

  const moreEntries = computed<MenuEntry[]>(() => [
    ...SPEEDS.map((s): MenuEntry => ({ id: `speed:${s}`, label: t("info.vp.speedOption", { speed: s }), checked: speed() === s })),
    { separator: true, id: "sep" },
    { id: "minus5", label: t("info.vp.minusFiveMin") },
    { id: "plus5", label: t("info.vp.plusFiveMin") },
  ]);

  const safeStandings = computed(() => {
    const st = standings();
    const s = session();
    if (!st || !s) return null;
    return isVpStandingsSpoilerSafe(s, st, st.frozen_seconds ?? 3600) ? st : null;
  });
  const virtualRow = computed(() => safeStandings()?.virtual_row ?? null);

  const medalGapText = computed(() => {
    const next = safeStandings()?.virtual_next_medal;
    if (next) {
      return next.solved_gap > 0
        ? t("info.vp.nextMedalGap", { medal: medalLabel(next.target_medal), solved: next.solved_gap })
        : t("info.vp.nextMedalPenalty", { medal: medalLabel(next.target_medal), penalty: Math.max(0, next.penalty_gap_minutes) });
    }
    return virtualRow()?.medal === "gold" ? t("info.vp.inGold") : "";
  });

  const upsolveOrder = computed(() => {
    const map = new Map<number, number>();
    if (!finished()) return map;
    (safeStandings()?.upsolve_recommendations ?? []).forEach((r, i) => map.set(r.problem_index, i + 1));
    return map;
  });


  const frozenTint = () => oklchToHex({ l: colorScheme() === "dark" ? 0.74 : 0.5, c: 0.09, h: 235 });
  const freezeSegmentBg = () => oklchToHex({ l: colorScheme() === "dark" ? 0.42 : 0.86, c: 0.05, h: 235 });

  function ProblemPopover(p: { index: number }) {
    const problemRuns = () => runs().filter((r) => r.problem_index === p.index);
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
                  class={r.status === "AC" ? "text-primary" : "text-destructive"}
                >
                  {r.status}
                </Text>
                <If
                  when={editingRunId() === r.id}
                  else={
                    <Btn
                      size="sm"
                      variant="ghost"
                      label={formatRunTimestamp(r.timestamp_seconds)}
                      tooltip={tip(t("info.vp.editRunTime"))}
                      onPress={() => {
                        editMinuteDraft.set(String(Math.floor(r.timestamp_seconds / 60)));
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
                <IconBtn size="sm" icon="trash" tone="muted-foreground" tooltip={tip(t("info.vp.deleteRun"))} onPress={() => deleteRun(r)} />
              </View>
            ))}
          </View>
        ) : null}
      </View>
    );
  }

  const pinned = computed<PinnedRowConfig | null>(() => {
    const row = virtualRow();
    if (!row) return null;
    return {
      row,
      subtitle: finished() ? undefined : medalGapText() || undefined,
      onRename: renameTeam,
      openIndex: finished() ? null : openProblemIdx(),
      onOpenIndexChange: (idx) => openProblemIdx.set(idx),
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
              saveNotesNow();
              props.onBack();
            }}
          />
        }
        title={session()?.contest_title ?? ""}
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
                  if (id.startsWith("speed:")) speed.set(Number.parseInt(id.slice(6), 10) || 1);
                  else if (id === "minus5") persistElapsed(elapsed() - 300, true);
                  else if (id === "plus5") persistElapsed(elapsed() + 300, true);
                }}
                trigger={<MoreTrigger testID="vp-more-menu" />}
              />
              <Btn testID="vp-finish-btn" variant="outline" icon="flag" label={t("info.vp.finish")} onPress={requestFinish} />
            </If>

            <If when={finished()}>
              <View testID="vp-review-summary" style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[12], flexShrink: 0 }}>
                <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-foreground">
                  {session()?.final_rank != null ? `#${session()!.final_rank}` : "—"}
                </Text>
                {isPodiumMedal(session()?.final_medal) ? (
                  <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, color: medalAccentStyle(session()?.final_medal)?.fg }}>
                    {medalLabel(session()?.final_medal)}
                  </Text>
                ) : null}
                <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                  {t("info.vp.review.solvedCount", { count: session()?.solved_count ?? 0 })}
                </Text>
                <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                  {t("info.vp.review.penaltyValue", { penalty: session()?.penalty_minutes ?? 0 })}
                </Text>
              </View>
              <IconBtn
                testID="vp-notes-toggle"
                icon="panelRight"
                tone={notesOpen() ? "foreground" : "muted-foreground"}
                tooltip={tip(notesOpen() ? t("info.vp.review.hideNotes") : t("info.vp.review.showNotes"))}
                onPress={() => {
                  if (notesOpen()) saveNotesNow();
                  notesOpen.set(!notesOpen());
                }}
              />
            </If>
          </>
        }
      />

      {/* Progress line on the header's bottom edge: elapsed fill over the tinted freeze window. */}
      <If when={!finished()}>
        <View testID="vp-progress-bar" class="bg-border" style={{ height: PROGRESS_H, flexShrink: 0, flexDirection: "row", position: "relative" }}>
          {progress().freezeWidthRatio > 0 ? (
            <View style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, flexDirection: "row" }}>
              <View style={{ flex: progress().freezeStartRatio }} />
              <View testID="vp-progress-freeze-segment" style={{ flex: progress().freezeWidthRatio, backgroundColor: freezeSegmentBg() }} />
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
                  <Text style={TYPE.body} class="text-destructive">
                    {standingsError()}
                  </Text>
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
              upsolveOrder={upsolveOrder()}
            />
          </If>
        </View>

        <If when={finished() && notesOpen()}>
          <View testID="vp-notes-drawer" class="border-l border-border bg-card" style={{ width: NOTES_DRAWER_W, flexShrink: 0, padding: SPACE[12], gap: SPACE[8] }}>
            <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
              {t("info.vp.review.notesTitle")}
            </Text>
            <Scroll style={{ flex: 1 }}>
              <Input
                testID="vp-notes-input"
                multiline
                autoFocus
                value={notesDraft()}
                placeholder={t("info.vp.review.notesPlaceholder")}
                onChange={(e) => {
                  notesDraft.set(e.value);
                  notesDirty.set(true);
                  scheduleNotesSave();
                }}
                onBlur={saveNotesNow}
                class="bg-transparent text-foreground placeholder:text-muted-foreground"
                style={{ minHeight: 240, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }}
              />
            </Scroll>
          </View>
        </If>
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
    </View>
  );
}
