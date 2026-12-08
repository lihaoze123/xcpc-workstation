// 做题小窗 (Phase 11C §4.4, 2026-12-07 第三轮对齐)：唯一的做题界面，约 360pt 宽，
// 贴在外部编辑器旁。自上而下：
// - 标题栏一行：来源 + 题号 + 题名，时空限制弱色，右侧图钉（置顶，默认不置顶，记住）；
// - 同场有多题时，标题栏下一行题号（A B C …，带 ✓ / ✗），点击切题，Ctrl+Tab 切下一题；
// - 大圆形结果标志 + 一行结果文字 + 唯一的「评测」按钮；
// - 样例列表；
// - 底栏：状态下拉、停表；右侧纯图标：复制代码、笔记、在编辑器里打开、更多（越界检查评测、
//   比较方式、保存后自动评测、打开题目网页）。
// 同一时间只有一个小窗；从列表点另一题时内容切换。快捷键 Ctrl+Enter 评测、Ctrl+Shift+C 复制。
// 第五轮批 2：整场接收后直接打开第一题，题号行切题。

import { computed, keymap, openUrl, Scroll, signal, Storage, Text, untracked, View } from "nsh";
import { Input, Popover } from "nsh/base";
import { displays, isAvailable as desktopAvailable, Window, type WindowRef } from "nsh/desktop";
import { t } from "../i18n";
import { DIFFICULTY_LEVELS, difficultyLabel } from "../logic";
import { Icon } from "../Icon";
import { Btn, Chevron, createTransientFlag, DelayedSpinner, FOCUS_RING, IconBtn, tip, TruncText } from "../kit";
import { isSafeExternalUrl } from "../info/infoLogic";
import { AppMenu, type MenuEntry } from "../Menu";
import { Modal } from "../Modal";
import { noteCount } from "../notes/notesBridge";
import { goSettings, notesEnabled, preview } from "../store";
import { popoverShadow } from "../theme";
import { MONO } from "../theme";
import { TitleBar, useWindowTitle } from "../TitleBar";
import { colorTransition, CONTROL, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { isEn } from "../training/locale";
import { formatPlatformProblemKey, stripProblemIdPrefix, type PracticeStatus } from "../training/types";
import {
  activateBench,
  benchAutoRun,
  benchBundlePreview,
  benchBundlePreviewError,
  benchBundlePreviewLoading,
  benchBundlePreviewOpen,
  benchBusy,
  benchError,
  benchContext,
  benchCopying,
  benchDetail,
  benchKey,
  benchNote,
  benchReport,
  benchDifficulty,
  benchStatus,
  benchStatuses,
  closeBundledPreview,
  copyBundled,
  copyBundledPreview,
  formatStopwatch,
  openBenchNotes,
  openBundledPreview,
  openInEditor,
  pauseStopwatch,
  resetStopwatch,
  runBench,
  setBenchDifficulty,
  setBenchStatus,
  setChecker,
  setLimits,
  startStopwatch,
  stopwatchRunning,
  stopwatchSeconds,
  suspendBench,
  type BenchSibling,
} from "./benchStore";
import { SampleList } from "./SampleList";
import { type VerdictState } from "./VerdictBadge";

export const BENCH_MINI_WINDOW_ID = "practice-mini";
const WIDTH = 360;
const PIN_KEY = "practice.mini.pinned";
const CHECKERS = ["wcmp", "rcmp6", "ncmp", "lcmp", "yesno"] as const;

/** Whether the window floats above other windows (remembered). */
export const benchMiniPinned = signal(false);
try {
  void Storage.getItem(PIN_KEY)
    .then((v) => benchMiniPinned.set(v === "1"))
    .catch(() => {});
} catch {
  // Storage unavailable.
}
let miniRef: WindowRef | null = null;

function setPinned(next: boolean) {
  benchMiniPinned.set(next);
  try {
    void Storage.setItem(PIN_KEY, next ? "1" : "0").catch(() => {});
  } catch {
    // Storage unavailable.
  }
  try {
    (Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef)?.set({ level: next ? "floating" : "normal" });
  } catch {
    // Headless.
  }
}

/** The badge's state from the latest run. */
export const benchVerdict = computed<VerdictState>(() => {
  if (benchBusy()) return "running";
  if (benchError()) return "idle";
  const r = benchReport();
  if (!r) return "idle";
  if (r.compile_error) return "ce";
  return r.ok ? "ok" : "bad";
});

/** The status summary in the permanent status row (§5). */
function verdictLine(): string {
  const r = benchReport();
  if (benchBusy() && !r) return t("bench.running");
  if (!r) return t("bench.notRun");
  if (r.compile_error) return t("bench.compileError");
  if (r.ok) return t("bench.allPassed");
  return t("bench.passed", { passed: r.passed_cases, total: r.total_cases });
}

function StopwatchPill() {
  const canReset = () => !stopwatchRunning() && stopwatchSeconds() > 0;
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2] }}>
    <View
      testID="bench-stopwatch"
      onPress={() => (stopwatchRunning() ? pauseStopwatch() : startStopwatch())}
      tooltip={tip(stopwatchRunning() ? t("bench.stopwatchPause") : t("bench.stopwatchStart"))}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ height: CONTROL.sm, paddingHorizontal: SPACE[6], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0, ...colorTransition() }}
    >
      <Icon name={stopwatchRunning() ? "pause" : "play"} size="sm" tone={stopwatchRunning() ? "primary" : "muted-foreground"} />
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], minWidth: 36, numberOfLines: 1 }} class={stopwatchRunning() ? "text-foreground" : "text-muted-foreground"}>
        {formatStopwatch(stopwatchSeconds())}
      </Text>
    </View>
      <If when={canReset()}>
        <IconBtn testID="bench-stopwatch-reset" icon="rotateCcw" size="sm" tone="muted-foreground" tooltip={tip(t("bench.stopwatchReset"))} onPress={resetStopwatch} />
      </If>
    </View>
  );
}

