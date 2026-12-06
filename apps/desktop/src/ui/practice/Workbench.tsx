// 训练 → 做题 → 工作台 (Phase 11C, 2026-12-06 对齐)：单列。
// - 头部：← 返回、题名、来源键、停表、「运行」主按钮、复制展开版、外部打开、⋯（ASan、打开网页、
//   弹出小窗、保存后自动运行、停表归零），最右「标为已过」，标过后原位换成「记一笔复盘」。
// - 摘要条：通过数、最长耗时、峰值内存；右侧 checker 与时限 / 内存。
// - 样例逐行展开；底部折叠「对拍」与「代码」。

import { computed, Scroll, signal, Text, View, type JSX } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, Chevron, createTransientFlag, DelayedSpinner, FOCUS_RING, IconBtn, tip, TruncText } from "../kit";
import { Collapsible, Toolbar } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { notesEnabled, openNotes } from "../store";
import { MONO } from "../theme";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import {
  addCounterexample,
  benchAutoRun,
  benchBusy,
  benchDetail,
  benchMarked,
  benchMarkTarget,
  benchNoteKey,
  benchReport,
  benchStress,
  copyBundled,
  formatMemory,
  formatStopwatch,
  markDone,
  openInEditor,
  openProblemPage,
  pauseStopwatch,
  prepareStress,
  reloadBench,
  resetStopwatch,
  runBench,
  runStress,
  saveSource,
  startStopwatch,
  stopwatchRunning,
  stopwatchSeconds,
  updateMeta,
} from "./benchStore";
import { openBenchMini } from "./miniWindow";
import { SampleList, verdictClass, verdictLabel } from "./SampleList";

const GUTTER_X = SPACE[20];
const CHECKERS = ["wcmp", "rcmp6", "ncmp", "lcmp", "yesno"] as const;
const TIME_LIMITS = [1000, 2000, 3000, 4000, 5000];
const MEMORY_LIMITS = [128, 256, 512, 1024];

/** The stopwatch: press to start / pause; the time is always tabular. */
export function StopwatchPill(props: { testID: string }) {
  return (
    <View
      testID={props.testID}
      onPress={() => (stopwatchRunning() ? pauseStopwatch() : startStopwatch())}
      tooltip={tip(stopwatchRunning() ? t("bench.stopwatchPause") : t("bench.stopwatchStart"))}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ height: CONTROL.md, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0, ...colorTransition() }}
    >
      <Icon name={stopwatchRunning() ? "pause" : "play"} size="sm" tone={stopwatchRunning() ? "primary" : "muted-foreground"} />
      <Text
        testID={`${props.testID}-time`}
        style={{ ...TYPE.body, fontVariant: ["tabular-nums"], minWidth: 44, numberOfLines: 1 }}
        class={stopwatchRunning() ? "text-foreground" : "text-muted-foreground"}
      >
        {formatStopwatch(stopwatchSeconds())}
      </Text>
    </View>
  );
}

/** 「运行」: the primary button; shows a delayed spinner while a run is in flight. */
export function RunButton(props: { testID: string; size?: "sm" | "md" }) {
  const running = () => benchBusy() === "run" || benchBusy() === "asan";
  return (
    <Btn
      testID={props.testID}
      variant="primary"
      size={props.size}
      icon={running() ? undefined : "play"}
      label={t("bench.run")}
      disabled={Boolean(benchBusy())}
      onPress={() => void runBench(false)}
    >
      <If when={running()}>
        <DelayedSpinner active={running()} size={12} class="text-primary-foreground" />
      </If>
    </Btn>
  );
}

/** 复制展开版 with an in-place ✓ for a moment. */
export function CopyBundledButton(props: { testID: string }) {
  const copied = createTransientFlag(1400);
  return (
    <IconBtn
      testID={props.testID}
      icon={copied.active() ? "check" : "copy"}
      tone={copied.active() ? "chart-2" : undefined}
      tooltip={tip(copied.active() ? t("bench.copied") : t("bench.copyBundled"))}
      onPress={() => {
        void copyBundled().then((ok) => {
          if (ok) copied.trigger();
        });
      }}
    />
  );
}

/** One summary fact; the slot keeps its place. */
function Fact(props: { children: JSX.Element; testID?: string }) {
  return (
    <Text testID={props.testID} style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
      {props.children}
    </Text>
  );
}

