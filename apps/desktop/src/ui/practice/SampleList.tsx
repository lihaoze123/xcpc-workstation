// 小窗的样例列表（Phase 11 v2 §5 M1 / M4 / M7）：放在小窗的内嵌面板里，行与行之间只有 1px 横线。
// - 行头 36pt：折叠箭头 + 「样例 N」+ 右侧固定宽度结果槽（✓ 12ms 3MB / ✗ 答案错误）；悬停浮出编辑、删除（删除要再点一次）。
// - 未运行时全部展开；评测后通过的收起成一行、失败的保持展开；手动收放优先，直到下一次评测结果出来。
// - 展开内容与行头文字左对齐：平时「输入 / 期望输出」上下排；失败时换成「期望 │ 实际」左右对照，
//   首个差异行淡危险色底并滚到这一行；运行出错 / 超时，「实际」栏显示 stderr 摘要（最多 8 行），不加色条（颜色只由结果圆环与结果槽承担）。
// - 单块超过 12 行截断，「展开全部（共 N 行）」；标签行悬停浮出复制。
// - 没有样例时只有「+ 添加样例」，默认展开内联表单。

import { Clipboard, computed, signal, Text, View, type JSX } from "nsh";
import { Input } from "nsh/base";
import { Menu as DesktopMenu } from "nsh/desktop";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, createTransientFlag, FOCUS_RING, IconBtn, tip } from "../kit";
import { ConfirmDeleteModal } from "../Modal";
import { MONO } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, ICON_SIZE, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { benchDetail, benchReport, caseFor, deleteSample, saveSample, verdictTone, type BenchSample, type CaseResult } from "./benchStore";

/** The plain words in a row's result slot and the result summary (`答案错误`); nothing for a pass. */
export function verdictShort(v: string): string {
  switch (v) {
    case "AC":
    case "OK":
      return "";
    case "WA":
    case "PE":
      return t("bench.short.wa");
    case "TLE":
      return t("bench.short.tle");
    case "MLE":
      return t("bench.short.mle");
    case "RE":
      return t("bench.short.re");
    case "CE":
      return t("bench.compileError");
    case "NO_EXPECTED":
      return t("bench.noExpected");
    default:
      return v;
  }
}

/** `01` → `1`; other names as they are. */
export function sampleLabel(name: string): string {
  return /^\d+$/.test(name) ? String(Number(name)) : name;
}

export function formatMemoryMb(kib: number): string {
  if (!kib || kib <= 0) return "";
  const mb = kib / 1024;
  return mb >= 10 ? `${Math.round(mb)}MB` : `${mb.toFixed(1)}MB`;
}

/** Lines of a sample file; the trailing newline every file ends with is not a line to show. */
export function splitLines(s: string | null | undefined): string[] {
  const body = (s ?? "").replace(/\n+$/, "");
  return body ? body.split("\n") : [];
}

/** The 0-based first line where `actual` differs from `expected` (whitespace-insensitive per line). */
export function firstDiffLine(result: CaseResult, expected: string[], actual: string[]): { expected: number; actual: number } | undefined {
  const d = (result.diff ?? []).find((x) => x.kind !== "equal");
  if (d) {
    const e = d.expected_line ?? d.actual_line ?? 1;
    const a = d.actual_line ?? d.expected_line ?? 1;
    return { expected: Math.max(0, e - 1), actual: Math.max(0, a - 1) };
  }
  const norm = (x: string | undefined) => (x ?? "").trim().split(/\s+/).join(" ");
  for (let i = 0; i < Math.max(expected.length, actual.length); i++) {
    if (norm(expected[i]) !== norm(actual[i])) return { expected: i, actual: i };
  }
  return undefined;
}

/** Lines shown per block before 「展开全部」. */
export const MAX_LINES = 12;
/** stderr lines shown for a runtime error or a timeout. */
const STDERR_LINES = 8;
/** Row height (M4). */
const ROW_H = 36;
/** Row side padding inside the panel. */
const PAD = SPACE[12];
/** Where a row's text starts: after the chevron; open content aligns with it. */
const TEXT_INDENT = PAD + ICON_SIZE.sm + SPACE[6];
/** The right-hand result slot keeps its width whatever it says. */
const SLOT_W = 120;