/** `洛谷 P1000`, `CF 1900A`, etc. from the problem key (§2.5). */
function sourceLabel(): string {
  const m = benchDetail()?.meta;
  if (!m) return "";
  const id = m.problem_key.includes(":") ? m.problem_key.slice(m.problem_key.indexOf(":") + 1) : m.problem_key;
  return m.platform === "vp" ? t("bench.sourceVp", { id }) : formatPlatformProblemKey(m.platform, id, isEn());
}

function limitsLabel(): string {
  const m = benchDetail()?.meta;
  if (!m) return "";
  const ms = m.time_limit_ms ?? 0;
  return `${ms % 1000 === 0 ? `${ms / 1000}s` : `${ms}ms`} ${m.memory_limit_mb ?? 0}MB`;
}

/** The title bar's one line (§5): problem-ID muted, title primary, limits muted. */
function TitleLine() {
  const src = () => sourceLabel();
  const titleText = () => {
    const m = benchDetail()?.meta;
    if (!m) return t("bench.miniTitle");
    const id = m.problem_key.includes(":") ? m.problem_key.slice(m.problem_key.indexOf(":") + 1) : m.problem_key;
    const cleaned = stripProblemIdPrefix(m.title ?? "", id, m.platform);
    return cleaned || (!src() ? t("bench.miniTitle") : "");
  };
  return (
    <View testID="bench-meta" style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 1, minWidth: 0 }}>
      <If when={src()}>
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
          {src()}
        </Text>
      </If>
      <If when={titleText()}>
        <TruncText testID="bench-title" style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {titleText()}
        </TruncText>
      </If>
      <If when={benchDetail()}>
        <LimitsEditor />
      </If>
    </View>
  );
}

