// 小窗的样例列表 (Phase 11C §4.4, 2026-12-07 第三轮对齐)：一行一个样例（编号靠左；耗时、✓/✗、结果缩写靠右），
// 整行点击展开 / 收起；展开只看输入 / 期望 / 实际三块纯文本（上下排列，适合窄窗；输出差异标注
// 推迟到远期），调试输出默认折叠。展开内容缩进到序号之后、序号加粗，末尾有「编辑」「删除」文字链接，行的右键菜单里也有，
// 末尾「+ 添加样例」原位打开上下两个输入框。

import { computed, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING } from "../kit";
import { Menu as DesktopMenu } from "nsh/desktop";
import { MONO } from "../theme";
import { colorTransition, FONT_WEIGHT, CONTROL, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import {
  benchDetail,
  benchReport,
  caseFor,
  deleteSample,
  saveSample,
  verdictTone,
  type BenchSample,
  type CaseResult,
  } from "./benchStore";

/** A run's main reason in words, its short code kept for those who read them. */
export function verdictWords(v: string): string {
  switch (v) {
    case "AC":
      return t("bench.verdict.ac");
    case "WA":
    case "PE":
      return t("bench.verdict.wa", { code: v });
    case "TLE":
      return t("bench.verdict.tle");
    case "MLE":
      return t("bench.verdict.mle");
    case "RE":
      return t("bench.verdict.re");
    case "CE":
      return t("bench.compileError");
    case "NO_EXPECTED":
      return t("bench.noExpected");
    default:
      return v;
  }
}

/** The short code shown in a row; nothing for a pass. */
export function verdictCode(v: string): string {
  if (v === "AC") return "";
  if (v === "NO_EXPECTED") return t("bench.noExpected");
  return v;
}

/** ✓ / ✗ in the row; empty slot before the first run. */
function RowMark(props: { result?: CaseResult; testID: string }) {
  const tone = () => (props.result ? verdictTone(props.result.verdict) : undefined);
  return (
    <View testID={props.testID} style={{ width: 16, flexShrink: 0, alignItems: "flex-end" }}>
      <If when={tone() && tone() !== "muted"}>
        <Icon name={tone() === "ok" ? "check" : "x"} size="sm" tone={tone() === "ok" ? "chart-2" : "destructive"} />
      </If>
    </View>
  );
}

function CodeBlock(props: { label: string; text: string; testID?: string }) {
  // Fit the content: the trailing newline every sample file ends with is not a line to show.
  const body = () => props.text.replace(/\n+$/, "");
  return (
    <View style={{ gap: SPACE[2] }}>
      <If when={props.label}>
        <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
          {props.label}
        </Text>
      </If>
      <View selectable class="bg-muted" style={{ borderRadius: RADIUS.xs, paddingHorizontal: SPACE[8], paddingVertical: SPACE[4], maxHeight: 200 }}>
        <Scroll style={{ maxHeight: 192 }}>
          <Text testID={props.testID} style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
            {body().length > 0 ? body() : " "}
          </Text>
        </Scroll>
      </View>
    </View>
  );
}

/** `01` → `1`; other names as they are. */
function sampleLabel(name: string): string {
  return /^\d+$/.test(name) ? String(Number(name)) : name;
}

function lineCount(s: string): number {
  const trimmed = s.replace(/\n+$/, "");
  return trimmed ? trimmed.split("\n").length : 0;
}

function StderrFold(props: { text: string; testID: string }) {
  const open = signal(false);
  return (
    <View style={{ gap: SPACE[4] }}>
      <View
        testID={`${props.testID}-toggle`}
        onPress={() => open.set(!open())}
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{ height: CONTROL.sm, alignSelf: "flex-start", paddingHorizontal: SPACE[4], borderRadius: RADIUS.xs, flexDirection: "row", alignItems: "center", gap: SPACE[4], ...colorTransition() }}
      >
        <Icon name={open() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
          {t("bench.stderr", { count: lineCount(props.text) })}
        </Text>
      </View>
      <If when={open()}>
        <CodeBlock label="" text={props.text} testID={props.testID} />
      </If>
    </View>
  );
}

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
        class="bg-background border border-border focus:border-input text-foreground"
        style={{ minHeight: 72, maxHeight: 200, borderRadius: RADIUS.sm, padding: SPACE[8], fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
      />
    </View>
  );
  const save = () => {
    if (saveSample(props.initial?.name, input(), expected())) props.onDone();
  };
  return (
    <View testID={props.testID} style={{ gap: SPACE[8], paddingLeft: props.initial ? INDENT : SPACE[8], paddingRight: SPACE[8], paddingBottom: SPACE[8] }}>
      {field(t("bench.input"), input, (v) => input.set(v), `${props.testID}-input`, true)}
      {field(t("bench.expected"), expected, (v) => expected.set(v), `${props.testID}-expected`)}
      <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
        <Btn testID={`${props.testID}-cancel`} variant="ghost" size="sm" label={t("common.cancel")} onPress={props.onDone} />
        <Btn testID={`${props.testID}-save`} variant="primary" size="sm" label={t("bench.saveSample")} disabled={!input().trim()} onPress={save} />
      </View>
    </View>
  );
}

function formatMemoryMb(kib: number): string {
  if (!kib || kib <= 0) return "";
  const mb = kib / 1024;
  return mb >= 10 ? `${Math.round(mb)}MB` : `${mb.toFixed(1)}MB`;
}

/** Row padding: open content aligns cleanly with sample rows. */
const INDENT = SPACE[12];

/** A quiet text link under an open sample. */
function TextAction(props: { label: string; onPress: () => void; testID: string }) {
  return (
    <View testID={props.testID} onPress={props.onPress} class={`group ${FOCUS_RING}`} style={{ borderRadius: RADIUS.xs, paddingVertical: SPACE[2] }}>
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground group-hover:text-foreground transition-colors">
        {props.label}
      </Text>
    </View>
  );
}

function SampleBody(props: { sample: BenchSample; result?: CaseResult; onEdit: () => void; testID: string }) {
  const r = () => props.result;
  const isWa = () => {
    const v = r()?.verdict;
    return v === "WA" || v === "PE";
  };
  return (
    <View style={{ gap: SPACE[6], paddingLeft: INDENT, paddingRight: SPACE[12], paddingBottom: SPACE[8] }}>
      <CodeBlock label={t("bench.input")} text={props.sample.input} testID={`${props.testID}-input`} />
      <If
        when={isWa() && r()}
        else={
          <View style={{ gap: SPACE[6] }}>
            <CodeBlock label={t("bench.expected")} text={props.sample.expected ?? ""} testID={`${props.testID}-expected`} />
            <If when={r()}>
              <CodeBlock label={t("bench.actual")} text={r()?.stdout ?? ""} testID={`${props.testID}-actual`} />
            </If>
          </View>
        }
      >
        {/* WA side-by-side comparison separated by a 1px vertical divider on secondary surface (§5). */}
        <View class="bg-muted" style={{ flexDirection: "row", borderRadius: RADIUS.xs, overflow: "hidden" }}>
          <View class="border-r border-border" style={{ flex: 1, minWidth: 0, paddingHorizontal: SPACE[8], paddingVertical: SPACE[6], gap: SPACE[2] }}>
            <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
              {t("bench.expected")}
            </Text>
            <View selectable>
              <Scroll style={{ maxHeight: 192 }}>
                <Text testID={`${props.testID}-expected`} style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
                  {(props.sample.expected ?? "").replace(/\n+$/, "") || " "}
                </Text>
              </Scroll>
            </View>
          </View>
          <View style={{ flex: 1, minWidth: 0, paddingHorizontal: SPACE[8], paddingVertical: SPACE[6], gap: SPACE[2] }}>
            <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
              {t("bench.actual")}
            </Text>
            <View selectable>
              <Scroll style={{ maxHeight: 192 }}>
                <Text testID={`${props.testID}-actual`} style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
                  {(r()?.stdout ?? "").replace(/\n+$/, "") || " "}
                </Text>
              </Scroll>
            </View>
          </View>
        </View>
      </If>
      <If when={(r()?.stderr ?? "").trim()}>
        <StderrFold text={r()?.stderr ?? ""} testID={`${props.testID}-stderr`} />
      </If>
      <View style={{ flexDirection: "row", gap: SPACE[12] }}>
        <TextAction testID={`${props.testID}-edit`} label={t("bench.editSample")} onPress={props.onEdit} />
        <TextAction testID={`${props.testID}-delete`} label={t("bench.deleteSample")} onPress={() => deleteSample(props.sample.name)} />
      </View>
    </View>
  );
}

function SampleRow(props: { sample: BenchSample; open: boolean; onToggle: () => void }) {
  const editing = signal(false);
  const result = () => caseFor(benchReport(), props.sample.name);
  const id = () => `bench-sample-${props.sample.name}`;
  const mem = () => (result() ? formatMemoryMb(result()!.peak_memory_kib) : "");
  return (
    <View testID={id()} class="border-b border-border" style={{ gap: SPACE[2] }}>
      <View
        testID={`${id()}-row`}
        onPress={props.onToggle}
        onContextMenu={(e) =>
          void DesktopMenu.popup(
            [
              { label: t("bench.editSample"), onSelect: () => editing.set(true) },
              { type: "separator" as const },
              { label: t("bench.deleteSample"), destructive: true, onSelect: () => deleteSample(props.sample.name) },
            ],
            { x: e.pagePosition.x, y: e.pagePosition.y },
          )
        }
        class={`hover:bg-muted ${FOCUS_RING}`}
        style={{ height: CONTROL.lg, paddingLeft: SPACE[12], paddingRight: SPACE[12], flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
      >
        <Text style={{ ...TYPE.body, fontWeight: props.open || editing() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular, fontVariant: ["tabular-nums"], flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {t("bench.sampleLabel", { n: sampleLabel(props.sample.name) })}
        </Text>
        <View style={{ flex: 1 }} />
        <RowMark result={result()} testID={`${id()}-mark`} />
        <If when={result() && verdictCode(result()!.verdict)}>
          <Text testID={`${id()}-verdict`} style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-destructive">
            {result() ? verdictCode(result()!.verdict) : ""}
          </Text>
        </If>
        <If when={result()}>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
            {`${result()!.cpu_time_ms}ms`}
          </Text>
        </If>
        <If when={mem()}>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
            {mem()}
          </Text>
        </If>
      </View>
      <If
        when={editing()}
        else={
          <If when={props.open}>
            <SampleBody sample={props.sample} result={result()} onEdit={() => editing.set(true)} testID={id()} />
          </If>
        }
      >
        <SampleEditor initial={props.sample} testID={`${id()}-editor`} onDone={() => editing.set(false)} />
      </If>
    </View>
  );
}

export function SampleList() {
  const samples = computed(() => benchDetail()?.samples ?? []);
  /** Rows opened or closed by hand; a failing row opens by itself after a run. */
  const opened = signal<ReadonlySet<string>>(new Set());
  const closed = signal<ReadonlySet<string>>(new Set());
  const adding = signal(false);
  const isOpen = (name: string) => {
    if (opened().has(name)) return true;
    if (closed().has(name)) return false;
    const r = caseFor(benchReport(), name);
    return Boolean(r && verdictTone(r.verdict) === "bad");
  };
  const toggle = (name: string) => {
    const now = isOpen(name);
    const o = new Set(opened());
    const c = new Set(closed());
    if (now) {
      o.delete(name);
      c.add(name);
    } else {
      c.delete(name);
      o.add(name);
    }
    opened.set(o);
    closed.set(c);
  };
  return (
    <View testID="bench-samples" style={{ gap: SPACE[2] }}>
      <Each of={samples()} key={(s) => s.name}>
        {(s) => <SampleRow sample={s()} open={isOpen(s().name)} onToggle={() => toggle(s().name)} />}
      </Each>
      <If
        when={adding()}
        else={
          <View
            testID="bench-add-sample"
            onPress={() => adding.set(true)}
            class={`hover:bg-muted ${FOCUS_RING}`}
            style={{ height: CONTROL.lg, paddingLeft: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
          >
            <Icon name="plus" size="sm" tone="muted-foreground" />
            <Text style={{ ...TYPE.body, numberOfLines: 1 }} class="text-muted-foreground">
              {t("bench.addSample")}
            </Text>
          </View>
        }
      >
        <SampleEditor testID="bench-new-sample" onDone={() => adding.set(false)} />
      </If>
    </View>
  );
}