/** The run summary: passed count, the slowest case, peak memory; or why there is none. */
export function RunSummary(props: { testID: string }) {
  const r = () => benchReport();
  return (
    <View testID={props.testID} style={{ flexDirection: "row", alignItems: "center", gap: SPACE[16], minWidth: 0, flexShrink: 1 }}>
      <If
        when={r()}
        else={
          <Fact>{benchBusy() ? t("bench.running") : (benchDetail()?.samples.length ?? 0) === 0 ? t("bench.noSamples") : t("bench.notRun")}</Fact>
        }
      >
        <If
          when={!r()?.compile_error}
          else={
            <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-destructive">
              {t("bench.compileError")}
            </Text>
          }
        >
          <Text
            testID={`${props.testID}-passed`}
            style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }}
            class={verdictClass(r()?.ok ? "AC" : (r()?.verdict ?? "")).fg}
          >
            {t("bench.passed", { passed: r()?.passed_cases ?? 0, total: r()?.total_cases ?? 0 })}
          </Text>
          <Fact>{t("bench.maxTime", { ms: r()?.max_cpu_time_ms ?? 0 })}</Fact>
          <Fact>{t("bench.maxMemory", { mem: formatMemory(r()?.max_memory_kib ?? 0) })}</Fact>
          <If when={r()?.sanitize}>
            <Fact>{t("bench.withSanitizer")}</Fact>
          </If>
        </If>
      </If>
    </View>
  );
}

/** A quiet menu trigger showing the current value. */
function ValueTrigger(props: { testID: string; label: string }) {
  return (
    <View
      testID={props.testID}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ height: CONTROL.sm, paddingHorizontal: SPACE[6], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[2], ...colorTransition() }}
    >
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
        {props.label}
      </Text>
      <Chevron size="sm" />
    </View>
  );
}

function LimitsControls() {
  const meta = () => benchDetail()?.meta;
  const checkerEntries = computed<MenuEntry[]>(() => CHECKERS.map((c) => ({ id: c, label: t(`bench.checker.${c}`), checked: meta()?.checker === c })));
  const tlEntries = computed<MenuEntry[]>(() => TIME_LIMITS.map((ms) => ({ id: String(ms), label: `${ms / 1000}s`, checked: meta()?.time_limit_ms === ms })));
  const mlEntries = computed<MenuEntry[]>(() => MEMORY_LIMITS.map((mb) => ({ id: String(mb), label: `${mb}MB`, checked: meta()?.memory_limit_mb === mb })));
  const tl = () => {
    const ms = meta()?.time_limit_ms ?? 0;
    return ms % 1000 === 0 ? `${ms / 1000}s` : `${ms}ms`;
  };
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2], flexShrink: 0 }}>
      <AppMenu entries={checkerEntries()} align="end" minWidth={220} onSelect={(id) => updateMeta({ checker: id })} trigger={<ValueTrigger testID="bench-checker" label={meta()?.checker ?? ""} />} />
      <AppMenu entries={tlEntries()} align="end" minWidth={120} onSelect={(id) => updateMeta({ time_limit_ms: Number(id) })} trigger={<ValueTrigger testID="bench-tl" label={tl()} />} />
      <AppMenu entries={mlEntries()} align="end" minWidth={120} onSelect={(id) => updateMeta({ memory_limit_mb: Number(id) })} trigger={<ValueTrigger testID="bench-ml" label={`${meta()?.memory_limit_mb ?? 0}MB`} />} />
    </View>
  );
}