/** 「2s 256MB」: pressing it edits the limits in a small popover (Enter saves). */
function LimitsEditor() {
  const open = signal(false);
  const tl = signal("");
  const ml = signal("");
  const invalid = signal(false);
  const reset = () => {
    const m = benchDetail()?.meta;
    tl.set(String((m?.time_limit_ms ?? 2000) / 1000));
    ml.set(String(m?.memory_limit_mb ?? 256));
    invalid.set(false);
  };
  const save = () => {
    const secs = Number(tl());
    const mb = Number(ml());
    if (!(secs > 0 && secs <= 60) || !Number.isInteger(mb) || mb < 1 || mb > 8192) {
      invalid.set(true);
      return;
    }
    if (setLimits(Math.round(secs * 1000), mb)) open.set(false);
  };
  const field = (id: string, value: () => string, set: (v: string) => void, unit: string) => (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
      <Input
        testID={id}
        value={value()}
        onChange={(e) => {
          set(e.value);
          invalid.set(false);
        }}
        onSubmit={save}
        class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
        style={{ height: CONTROL.md, width: 72, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontVariant: ["tabular-nums"] }}
      />
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
        {unit}
      </Text>
    </View>
  );
  return (
    <Popover
      open={open()}
      onOpenChange={(e) => {
        if (e.open) reset();
        open.set(e.open);
      }}
      placement="bottom"
      align="start"
      offset={6}
      popupClass="bg-popover border border-border"
      popupStyle={{ padding: SPACE[12], gap: SPACE[8], borderRadius: RADIUS.md, boxShadow: popoverShadow() }}
      trigger={
        <View testID="bench-limits-trigger" tooltip={tip(t("bench.editLimits"))} class={`hover:bg-muted ${FOCUS_RING}`} style={{ height: CONTROL.sm, paddingHorizontal: SPACE[4], borderRadius: RADIUS.xs, justifyContent: "center", flexShrink: 0, ...colorTransition() }}>
          <Text testID="bench-limits" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
            {limitsLabel()}
          </Text>
        </View>
      }
    >
      <View style={{ gap: SPACE[8] }}>
        {field("bench-limit-time", tl, (v) => tl.set(v), "s")}
        {field("bench-limit-memory", ml, (v) => ml.set(v), "MB")}
        <If when={invalid()}>
          <Text testID="bench-limits-invalid" style={{ ...TYPE.caption }} class="text-destructive">
            {t("bench.limitsInvalid")}
          </Text>
        </If>
      </View>
    </Popover>
  );
}

/** In place of the verdict line when something could not be done; compiler trouble links to settings. */
function ErrorLine() {
  const e = () => benchError();
  const short = () => {
    const text = e()?.text ?? "";
    const cut = text.indexOf("。");
    return cut > 0 ? text.slice(0, cut) : text;
  };
  const compiler = () => e()?.code === "no_compiler" || e()?.code === "compiler_not_found";
  const toSettings = () => {
    goSettings("toolchain");
    try {
      Window.get("main")?.focus();
    } catch {
      // Headless.
    }
  };
  return (
    <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}>
      <Text testID="bench-error" style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-destructive">
        {short()}
      </Text>
      <If when={compiler()}>
        <View testID="bench-error-settings" onPress={toSettings} class={`group ${FOCUS_RING}`} style={{ borderRadius: RADIUS.xs }}>
          <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground group-hover:text-foreground transition-colors">
            {t("bench.openToolchain")}
          </Text>
        </View>
      </If>
    </View>
  );
}

/** Opens a sibling problem in place, keeping whether the contest is being upsolved. */
function switchTo(sib: BenchSibling) {
  if (sib.dir === benchDetail()?.dir) return;
  activateBench(sib.dir, { upsolve: benchContext().upsolve });
}

/** `Ctrl+Tab` / `Ctrl+Shift+Tab`: the next or previous problem of the contest, wrapping. */
function stepProblem(delta: number) {
  const d = benchDetail();
  const list = d?.siblings ?? [];
  if (list.length < 2) return;
  const at = list.findIndex((s) => s.dir === d?.dir);
  switchTo(list[(at + delta + list.length) % list.length]);
}

