// 小窗的样例列表 (Phase 11C §4.4, 2026-12-07 第三轮对齐)：一行一个样例（编号靠左；耗时、✓/✗、结果缩写靠右），
// 整行点击展开 / 收起；展开只看输入 / 期望 / 实际三块纯文本（上下排列，适合窄窗；输出差异标注
// 推迟到远期），调试输出默认折叠。编辑、删除在悬停才出现的行 `⋯` 菜单，
// 末尾「+ 添加样例」原位打开上下两个输入框。

import { computed, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING } from "../kit";
import { AppMenu } from "../Menu";
import { MONO } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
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
    <View testID={props.testID} style={{ width: 16, flexShrink: 0, alignItems: "center" }}>
      <If when={tone() && tone() !== "muted"}>
        <Icon name={tone() === "ok" ? "check" : "x"} size="sm" tone={tone() === "ok" ? "chart-2" : "destructive"} />
      </If>
    </View>
  );
}

function CodeBlock(props: { label: string; text: string; testID?: string }) {
  return (
    <View style={{ gap: SPACE[4] }}>
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
        {props.label}
      </Text>
      <View selectable class="bg-muted" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], maxHeight: 200 }}>
        <Scroll style={{ maxHeight: 184 }}>
          <Text testID={props.testID} style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
            {props.text.length > 0 ? props.text : " "}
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
    <View testID={props.testID} style={{ gap: SPACE[8], paddingHorizontal: SPACE[8], paddingBottom: SPACE[8] }}>
      {field(t("bench.input"), input, (v) => input.set(v), `${props.testID}-input`, true)}
      {field(t("bench.expected"), expected, (v) => expected.set(v), `${props.testID}-expected`)}
      <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
        <Btn testID={`${props.testID}-cancel`} variant="ghost" size="sm" label={t("common.cancel")} onPress={props.onDone} />
        <Btn testID={`${props.testID}-save`} variant="primary" size="sm" label={t("bench.saveSample")} disabled={!input().trim()} onPress={save} />
      </View>
    </View>
  );
}

function SampleBody(props: { sample: BenchSample; result?: CaseResult; testID: string }) {
  const r = () => props.result;
  return (
    <View style={{ gap: SPACE[8], paddingHorizontal: SPACE[8], paddingBottom: SPACE[8] }}>
      <CodeBlock label={t("bench.input")} text={props.sample.input} testID={`${props.testID}-input`} />
      <CodeBlock label={t("bench.expected")} text={props.sample.expected ?? ""} testID={`${props.testID}-expected`} />
      <If when={r()}>
        <CodeBlock label={t("bench.actual")} text={r()?.stdout ?? ""} testID={`${props.testID}-actual`} />
      </If>
      <If when={(r()?.stderr ?? "").trim()}>
        <StderrFold text={r()?.stderr ?? ""} testID={`${props.testID}-stderr`} />
      </If>
    </View>
  );
}

function SampleRow(props: { sample: BenchSample; open: boolean; onToggle: () => void }) {
  const editing = signal(false);
  const result = () => caseFor(benchReport(), props.sample.name);
  const id = () => `bench-sample-${props.sample.name}`;
  return (
    <View testID={id()} style={{ gap: SPACE[2] }}>
      <View
        testID={`${id()}-row`}
        onPress={props.onToggle}
        class={`group hover:bg-muted ${FOCUS_RING}`}
        style={{ height: CONTROL.lg, paddingLeft: SPACE[8], paddingRight: SPACE[2], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
      >
        <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"], width: 28, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {sampleLabel(props.sample.name)}
        </Text>
        <View style={{ flex: 1 }} />
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
          {result() ? `${result()!.cpu_time_ms}ms` : ""}
        </Text>
        <RowMark result={result()} testID={`${id()}-mark`} />
        <Text testID={`${id()}-verdict`} style={{ ...TYPE.caption, minWidth: 32, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
          {result() ? verdictCode(result()!.verdict) : ""}
        </Text>
        <AppMenu
          entries={[
            { id: "edit", label: t("bench.editSample"), icon: "pencil" },
            { id: "delete", label: t("bench.deleteSample"), icon: "trash", destructive: true },
          ]}
          align="end"
          minWidth={140}
          onSelect={(sel) => {
            if (sel === "edit") editing.set(true);
            else if (sel === "delete") deleteSample(props.sample.name);
          }}
          trigger={
            <View testID={`${id()}-more`} class={`opacity-0 group-hover:opacity-100 hover:bg-accent ${FOCUS_RING}`} style={{ width: CONTROL.sm, height: CONTROL.sm, borderRadius: RADIUS.xs, alignItems: "center", justifyContent: "center", ...colorTransition() }}>
              <Icon name="ellipsis" size="sm" tone="muted-foreground" />
            </View>
          }
        />
      </View>
      <If
        when={editing()}
        else={
          <If when={props.open}>
            <SampleBody sample={props.sample} result={result()} testID={id()} />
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