/** A folding section at the bottom (对拍 / 代码). */
function Fold(props: { testID: string; title: string; open: boolean; onToggle: () => void; trailing?: JSX.Element; children: JSX.Element }) {
  return (
    <View testID={props.testID} style={{ gap: SPACE[4] }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
        <View
          testID={`${props.testID}-toggle`}
          onPress={props.onToggle}
          class={`hover:bg-muted ${FOCUS_RING}`}
          style={{ height: CONTROL.lg, flex: 1, paddingLeft: SPACE[4], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
        >
          <Icon name={props.open ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
          <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-foreground">
            {props.title}
          </Text>
        </View>
        {props.trailing}
      </View>
      <Collapsible open={props.open}>
        <View style={{ paddingLeft: SPACE[24], paddingRight: SPACE[8], paddingBottom: SPACE[8], gap: SPACE[8] }}>{props.children}</View>
      </Collapsible>
    </View>
  );
}

function StressPanel() {
  const ready = () => Boolean(benchDetail()?.has_brute && benchDetail()?.has_gen);
  const s = () => benchStress();
  const ce = () => s()?.counterexample;
  const running = () => benchBusy() === "stress";
  return (
    <View testID="bench-stress-panel" style={{ gap: SPACE[8] }}>
      <If
        when={ready()}
        else={
          <View style={{ gap: SPACE[8], alignItems: "flex-start" }}>
            <Text style={{ ...TYPE.caption }} class="text-muted-foreground">
              {t("bench.stressHint")}
            </Text>
            <Btn testID="bench-stress-init" size="sm" icon="filePenLine" label={t("bench.stressInit")} onPress={prepareStress} />
          </View>
        }
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexWrap: "wrap" }}>
          <Btn testID="bench-stress-run" size="sm" variant="outline" icon={running() ? undefined : "play"} label={t("bench.stressRun")} disabled={Boolean(benchBusy())} onPress={() => void runStress(200)}>
            <If when={running()}>
              <DelayedSpinner active={running()} size={12} />
            </If>
          </Btn>
          <Btn testID="bench-stress-open-brute" size="sm" variant="ghost" label="brute.cpp" onPress={() => openInEditor("stress/brute.cpp")} />
          <Btn testID="bench-stress-open-gen" size="sm" variant="ghost" label="gen.cpp" onPress={() => openInEditor("stress/gen.cpp")} />
        </View>
        <If when={s() && !ce()}>
          <Text testID="bench-stress-result" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class={s()?.compile_error ? "text-destructive" : "text-muted-foreground"}>
            {s()?.compile_error ? t("bench.compileError") : t("bench.stressClean", { count: s()?.iterations_run ?? 0 })}
          </Text>
        </If>
        <If when={ce()}>
          <View testID="bench-stress-counterexample" style={{ gap: SPACE[8] }}>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], flex: 1, numberOfLines: 1 }} class="text-destructive">
                {t("bench.stressFound", { verdict: verdictLabel(ce()?.verdict ?? ""), seed: ce()?.seed ?? 0 })}
              </Text>
              <Btn testID="bench-stress-add" size="sm" variant="primary" icon="plus" label={t("bench.addAsSample")} onPress={() => void addCounterexample()} />
            </View>
            <View style={{ flexDirection: "row", gap: SPACE[8] }}>
              {[
                [t("bench.input"), ce()?.input ?? ""],
                [t("bench.stressMine"), ce()?.solution_stdout ?? ""],
                [t("bench.stressBrute"), ce()?.brute_stdout ?? ""],
              ].map(([label, text]) => (
                <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
                  <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
                    {label}
                  </Text>
                  <View class="bg-muted" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], maxHeight: 200 }}>
                    <Scroll style={{ maxHeight: 184 }}>
                      <Text style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
                        {text || " "}
                      </Text>
                    </Scroll>
                  </View>
                </View>
              ))}
            </View>
          </View>
        </If>
      </If>
    </View>
  );
}