/** The contest's problems under the title bar (A B C …), each with its 做题 mark; only for contests. */
function ProblemStrip() {
  const mark = (sib: BenchSibling): "ok" | "bad" | undefined => {
    const s = benchStatuses().get(sib.log_key.toLowerCase());
    return s === "ac" ? "ok" : s === "attempted" ? "bad" : undefined;
  };
  keymap.bind({ "ctrl+tab": () => stepProblem(1), "ctrl+shift+tab": () => stepProblem(-1) });
  return (
    <View testID="bench-problems" style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[2], paddingHorizontal: SPACE[8], paddingBottom: SPACE[6], flexShrink: 0 }}>
      <Each of={benchDetail()?.siblings ?? []} key={(s) => s.dir}>
        {(sib) => {
          const current = () => sib().dir === benchDetail()?.dir;
          return (
            <View
              testID={`bench-problem-${sib().index}`}
              onPress={() => switchTo(sib())}
              tooltip={tip(sib().title)}
              class={`${current() ? "bg-muted" : "hover:bg-muted"} ${FOCUS_RING}`}
              style={{ height: CONTROL.sm, minWidth: CONTROL.sm, maxWidth: 96, paddingHorizontal: SPACE[6], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: SPACE[2], ...colorTransition() }}
            >
              <Text
                style={{ ...TYPE.caption, fontWeight: current() ? FONT_WEIGHT.semibold : undefined, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                class={current() ? "text-foreground" : "text-muted-foreground"}
              >
                {sib().index}
              </Text>
              <If when={mark(sib())}>
                <View testID={`bench-problem-${sib().index}-${mark(sib())}`}>
                  <Icon name={mark(sib()) === "ok" ? "check" : "x"} size="sm" tone={mark(sib()) === "ok" ? "chart-2" : "destructive"} />
                </View>
              </If>
            </View>
          );
        }}
      </Each>
    </View>
  );
}

function RunButton() {
  const running = () => benchBusy() !== undefined;
  return (
    <Btn testID="bench-run" variant="primary" icon={running() ? undefined : "play"} label={t("bench.run")} disabled={running()} onPress={() => void runBench(false)} tooltip={tip(t("bench.run"), "mod+enter")}>
      <If when={running()}>
        <DelayedSpinner active={running()} size={12} class="text-primary-foreground" />
      </If>
    </Btn>
  );
}

function openProblemPage() {
  const url = benchDetail()?.meta.url;
  if (url && isSafeExternalUrl(url)) void openUrl(url).catch(() => {});
}

const STATUSES: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac"];

