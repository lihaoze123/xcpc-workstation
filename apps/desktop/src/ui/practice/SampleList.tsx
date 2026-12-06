// 工作台的样例列表 (Phase 11C)：每个样例一行（编号、结果、耗时、内存），展开看输入 / 期望 /
// 实际、行级 Diff 和默认折叠的 stderr。主窗口可以就地编辑、删除、添加；小窗 (`compact`) 只读、
// 三栏改为上下排列。

import { computed, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, FOCUS_RING, IconBtn, tip } from "../kit";
import { MONO } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import {
  benchBusy,
  benchDetail,
  benchReport,
  caseFor,
  deleteSample,
  formatMemory,
  saveSample,
  verdictTone,
  type BenchSample,
  type CaseResult,
  type DiffLine,
} from "./benchStore";

export function verdictClass(v: string): { bg: string; fg: string } {
  switch (verdictTone(v)) {
    case "ok":
      return { bg: "bg-chart-2/15", fg: "text-chart-2" };
    case "warn":
      return { bg: "bg-chart-4/15", fg: "text-chart-4" };
    case "bad":
      return { bg: "bg-destructive/12", fg: "text-destructive" };
    default:
      return { bg: "bg-muted", fg: "text-secondary-foreground" };
  }
}

export function verdictLabel(v: string): string {
  return v === "NO_EXPECTED" ? t("bench.noExpected") : v;
}

/** A compact verdict pill; an empty slot of the same width before the first run. */
export function VerdictPill(props: { verdict?: string; testID?: string }) {
  return (
    <View style={{ width: 44, flexShrink: 0, alignItems: "flex-start" }}>
      <If when={props.verdict}>
        <View
          testID={props.testID}
          class={verdictClass(props.verdict ?? "").bg}
          style={{ height: 20, paddingHorizontal: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center" }} // token-exempt: compact pill height
        >
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }} class={verdictClass(props.verdict ?? "").fg}>
            {verdictLabel(props.verdict ?? "")}
          </Text>
        </View>
      </If>
    </View>
  );
}

/** A labelled monospace block (input / expected / actual / stderr). */
function CodeBlock(props: { label: string; text: string; testID?: string; tone?: "muted" | "destructive" }) {
  return (
    <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
        {props.label}
      </Text>
      <View selectable class="bg-muted" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], maxHeight: 240 }}>
        <Scroll style={{ maxHeight: 224 }}>
          <Text
            testID={props.testID}
            style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
            class={props.tone === "destructive" ? "text-destructive" : "text-foreground"}
          >
            {props.text.length > 0 ? props.text : " "}
          </Text>
        </Scroll>
      </View>
    </View>
  );
}