/** The light code box: `main.cpp` as text, saved back with a conflict check. */
function CodePanel() {
  const draft = signal(benchDetail()?.source?.text ?? "");
  const loadedHash = signal(benchDetail()?.source?.hash);
  const conflict = signal(false);
  const saved = createTransientFlag(1400);
  const dirty = () => draft() !== (benchDetail()?.source?.text ?? "") || loadedHash() !== benchDetail()?.source?.hash;
  const reload = () => {
    reloadBench();
    draft.set(benchDetail()?.source?.text ?? "");
    loadedHash.set(benchDetail()?.source?.hash);
    conflict.set(false);
  };
  const save = () => {
    const res = saveSource(draft(), loadedHash());
    if (res === "conflict") {
      conflict.set(true);
      return;
    }
    if (res === "ok") {
      loadedHash.set(benchDetail()?.source?.hash);
      saved.trigger();
    }
  };
  return (
    <View testID="bench-code-panel" style={{ gap: SPACE[8] }}>
      <Input
        testID="bench-code-input"
        multiline
        autoCapitalize="none"
        autoCorrect={false}
        value={draft()}
        placeholder={t("bench.codePlaceholder")}
        onChange={(e) => draft.set(e.value)}
        class="bg-background border border-border focus:border-input text-foreground placeholder:text-muted-foreground"
        style={{ minHeight: 160, maxHeight: 420, borderRadius: RADIUS.sm, padding: SPACE[8], fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
      />
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
        <If when={conflict()}>
          <Text testID="bench-code-conflict" style={{ ...TYPE.caption, flex: 1 }} class="text-destructive">
            {t("bench.codeConflict")}
          </Text>
          <Btn testID="bench-code-reload" size="sm" variant="ghost" label={t("bench.codeReload")} onPress={reload} />
        </If>
        <View style={{ flex: 1 }} />
        <Btn
          testID="bench-code-save"
          size="sm"
          variant={dirty() ? "primary" : "outline"}
          icon={saved.active() ? "check" : undefined}
          label={saved.active() ? t("bench.codeSaved") : t("bench.codeSave")}
          disabled={!dirty() && !saved.active()}
          onPress={save}
          style={{ minWidth: 72 }}
        />
      </View>
    </View>
  );
}

export function Workbench(props: { onBack: () => void; readOnly: boolean }) {
  const d = () => benchDetail();
  const stressOpen = signal(false);
  const codeOpen = signal(false);
  const moreEntries = computed<MenuEntry[]>(() => [
    { id: "asan", label: t("bench.runSanitized"), icon: "shieldCheck", disabled: Boolean(benchBusy()) },
    { id: "page", label: t("bench.openPage"), icon: "globe", disabled: !d()?.meta.url },
    { id: "mini", label: t("bench.popOut"), icon: "panelRight" },
    { separator: true, id: "sep" },
    { id: "auto", label: t("bench.autoRun"), checked: benchAutoRun() },
    { id: "reset", label: t("bench.stopwatchReset"), icon: "rotateCcw", disabled: stopwatchSeconds() === 0 },
  ]);
  const onMore = (id: string) => {
    if (id === "asan") void runBench(true);
    else if (id === "page") openProblemPage();
    else if (id === "mini") openBenchMini();
    else if (id === "auto") benchAutoRun.set(!benchAutoRun());
    else if (id === "reset") resetStopwatch();
  };
  const mark = () => {
    if (markDone()) showToast({ tone: "success", text: t("bench.markedToast") });
  };
  const compileErr = () => {
    const r = benchReport();
    return r?.compile_error ? r.compile_error.stderr || r.compile_stderr || "" : "";
  };

  return (
    <View testID="practice-bench" style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
      {/* Head */}
      <Toolbar testID="bench-head" style={{ paddingRight: GUTTER_X, gap: SPACE[8] }}>
        <IconBtn testID="bench-back" icon="arrowLeft" tooltip={tip(t("common.back"))} onPress={props.onBack} />
        <View style={{ flexShrink: 1, minWidth: 0, flexDirection: "row", alignItems: "baseline", gap: SPACE[8] }}>
          <TruncText testID="bench-title" style={{ ...TYPE.strong, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {d()?.meta.title ?? ""}
          </TruncText>
          <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
            {d()?.rel_path ?? ""}
          </Text>
        </View>
        <View style={{ flex: 1 }} />
        <StopwatchPill testID="bench-stopwatch" />
        <RunButton testID="bench-run" />
        <CopyBundledButton testID="bench-copy" />
        <IconBtn testID="bench-editor" icon="squareCode" tooltip={tip(t("bench.openEditor"))} onPress={() => openInEditor()} />
        <AppMenu
          entries={moreEntries()}
          align="end"
          minWidth={200}
          onSelect={onMore}
          trigger={
            <View testID="bench-more" class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`} style={{ width: CONTROL.md, height: CONTROL.md, borderRadius: RADIUS.sm, alignItems: "center", justifyContent: "center", ...colorTransition() }}>
              <Icon name="ellipsis" tone="muted-foreground" />
            </View>
          }
        />
        <If
          when={benchMarked() && notesEnabled()}
          else={
            <Btn
              testID="bench-mark"
              icon="check"
              label={benchMarked() ? t("bench.marked") : benchMarkTarget()?.status === "upsolved" ? t("bench.markUpsolved") : t("bench.mark")}
              disabled={props.readOnly || benchMarked()}
              onPress={mark}
            />
          }
        >
          <Btn testID="bench-review" icon="notebookPen" label={t("bench.review")} onPress={() => openNotes({ link: benchNoteKey() })} />
        </If>
      </Toolbar>

      {/* Summary */}
      <View class="border-b border-border" style={{ height: CONTROL.lg + SPACE[8], flexShrink: 0, paddingLeft: GUTTER_X, paddingRight: GUTTER_X - SPACE[4], flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
        <RunSummary testID="bench-summary" />
        <View style={{ flex: 1 }} />
        <LimitsControls />
      </View>

      <Scroll smoothWheel testID="bench-scroll" style={{ flex: 1, minHeight: 0 }} contentStyle={{ alignItems: "center", paddingHorizontal: GUTTER_X - SPACE[4], paddingTop: SPACE[12], paddingBottom: SPACE[48] }}>
        <View style={{ width: "100%", maxWidth: 1040, gap: SPACE[16] }}>
          <If when={compileErr()}>
            <View testID="bench-compile-error" selectable class="bg-destructive/8" style={{ borderRadius: RADIUS.sm, padding: SPACE[12], maxHeight: 280 }}>
              <Scroll style={{ maxHeight: 256 }}>
                <Text style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
                  {compileErr()}
                </Text>
              </Scroll>
            </View>
          </If>

          <SampleList readOnly={props.readOnly} />

          <View style={{ gap: SPACE[4] }}>
            <Fold testID="bench-stress" title={t("bench.stress")} open={stressOpen()} onToggle={() => stressOpen.set(!stressOpen())}>
              <StressPanel />
            </Fold>
            <Fold testID="bench-code" title={t("bench.code")} open={codeOpen()} onToggle={() => codeOpen.set(!codeOpen())}>
              <If when={codeOpen()}>
                <CodePanel />
              </If>
            </Fold>
          </View>
        </View>
      </Scroll>
    </View>
  );
}