function BottomBar() {
  const copied = createTransientFlag(1400);
  const running = () => benchBusy() !== undefined;
  const order = () => STATUSES;
  // Phase 11E: rate the difficulty from the same menu; picking the checked level clears it.
  const statusEntries = computed<MenuEntry[]>(() => [
    ...order().map((s) => ({ id: s, label: t(`training.practice.status.${s}`), checked: benchStatus() === s })),
    { separator: true, id: "sep-difficulty" },
    { header: true, id: "difficulty-header", label: t("difficulty.title") },
    ...DIFFICULTY_LEVELS.map((d) => ({ id: `difficulty:${d}`, label: difficultyLabel(d), level: d, checked: benchDifficulty() === d })),
  ]);
  const moreEntries = computed<MenuEntry[]>(() => [
    { id: "page", label: t("bench.openPage"), icon: "externalLink", disabled: !benchDetail()?.meta.url },
    { id: "reveal", label: t("bench.revealDir"), icon: "folderOpen", disabled: !benchDetail()?.dir },
    { separator: true, id: "s1" },
    { id: "preview-bundled", label: t("bench.previewBundled"), icon: "fileCode" },
    { id: "asan", label: t("bench.runSanitized"), icon: "shieldCheck", disabled: running() },
    { separator: true, id: "s2" },
    ...CHECKERS.map((c) => ({ id: `checker:${c}`, label: t(`bench.checker.${c}`), checked: benchDetail()?.meta.checker === c })),
    { separator: true, id: "s3" },
    { id: "auto", label: t("bench.autoRun"), checked: benchAutoRun() },
    { separator: true, id: "s4" },
    { id: "remove", label: t("bench.removeFromPractice"), icon: "trash", destructive: true, disabled: benchStatus() === "none" },
  ]);
  const notes = () => {
    const key = benchKey();
    return key ? noteCount(`problems:${key}`) : 0;
  };
  const copy = () =>
    void copyBundled().then((ok) => {
      if (ok) copied.trigger();
    });
  keymap.bind({
    "mod+enter": () => void runBench(false),
    "mod+shift+c": copy,
  });
  const statusIconName = () => {
    const s = benchStatus();
    if (s === "ac") return "check" as const;
    if (s === "attempted") return "x" as const;
    return "circle" as const;
  };
  const statusIconTone = () => {
    const s = benchStatus();
    if (s === "ac") return "chart-2" as const;
    if (s === "attempted") return "destructive" as const;
    return "muted-foreground" as const;
  };
  return (
    <View class="border-t border-border" style={{ height: CONTROL.lg + SPACE[12], flexShrink: 0, paddingHorizontal: SPACE[12], flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
      <AppMenu
        entries={statusEntries()}
        align="start"
        minWidth={160}
        onSelect={(id) => {
          if (id.startsWith("difficulty:")) {
            const d = Number(id.slice("difficulty:".length));
            setBenchDifficulty(benchDifficulty() === d ? null : d);
            return;
          }
          setBenchStatus(id as PracticeStatus | "clear");
        }}
        trigger={
          <View testID="bench-status" class={`hover:bg-muted ${FOCUS_RING}`} style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[6], ...colorTransition() }}>
            <View testID={`bench-status-icon-${statusIconName()}`}>
              <Icon name={statusIconName()} size="sm" tone={statusIconTone()} />
            </View>
            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
              {benchStatus() === "none" ? t("bench.notInPractice") : t(`training.practice.status.${benchStatus() as Exclude<PracticeStatus, "none">}`)}
            </Text>
            <Chevron />
          </View>
        }
      />
      <StopwatchPill />
      <View style={{ flex: 1 }} />
      <If
        when={benchCopying()}
        else={<IconBtn testID="bench-copy" icon={copied.active() ? "check" : "copy"} tone={copied.active() ? "chart-2" : undefined} tooltip={tip(t("bench.copyBundled"), "mod+shift+c")} onPress={copy} />}
      >
        {/* Copying compiles the trimmed file once: a spinner in the button's place after 150ms. */}
        <View testID="bench-copying" style={{ width: CONTROL.md, height: CONTROL.md, alignItems: "center", justifyContent: "center" }}>
          <DelayedSpinner active={benchCopying()} size={12} class="text-muted-foreground" />
        </View>
      </If>
      <If when={notesEnabled()}>
        <IconBtn testID="bench-notes" icon="notebookPen" tooltip={tip(notes() > 0 ? t("bench.notesCount", { count: notes() }) : t("bench.notes"))} onPress={openBenchNotes} />
      </If>
      <IconBtn testID="bench-editor" icon="squareCode" tooltip={tip(t("bench.openEditor"))} onPress={() => openInEditor()} />
      <AppMenu
        entries={moreEntries()}
        align="end"
        minWidth={220}
        onSelect={(id) => {
          if (id === "preview-bundled") void openBundledPreview();
          else if (id === "asan") void runBench(true);
          else if (id === "auto") benchAutoRun.set(!benchAutoRun());
          else if (id === "page") openProblemPage();
          else if (id === "reveal") {
            const dir = benchDetail()?.dir;
            if (dir) void preview.revealInFolder?.(dir);
          } else if (id === "remove") {
            setBenchStatus("clear");
          } else if (id.startsWith("checker:")) setChecker(id.slice("checker:".length));
        }}
        trigger={<IconBtn testID="bench-more" icon="ellipsis" tooltip={tip(t("bench.more"))} />}
      />
    </View>
  );
}