/** Changed lines only: expected on one line, actual under it. */
function DiffView(props: { diff: readonly DiffLine[]; testID?: string }) {
  const rows = computed(() => props.diff.filter((d) => d.kind !== "equal").slice(0, 40));
  return (
    <View testID={props.testID} style={{ gap: SPACE[4] }}>
      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
        {t("bench.diff")}
      </Text>
      <View selectable class="bg-muted" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], gap: SPACE[2] }}>
        <Each of={rows()} key={(_, i) => String(i)}>
          {(d) => (
            <View style={{ gap: SPACE[2] }}>
              <If when={d().expected != null}>
                <Text style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-chart-2">
                  {`${String(d().expected_line ?? "").padStart(3)} - ${d().expected ?? ""}`}
                </Text>
              </If>
              <If when={d().actual != null}>
                <Text style={{ fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-destructive">
                  {`${String(d().actual_line ?? "").padStart(3)} + ${d().actual ?? ""}`}
                </Text>
              </If>
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}

function lineCount(s: string): number {
  const trimmed = s.replace(/\n+$/, "");
  return trimmed ? trimmed.split("\n").length : 0;
}

/** The stderr fold: closed by default, its line count on the toggle. */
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

/** The edit form for one sample (or a new one). */
function SampleEditor(props: { initial?: BenchSample; onDone: () => void; testID: string }) {
  const input = signal(props.initial?.input ?? "");
  const expected = signal(props.initial?.expected ?? "");
  const field = (label: string, value: () => string, set: (v: string) => void, id: string, autoFocus?: boolean) => (
    <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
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
        style={{ minHeight: 96, maxHeight: 240, borderRadius: RADIUS.sm, padding: SPACE[8], fontFamily: MONO, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
      />
    </View>
  );
  const save = () => {
    if (saveSample(props.initial?.name, input(), expected())) props.onDone();
  };
  return (
    <View testID={props.testID} style={{ gap: SPACE[8], paddingLeft: SPACE[24], paddingRight: SPACE[8], paddingBottom: SPACE[8] }}>
      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        {field(t("bench.input"), input, (v) => input.set(v), `${props.testID}-input`, true)}
        {field(t("bench.expected"), expected, (v) => expected.set(v), `${props.testID}-expected`)}
      </View>
      <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
        <Btn testID={`${props.testID}-cancel`} variant="ghost" size="sm" label={t("common.cancel")} onPress={props.onDone} />
        <Btn testID={`${props.testID}-save`} variant="primary" size="sm" label={t("bench.saveSample")} disabled={!input().trim()} onPress={save} />
      </View>
    </View>
  );
}

/** What a sample shows once expanded. */
function SampleBody(props: { sample: BenchSample; result?: CaseResult; compact?: boolean; testID: string }) {
  const r = () => props.result;
  const showDiff = () => (r()?.diff.length ?? 0) > 0 && verdictTone(r()?.verdict ?? "") === "bad";
  return (
    <View style={{ gap: SPACE[8], paddingLeft: props.compact ? SPACE[8] : SPACE[24], paddingRight: SPACE[8], paddingBottom: SPACE[8] }}>
      <View style={{ flexDirection: props.compact ? "column" : "row", gap: SPACE[8] }}>
        <CodeBlock label={t("bench.input")} text={props.sample.input} testID={`${props.testID}-input`} />
        <CodeBlock label={t("bench.expected")} text={props.sample.expected ?? ""} testID={`${props.testID}-expected`} />
        <If when={r()}>
          <CodeBlock label={t("bench.actual")} text={r()?.stdout ?? ""} testID={`${props.testID}-actual`} />
        </If>
      </View>
      <If when={showDiff()}>
        <DiffView diff={r()?.diff ?? []} testID={`${props.testID}-diff`} />
      </If>
      <If when={r()?.checker_message && verdictTone(r()?.verdict ?? "") !== "ok"}>
        <Text style={{ ...TYPE.caption }} class="text-muted-foreground">
          {r()?.checker_message ?? ""}
        </Text>
      </If>
      <If when={(r()?.stderr ?? "").trim()}>
        <StderrFold text={r()?.stderr ?? ""} testID={`${props.testID}-stderr`} />
      </If>
    </View>
  );
}

/** One sample row plus its expanded body or editor. */
function SampleRow(props: { sample: BenchSample; compact?: boolean; readOnly?: boolean; open: boolean; onToggle: () => void }) {
  const editing = signal(false);
  const result = () => caseFor(benchReport(), props.sample.name);
  const id = () => `bench-sample-${props.sample.name}`;
  return (
    <View testID={id()} style={{ gap: SPACE[2] }}>
      <View
        testID={`${id()}-row`}
        onPress={props.onToggle}
        class={`group hover:bg-muted ${FOCUS_RING}`}
        style={{ height: CONTROL.lg, paddingLeft: SPACE[4], paddingRight: SPACE[4], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], ...colorTransition() }}
      >
        <Icon name={props.open || editing() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
        <Text style={{ ...TYPE.body, fontVariant: ["tabular-nums"], width: 32, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
          {props.sample.name}
        </Text>
        <VerdictPill verdict={result()?.verdict} testID={`${id()}-verdict`} />
        <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 56, flexShrink: 0, textAlign: "right", numberOfLines: 1 }} class="text-muted-foreground">
          {result() ? `${result()!.cpu_time_ms}ms` : ""}
        </Text>
        <If when={!props.compact}>
          <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 64, flexShrink: 0, textAlign: "right", numberOfLines: 1 }} class="text-muted-foreground">
            {result() ? formatMemory(result()!.peak_memory_kib) : ""}
          </Text>
        </If>
        <View style={{ flex: 1 }} />
        <If when={!props.readOnly}>
          <View class="opacity-0 group-hover:opacity-100" style={{ flexDirection: "row", gap: SPACE[2], ...colorTransition() }}>
            <IconBtn testID={`${id()}-edit`} icon="pencil" size="sm" tone="muted-foreground" tooltip={tip(t("bench.editSample"))} onPress={() => editing.set(true)} />
            <IconBtn testID={`${id()}-delete`} icon="trash" size="sm" tone="muted-foreground" tooltip={tip(t("bench.deleteSample"))} onPress={() => deleteSample(props.sample.name)} />
          </View>
        </If>
      </View>
      <If
        when={editing()}
        else={
          <If when={props.open}>
            <SampleBody sample={props.sample} result={result()} compact={props.compact} testID={id()} />
          </If>
        }
      >
        <SampleEditor initial={props.sample} testID={`${id()}-editor`} onDone={() => editing.set(false)} />
      </If>
    </View>
  );
}

export function SampleList(props: { compact?: boolean; readOnly?: boolean }) {
  const samples = computed(() => benchDetail()?.samples ?? []);
  /** Rows the user opened; failing rows open by themselves after a run. */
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
        {(s) => <SampleRow sample={s()} compact={props.compact} readOnly={props.readOnly} open={isOpen(s().name)} onToggle={() => toggle(s().name)} />}
      </Each>
      <If when={!props.readOnly}>
        <If
          when={adding()}
          else={
            <View
              testID="bench-add-sample"
              onPress={() => adding.set(true)}
              class={`hover:bg-muted ${FOCUS_RING}`}
              style={{ height: CONTROL.lg, paddingLeft: SPACE[4], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[8], opacity: benchBusy() === "stress" ? 0.6 : 1, ...colorTransition() }}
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
      </If>
    </View>
  );
}