const MONO_TEXT = { fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption } as const;

/**
 * A run of monospace lines. Over `MAX_LINES` it shows a window (around `highlight` when there is
 * one) until 「展开全部」; the highlighted line gets a faint danger background.
 */
export function CodeLines(props: { lines: string[]; highlight?: number; max?: number; testID?: string; onBeforeLayoutChange?: () => void }) {
  const all = signal(false);
  const max = () => props.max ?? MAX_LINES;
  const start = () => {
    if (all() || props.lines.length <= max()) return 0;
    const h = props.highlight;
    if (h === undefined || h < max()) return 0;
    return Math.min(Math.max(0, h - 3), props.lines.length - max());
  };
  const shown = () => (all() || props.lines.length <= max() ? props.lines : props.lines.slice(start(), start() + max()));
  return (
    <View style={{ gap: SPACE[2] }}>
      <View testID={props.testID} selectable>
        <If
          when={props.lines.length > 0}
          else={
            <Text style={{ ...MONO_TEXT, numberOfLines: 1 }} class="text-foreground">
              {" "}
            </Text>
          }
        >
          <Each of={shown().map((line, i) => ({ line, at: start() + i }))} key={(x) => x.at}>
            {(x) => (
              <View class={x().at === props.highlight ? "bg-destructive/10" : undefined} style={{ borderRadius: RADIUS.xs, marginHorizontal: -SPACE[4], paddingHorizontal: SPACE[4] }}>
                <Text style={MONO_TEXT} class="text-foreground">
                  {x().line || " "}
                </Text>
              </View>
            )}
          </Each>
        </If>
      </View>
      <If when={!all() && props.lines.length > max()}>
        <View
          testID={props.testID ? `${props.testID}-all` : undefined}
          onPress={() => {
            props.onBeforeLayoutChange?.();
            all.set(true);
          }}
          class={`group ${FOCUS_RING}`}
          style={{ alignSelf: "flex-start", borderRadius: RADIUS.xs }}
        >
          <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground group-hover:text-foreground transition-colors">
            {t("bench.showAll", { count: props.lines.length })}
          </Text>
        </View>
      </If>
    </View>
  );
}