function BundledCodeModal() {
  const copied = createTransientFlag(1400);
  const lineCount = computed(() => {
    const code = benchBundlePreview()?.code;
    if (!code) return 0;
    const trimmed = code.endsWith("\n") ? code.slice(0, -1) : code;
    return trimmed.length === 0 ? 0 : trimmed.split("\n").length;
  });
  const copy = () =>
    void copyBundledPreview().then((ok) => {
      if (ok) copied.trigger();
    });
  return (
    <Modal open={benchBundlePreviewOpen()} onClose={closeBundledPreview} width={560} testID="bench-bundled-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {t("bench.bundledModalTitle")}
          </Text>
          <IconBtn testID="bench-bundled-close" icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("common.close"), "escape")} onPress={closeBundledPreview} />
        </View>
        <If when={benchBundlePreview()}>
          <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[12] }}>
            <Text testID="bench-bundled-lines" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
              {t("bench.bundledLines", { count: lineCount() })}
            </Text>
            <If when={(benchBundlePreview()?.snippets.length ?? 0) > 0}>
              <Text testID="bench-bundled-snippets" style={{ ...TYPE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
                {t("bench.bundledSnippets", { names: (benchBundlePreview()?.snippets ?? []).join(", ") })}
              </Text>
            </If>
          </View>
        </If>
        <If when={benchBundlePreview()?.all_snippets}>
          <Text testID="bench-bundled-all-note" style={{ ...TYPE.caption }} class="text-muted-foreground">
            {t("bench.bundledAllNote")}
          </Text>
        </If>
        <If
          when={benchBundlePreviewLoading()}
          else={
            <If
              when={benchBundlePreviewError()}
              else={
                <View selectable testID="bench-bundled-code" class="bg-muted border border-border" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], minHeight: 160, maxHeight: 420 }}>
                  <Scroll horizontal style={{ maxHeight: 400 }}>
                    <Scroll style={{ maxHeight: 400 }}>
                      <Text style={{ ...TYPE.caption, fontFamily: MONO }} class="text-foreground">
                        {benchBundlePreview()?.code ?? ""}
                      </Text>
                    </Scroll>
                  </Scroll>
                </View>
              }
            >
              <Text testID="bench-bundled-error" style={{ ...TYPE.caption }} class="text-destructive">
                {benchBundlePreviewError() ?? ""}
              </Text>
            </If>
          }
        >
          <View style={{ height: 160, alignItems: "center", justifyContent: "center" }}>
            <DelayedSpinner active={benchBundlePreviewLoading()} size={16} class="text-muted-foreground" />
          </View>
        </If>
        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
          <Btn
            testID="bench-bundled-copy"
            variant="primary"
            icon={copied.active() ? "check" : "copy"}
            label={copied.active() ? t("bench.bundledCopied") : t("bench.bundledCopy")}
            disabled={!benchBundlePreview()}
            onPress={copy}
          />
        </View>
      </View>
    </Modal>
  );
}

function StatusDot(props: { state: VerdictState }) {
  const cls = () => {
    switch (props.state) {
      case "ok":
        return "bg-chart-2";
      case "bad":
      case "ce":
        return "bg-destructive";
      case "running":
        return "bg-primary";
      default:
        return "bg-muted-foreground";
    }
  };
  return <View testID="bench-verdict" class={cls()} style={{ width: 6, height: 6, borderRadius: RADIUS.full, flexShrink: 0 }} />;
}

export function BenchMiniContent() {
  useWindowTitle(() => benchDetail()?.meta.title ?? t("bench.miniTitle"));
  return (
    <View testID="bench-mini" class="bg-background" style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
      <TitleBar
        leading={<TitleLine />}
        trailing={
          <View class={benchMiniPinned() ? "bg-accent" : undefined} style={{ borderRadius: RADIUS.sm }}>
            <IconBtn
              testID="bench-pin"
              icon="pin"
              size="sm"
              tone={benchMiniPinned() ? "foreground" : "muted-foreground"}
              tooltip={tip(benchMiniPinned() ? t("bench.unpin") : t("bench.pin"))}
              onPress={() => setPinned(!benchMiniPinned())}
            />
          </View>
        }
      />
      <If when={(benchDetail()?.siblings.length ?? 0) > 1}>
        <ProblemStrip />
      </If>
      <If
        when={benchDetail()}
        else={
          <View style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[20] }}>
            <Text style={{ ...TYPE.caption, textAlign: "center" }} class="text-muted-foreground">
              {t("bench.miniEmptyHint")}
            </Text>
          </View>
        }
      >
        {/* Permanent fixed-height status row (§5): zero layout shift. */}
        <View
          class="border-b border-border"
          style={{
            minHeight: CONTROL.lg + SPACE[12],
            paddingHorizontal: SPACE[12],
            paddingVertical: SPACE[6],
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[8],
            flexShrink: 0,
          }}
        >
          <StatusDot state={benchError() && !benchBusy() ? "bad" : benchVerdict()} />
          <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
            <If
              when={benchError() && !benchBusy()}
              else={
                <Text testID="bench-verdict-line" style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                  {verdictLine()}
                </Text>
              }
            >
              <ErrorLine />
            </If>
            <If when={benchNote()}>
              <Text testID="bench-note" style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
                {benchNote() ?? ""}
              </Text>
            </If>
          </View>
          <RunButton />
        </View>
        <Scroll smoothWheel style={{ flex: 1, minHeight: 0 }} contentStyle={{ paddingBottom: SPACE[16] }}>
          <If when={benchReport()?.compile_error}>
            <View
              selectable
              testID="bench-compile-error"
              class="bg-muted border-l-2 border-destructive"
              style={{ marginHorizontal: SPACE[12], marginTop: SPACE[8], marginBottom: SPACE[8], paddingHorizontal: SPACE[8], paddingVertical: SPACE[6], maxHeight: 240 }}
            >
              <Scroll style={{ maxHeight: 224 }}>
                <Text style={{ ...TYPE.caption, fontFamily: MONO }} class="text-foreground">
                  {benchReport()?.compile_error?.stderr || benchReport()?.compile_stderr || ""}
                </Text>
              </Scroll>
            </View>
          </If>
          <SampleList />
        </Scroll>
        <BottomBar />
        <BundledCodeModal />
      </If>
    </View>
  );
}

/** Where the window first opens: the right edge of the primary display, full height. */
function firstPlacement(): { position?: { x: number; y: number }; height: number } {
  try {
    const d = displays().find((x) => x.primary) ?? displays()[0];
    if (d) {
      const v = d.visibleBounds;
      return { position: { x: v.origin.x + v.size.width - WIDTH - 12, y: v.origin.y + 12 }, height: Math.max(480, v.size.height - 24 - 44) };
    }
  } catch {
    // Headless.
  }
  return { height: 720 };
}

/**
 * Opens (or switches) the practice window to `dir`. `context` carries the 做题 row's key and
 * whether it is being upsolved.
 */
export function openProblem(dir: string, context?: { key?: string; upsolve: boolean }): void {
  if (!activateBench(dir, context ?? { upsolve: false })) return;
  if (!desktopAvailable) return;
  const existing = Window.get(BENCH_MINI_WINDOW_ID);
  if (existing) {
    existing.focus();
    return;
  }
  try {
    const place = firstPlacement();
    miniRef = Window.open(BenchMiniContent, {
      id: BENCH_MINI_WINDOW_ID,
      title: untracked(benchDetail)?.meta.title ?? t("bench.miniTitle"),
      titleBar: { style: "hidden", height: 44 },
      defaultSize: { width: WIDTH, height: place.height },
      defaultPosition: place.position,
      minSize: { width: 320, height: 420 },
      level: untracked(benchMiniPinned) ? "floating" : "normal",
      restoreBounds: true,
    });
    const ref = miniRef;
    ref.on("close", () => {
      if (miniRef === ref) miniRef = null;
      suspendBench();
    });
  } catch {
    miniRef = null;
  }
}

/** Closes the window (when the main window quits). */
export function closeBenchMini(): void {
  suspendBench();
  if (!desktopAvailable) return;
  try {
    (Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef)?.close();
  } catch {
    // Already closed.
  }
  miniRef = null;
}