/** A block's label row; copy floats in on hover. Fixed height so hovering never shifts anything. */
export function BlockLabel(props: { label: string; text: string; testID?: string }) {
  const copied = createTransientFlag(1200);
  const copy = () =>
    void Clipboard.writeText(props.text)
      .then(() => copied.trigger())
      .catch(() => {});
  return (
    <View style={{ height: CONTROL.sm, flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
      <Text style={{ ...TYPE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
        {props.label}
      </Text>
      <View style={{ flex: 1 }} />
      <View class={copied.active() ? undefined : "opacity-0 group-hover:opacity-100"}>
        <IconBtn testID={props.testID ? `${props.testID}-copy` : undefined} icon={copied.active() ? "check" : "copy"} size="sm" tone={copied.active() ? "chart-2" : "muted-foreground"} tooltip={tip(t("bench.copy"))} onPress={copy} />
      </View>
    </View>
  );
}

/** Label + borderless `--bg-elevated` block (stacked layout). */
function CodeBlock(props: { label: string; text: string; testID?: string; onBeforeLayoutChange?: () => void }) {
  return (
    <View class="group">
      <BlockLabel label={props.label} text={props.text} testID={props.testID} />
      <View class="bg-muted" style={{ borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], paddingVertical: SPACE[6] }}>
        <CodeLines lines={splitLines(props.text)} testID={props.testID} onBeforeLayoutChange={props.onBeforeLayoutChange} />
      </View>
    </View>
  );
}

function StderrFold(props: { text: string; testID: string; onBeforeLayoutChange?: () => void }) {
  const open = signal(false);
  return (
    <View style={{ gap: SPACE[4] }}>
      <View
        testID={`${props.testID}-toggle`}
        onPress={() => {
          props.onBeforeLayoutChange?.();
          open.set(!open());
        }}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{ height: CONTROL.sm, alignSelf: "flex-start", paddingHorizontal: SPACE[4], marginLeft: -SPACE[4], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[4], ...colorTransition() }}
      >
        <Icon name={open() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
          {t("bench.stderr", { count: splitLines(props.text).length })}
        </Text>
      </View>
      <If when={open()}>
        <View class="bg-muted" style={{ borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], paddingVertical: SPACE[6] }}>
          <CodeLines lines={splitLines(props.text)} testID={props.testID} onBeforeLayoutChange={props.onBeforeLayoutChange} />
        </View>
      </If>
    </View>
  );
}

/** 「期望 │ 实际」 side by side for a failing sample (M4). */
function Compare(props: { sample: BenchSample; result: CaseResult; testID: string; onBeforeLayoutChange?: () => void }) {
  const expected = computed(() => splitLines(props.sample.expected));
  const runtime = () => ["RE", "TLE", "MLE"].includes(props.result.verdict) && (props.result.stderr ?? "").trim().length > 0;
  const actualText = () => (runtime() ? (props.result.stderr ?? "") : (props.result.stdout ?? ""));
  const actual = computed(() => splitLines(actualText()));
  const diff = computed(() => (runtime() ? undefined : firstDiffLine(props.result, expected(), actual())));
  const column = (label: string, text: string, body: JSX.Element, id: string, divider: boolean) => (
    <View class={divider ? "group border-r border-border" : "group"} style={{ flex: 1, minWidth: 0, paddingHorizontal: SPACE[8], paddingBottom: SPACE[6] }}>
      <BlockLabel label={label} text={text} testID={id} />
      {body}
    </View>
  );
  return (
    <View testID={`${props.testID}-compare`} class="bg-muted" style={{ flexDirection: "row", borderRadius: RADIUS.sm, overflow: "hidden" }}>
      {column(
        t("bench.expectedShort"),
        props.sample.expected ?? "",
        <CodeLines lines={expected()} highlight={diff()?.expected} testID={`${props.testID}-expected`} onBeforeLayoutChange={props.onBeforeLayoutChange} />,
        `${props.testID}-expected`,
        true,
      )}
      {column(
        t("bench.actualShort"),
        actualText(),
        <If
          when={runtime()}
          else={<CodeLines lines={actual()} highlight={diff()?.actual} testID={`${props.testID}-actual`} onBeforeLayoutChange={props.onBeforeLayoutChange} />}
        >
          <View testID={`${props.testID}-runtime`}>
            <CodeLines lines={actual()} max={STDERR_LINES} testID={`${props.testID}-actual`} onBeforeLayoutChange={props.onBeforeLayoutChange} />
          </View>
        </If>,
        `${props.testID}-actual`,
        false,
      )}
    </View>
  );
}

function SampleBody(props: { sample: BenchSample; result?: CaseResult; testID: string; onBeforeLayoutChange?: () => void }) {
  const r = () => props.result;
  const failing = () => {
    const v = r()?.verdict;
    return v !== undefined && (verdictTone(v) === "bad" || verdictTone(v) === "warn");
  };
  const hasExpected = () => props.sample.expected != null;
  /** Without an answer to compare with, the output is what there is to look at. */
  const showActual = () => Boolean(r()) && (!hasExpected() || r()?.verdict === "NO_EXPECTED");
  const debugOutput = () => {
    const res = r();
    const stderr = res?.stderr ?? "";
    if (!res || !stderr.trim()) return "";
    // A runtime error's stderr is already in the 实际 column.
    if (failing() && ["RE", "TLE", "MLE"].includes(res.verdict)) return "";
    return stderr;
  };
  return (
    <View style={{ gap: SPACE[4], paddingLeft: TEXT_INDENT, paddingRight: PAD, paddingBottom: SPACE[12] }}>
      <CodeBlock label={t("bench.input")} text={props.sample.input} testID={`${props.testID}-input`} onBeforeLayoutChange={props.onBeforeLayoutChange} />
      <If
        when={failing() && r()}
        else={
          <>
            <If when={hasExpected()}>
              <CodeBlock label={t("bench.expected")} text={props.sample.expected ?? ""} testID={`${props.testID}-expected`} onBeforeLayoutChange={props.onBeforeLayoutChange} />
            </If>
            <If when={showActual()}>
              <CodeBlock label={t("bench.actual")} text={r()?.stdout ?? ""} testID={`${props.testID}-actual`} onBeforeLayoutChange={props.onBeforeLayoutChange} />
            </If>
          </>
        }
      >
        <View style={{ paddingTop: SPACE[4] }}>
          <Compare sample={props.sample} result={r()!} testID={props.testID} onBeforeLayoutChange={props.onBeforeLayoutChange} />
        </View>
      </If>
      <If when={debugOutput()}>
        <View style={{ paddingTop: SPACE[4] }}>
          <StderrFold text={debugOutput()} testID={`${props.testID}-stderr`} onBeforeLayoutChange={props.onBeforeLayoutChange} />
        </View>
      </If>
    </View>
  );
}

/** The fixed-width slot at a row's right end: nothing before a run. */
function ResultSlot(props: { result?: CaseResult; testID: string }) {
  const tone = () => (props.result ? verdictTone(props.result.verdict) : undefined);
  const stats = () => {
    const r = props.result;
    if (!r) return "";
    const mem = formatMemoryMb(r.peak_memory_kib);
    return mem ? `${r.cpu_time_ms}ms  ${mem}` : `${r.cpu_time_ms}ms`;
  };
  return (
    <View testID={`${props.testID}-mark`} style={{ width: SLOT_W, flexShrink: 0, flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[4] }}>
      <If when={props.result}>
        <If when={tone() === "ok" || tone() === "bad" || tone() === "warn"}>
          <Icon name={tone() === "ok" ? "check" : "x"} size="sm" tone={tone() === "ok" ? "chart-2" : "destructive"} />
        </If>
        <If
          when={tone() === "ok" || tone() === "muted"}
          else={
            <Text testID={`${props.testID}-verdict`} style={{ ...TYPE.caption, flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-destructive">
              {verdictShort(props.result!.verdict)}
            </Text>
          }
        >
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
            {tone() === "muted" ? `${verdictShort(props.result!.verdict)}  ${stats()}` : stats()}
          </Text>
        </If>
      </If>
    </View>
  );
}

const editorInputClass = "bg-card border border-border focus:border-input text-foreground";

function SampleEditor(props: { initial?: BenchSample; onDone: () => void; testID: string }) {
  const input = signal(props.initial?.input ?? "");
  const expected = signal(props.initial?.expected ?? "");
  const field = (label: string, value: () => string, set: (v: string) => void, id: string, autoFocus?: boolean) => (
    <View style={{ gap: SPACE[4] }}>
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
        {label}
      </Text>
      <Input
        testID={id}
        multiline
        autoFocus={autoFocus}
        autoCapitalize="none"
        autoCorrect={false}
        value={value()}
        onChange={(e) => set(e.value)}
        class={editorInputClass}
        style={{ minHeight: 72, maxHeight: 200, borderRadius: RADIUS.sm, padding: SPACE[8], ...MONO_TEXT }}
      />
    </View>
  );
  const save = () => {
    if (saveSample(props.initial?.name, input(), expected())) props.onDone();
  };
  return (
    <View testID={props.testID} style={{ gap: SPACE[8], paddingLeft: TEXT_INDENT, paddingRight: PAD, paddingBottom: SPACE[12] }}>
      {field(t("bench.input"), input, (v) => input.set(v), `${props.testID}-input`, true)}
      {field(t("bench.expected"), expected, (v) => expected.set(v), `${props.testID}-expected`)}
      <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
        <Btn testID={`${props.testID}-cancel`} variant="ghost" size="sm" label={t("common.cancel")} onPress={props.onDone} />
        <Btn testID={`${props.testID}-save`} variant="primary" size="sm" label={t("bench.saveSample")} disabled={!input().trim()} onPress={save} />
      </View>
    </View>
  );
}

function SampleRow(props: {
  sample: BenchSample;
  open: boolean;
  onToggle: () => void;
  onRequestDelete: (sample: BenchSample) => void;
  onBeforeLayoutChange?: () => void;
}) {
  const editing = signal(false);
  const setEditing = (next: boolean) => {
    props.onBeforeLayoutChange?.();
    editing.set(next);
  };
  const armed = createTransientFlag(3000);
  const result = () => caseFor(benchReport(), props.sample.name);
  const id = () => `bench-sample-${props.sample.name}`;
  const remove = () => {
    if (!armed.active()) {
      armed.trigger();
      return;
    }
    armed.clear();
    props.onBeforeLayoutChange?.();
    deleteSample(props.sample.name);
  };
  return (
    <View testID={id()} class="border-b border-border">
      <View
        testID={`${id()}-row`}
        onPress={props.onToggle}
        onContextMenu={(e) =>
          void DesktopMenu.popup(
            [
              { label: t("bench.editSample"), onSelect: () => setEditing(true) },
              { type: "separator" as const },
              {
                label: t("bench.deleteSample"),
                destructive: true,
                onSelect: () => props.onRequestDelete(props.sample),
              },
            ],
            { x: e.pagePosition.x, y: e.pagePosition.y },
          )
        }
        class={`group hover:bg-muted ${FOCUS_RING}`}
        style={{ height: ROW_H, paddingLeft: PAD, paddingRight: PAD, flexDirection: "row", alignItems: "center", gap: SPACE[6], ...colorTransition() }}
      >
        <Icon name={props.open || editing() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
        <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"], flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {t("bench.sampleLabel", { n: sampleLabel(props.sample.name) })}
        </Text>
        <View style={{ flex: 1 }} />
        <View class={armed.active() ? undefined : "opacity-0 group-hover:opacity-100"} style={{ flexDirection: "row", alignItems: "center", gap: SPACE[2] }}>
          <IconBtn testID={`${id()}-edit`} icon="pencil" size="sm" tone="muted-foreground" tooltip={tip(t("bench.editSample"))} onPress={() => setEditing(true)} />
          <IconBtn
            testID={`${id()}-delete`}
            icon="trash"
            size="sm"
            tone={armed.active() ? "destructive" : "muted-foreground"}
            tooltip={tip(armed.active() ? t("bench.deleteConfirm") : t("bench.deleteSample"))}
            onPress={remove}
          />
        </View>
        <ResultSlot result={result()} testID={id()} />
      </View>
      <If
        when={editing()}
        else={
          <If when={props.open}>
            <SampleBody sample={props.sample} result={result()} testID={id()} onBeforeLayoutChange={props.onBeforeLayoutChange} />
          </If>
        }
      >
        <SampleEditor initial={props.sample} testID={`${id()}-editor`} onDone={() => setEditing(false)} />
      </If>
    </View>
  );
}

export function SampleList(props: { onBeforeLayoutChange?: () => void } = {}) {
  const samples = computed(() => benchDetail()?.samples ?? []);
  /**
   * Rows opened or closed by hand, for the result they were toggled under: a new result (or
   * another problem) starts over from the defaults.
   */
  const hand = signal<{ dir?: string; report?: object; opened: ReadonlySet<string>; closed: ReadonlySet<string> }>({ opened: new Set(), closed: new Set() });
  const current = () => {
    const h = hand();
    return h.dir === benchDetail()?.dir && h.report === benchReport() ? h : { opened: new Set<string>(), closed: new Set<string>() };
  };
  /** Before a run everything is open; after one, passes fold and failures stay open (M1). */
  const defaultOpen = (name: string) => {
    const rep = benchReport();
    if (!rep) return true;
    if (rep.compile_error) return false;
    const r = caseFor(rep, name);
    return !r || verdictTone(r.verdict) !== "ok";
  };
  const isOpen = (name: string) => {
    const h = current();
    if (h.opened.has(name)) return true;
    if (h.closed.has(name)) return false;
    return defaultOpen(name);
  };
  const toggle = (name: string) => {
    props.onBeforeLayoutChange?.();
    const now = isOpen(name);
    const h = current();
    const opened = new Set(h.opened);
    const closed = new Set(h.closed);
    if (now) {
      opened.delete(name);
      closed.add(name);
    } else {
      closed.delete(name);
      opened.add(name);
    }
    hand.set({ dir: benchDetail()?.dir, report: benchReport(), opened, closed });
  };
  /** The add form: never auto-expanded when no samples exist (D4). */
  const addState = signal<{ dir?: string; open: boolean } | undefined>(undefined);
  const adding = () => {
    const s = addState();
    return s && s.dir === benchDetail()?.dir ? s.open : false;
  };
  const setAdding = (open: boolean) => {
    props.onBeforeLayoutChange?.();
    addState.set({ dir: benchDetail()?.dir, open });
  };
  const pendingDelete = signal<BenchSample | undefined>(undefined);
  return (
    <View testID="bench-samples">
      <Each of={samples()} key={(s) => s.name}>
        {(s) => (
          <SampleRow
            sample={s()}
            open={isOpen(s().name)}
            onToggle={() => toggle(s().name)}
            onRequestDelete={(sample) => pendingDelete.set(sample)}
            onBeforeLayoutChange={props.onBeforeLayoutChange}
          />
        )}
      </Each>
      <If
        when={adding()}
        else={
          <If
            when={samples().length === 0}
            else={
              <View
                testID="bench-add-sample"
                onPress={() => setAdding(true)}
                class={`hover:bg-muted ${FOCUS_RING}`}
                style={{ height: ROW_H, paddingLeft: PAD, paddingRight: PAD, flexDirection: "row", alignItems: "center", gap: SPACE[6], ...colorTransition() }}
              >
                <Icon name="plus" size="sm" tone="muted-foreground" />
                <Text style={{ ...TYPE.body, numberOfLines: 1 }} class="text-muted-foreground">
                  {t("bench.addSample")}
                </Text>
              </View>
            }
          >
            <View
              testID="bench-samples-empty"
              style={{
                paddingHorizontal: SPACE[16],
                paddingVertical: SPACE[32],
                alignItems: "center",
                justifyContent: "center",
                gap: SPACE[8],
              }}
            >
              <Btn
                testID="bench-add-sample"
                variant="outline"
                icon="plus"
                label={t("bench.addSampleAction")}
                onPress={() => setAdding(true)}
              />
              <Text
                testID="bench-empty-companion-hint"
                style={{ ...TYPE.caption, textAlign: "center" }}
                class="text-muted-foreground"
              >
                {t("bench.emptyCompanionHint")}
              </Text>
            </View>
          </If>
        }
      >
        <View style={{ paddingTop: SPACE[12] }}>
          <SampleEditor testID="bench-new-sample" onDone={() => setAdding(false)} />
        </View>
      </If>
      <ConfirmDeleteModal
        open={Boolean(pendingDelete())}
        onClose={() => pendingDelete.set(undefined)}
        testID="bench-sample-delete-modal"
        confirmTestID="bench-sample-delete-confirm"
        title={pendingDelete() ? t("bench.deleteSampleTitle", { n: sampleLabel(pendingDelete()!.name) }) : ""}
        description={t("bench.deleteSampleDesc")}
        onConfirm={() => {
          const target = pendingDelete();
          pendingDelete.set(undefined);
          if (!target) return;
          props.onBeforeLayoutChange?.();
          deleteSample(target.name);
        }}
      />
    </View>
  );
}
