// 训练 → 做题 → 本地 (Phase 11C, 2026-12-06 对齐)：做题根目录下的一题一目录，按第一级目录分组
// （cf / atc / luogu / vp …）。顶部是 Competitive Companion 接收开关和监听状态；点一行进入工作台。

import { computed, effect, Scroll, signal, Text, View } from "nsh";
import { Switch } from "nsh/base";
import { t } from "../i18n";
import { Btn, FOCUS_RING, TruncText } from "../kit";
import { EmptyState, FilterEmpty } from "../layout";
import { preview } from "../store";
import { colorTransition, CONTROL, FONT_WEIGHT, RADIUS, ROW, SPACE, TOOLBAR, TYPE } from "../tokens";
import { isEn } from "../training/locale";
import { platformDisplayName, practiceMatches, type PracticeStatus } from "../training/types";
import { parseRes, type LocalPracticeEntry } from "./benchStore";
import {
  companionStatus,
  practiceLocalRevision,
  practiceSettings,
  setCompanionEnabled,
  SWITCH_THUMB,
  SWITCH_TRACK,
} from "./companionStore";

interface LocalList {
  root?: string | null;
  problems: LocalPracticeEntry[];
}

/** The receiver's switch and what it listens on. */
export function CompanionBar(props: { readOnly: boolean }) {
  const enabled = () => Boolean(practiceSettings()?.config.companion_enabled);
  const status = () => companionStatus();
  const stateText = () => {
    if (!enabled()) return t("companion.off");
    const ok = status().ports.filter((p) => p.ok).map((p) => p.port);
    const bad = status().ports.filter((p) => !p.ok);
    if (ok.length === 0) return bad[0]?.error ?? t("companion.notListening");
    return t("companion.listening", { ports: ok.join(", ") });
  };
  const bad = () => enabled() && status().ports.some((p) => !p.ok);
  return (
    <View testID="companion-bar" style={{ minHeight: CONTROL.lg, flexDirection: "row", alignItems: "center", gap: SPACE[12], paddingHorizontal: SPACE[8] }}>
      <Switch
        testID="companion-switch"
        checked={enabled()}
        disabled={props.readOnly}
        onChange={(e) => setCompanionEnabled(e.checked)}
        trackClass={SWITCH_TRACK}
        thumbClass={SWITCH_THUMB}
      />
      <Text style={{ ...TYPE.body, flexShrink: 0, numberOfLines: 1 }} class="text-foreground">
        {t("companion.title")}
      </Text>
      <TruncText testID="companion-state" style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class={bad() ? "text-destructive" : "text-muted-foreground"}>
        {stateText()}
      </TruncText>
    </View>
  );
}

function LocalRow(props: { e: LocalPracticeEntry; status?: PracticeStatus; onOpen: (dir: string) => void }) {
  const label = () => {
    const rest = props.e.rel_path.split("/").slice(1).join("/");
    return rest || props.e.rel_path;
  };
  const done = () => props.status === "ac" || props.status === "upsolved";
  return (
    <View
      testID={`local-row-${props.e.rel_path}`}
      onPress={() => props.onOpen(props.e.dir)}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{ height: ROW.list, paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[12], cursor: "pointer", ...colorTransition() }}
    >
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 120, flexShrink: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
        {label()}
      </Text>
      <TruncText style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class={done() ? "text-muted-foreground" : "text-foreground"}>
        {props.e.meta.title}
      </TruncText>
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], width: 72, flexShrink: 0, textAlign: "right", numberOfLines: 1 }} class="text-muted-foreground">
        {t("practice.local.samples", { count: props.e.sample_count })}
      </Text>
      <View style={{ width: 64, flexShrink: 0, alignItems: "flex-end" }}>
        <If when={done()}>
          <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-chart-2">
            {t(`training.practice.status.${props.status as "ac" | "upsolved"}`)}
          </Text>
        </If>
      </View>
    </View>
  );
}

export function LocalTab(props: {
  query: string;
  readOnly: boolean;
  statusOf: (logKey: string) => PracticeStatus | undefined;
  onOpen: (dir: string) => void;
  onClearQuery: () => void;
}) {
  const list = signal<LocalList | undefined>(undefined);
  effect(() => {
    practiceLocalRevision();
    const res = parseRes<LocalList>(preview.practiceLocalList());
    list.set(res.ok ? res.data : { problems: [] });
  });
  const matches = (e: LocalPracticeEntry) => practiceMatches(props.query, e.meta.title, e.rel_path, e.meta.problem_key);
  const groups = computed(() => {
    const map = new Map<string, LocalPracticeEntry[]>();
    for (const e of list()?.problems ?? []) {
      if (!matches(e)) continue;
      const arr = map.get(e.group) ?? [];
      arr.push(e);
      map.set(e.group, arr);
    }
    return [...map.entries()].map(([group, items]) => ({ group, items }));
  });
  const groupTitle = (g: { group: string; items: LocalPracticeEntry[] }) => {
    const platform = g.items[0]?.meta.platform;
    if (g.group === "vp") return t("practice.local.vp");
    return platform && platform !== "custom" ? platformDisplayName(platform, isEn()) : g.group;
  };
  const empty = () => (list()?.problems.length ?? 0) === 0;

  return (
    <View testID="practice-local" style={{ flex: 1, minHeight: 0 }}>
      <If
        when={!empty()}
        else={
          <EmptyState
            testID="practice-local-empty"
            inset={TOOLBAR}
            icon="folder"
            title={t("practice.local.emptyTitle")}
            hint={t("practice.local.emptyHint")}
            action={
              <If when={!practiceSettings()?.config.companion_enabled}>
                <Btn testID="practice-local-enable" variant="primary" label={t("companion.enable")} disabled={props.readOnly} onPress={() => setCompanionEnabled(true)} />
              </If>
            }
          />
        }
      >
        <Scroll smoothWheel testID="practice-local-scroll" style={{ flex: 1, minHeight: 0 }} contentStyle={{ alignItems: "center", padding: SPACE[20], paddingTop: SPACE[12], paddingBottom: SPACE[48] }}>
          <View style={{ width: "100%", maxWidth: 1120, gap: SPACE[16] }}>
            <CompanionBar readOnly={props.readOnly} />
            <If when={groups().length === 0}>
              <FilterEmpty message={t("training.practice.noMatches")} onClear={props.onClearQuery} />
            </If>
            <Each of={groups()} key={(g) => g.group}>
              {(g) => (
                <View testID={`local-group-${g().group}`} style={{ gap: SPACE[2] }}>
                  <View style={{ height: CONTROL.lg, paddingLeft: SPACE[8], flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                    <Text style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }} class="text-foreground">
                      {groupTitle(g())}
                    </Text>
                    <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }} class="text-muted-foreground">
                      {String(g().items.length)}
                    </Text>
                  </View>
                  <Each of={g().items} key={(e) => e.rel_path}>
                    {(e) => <LocalRow e={e()} status={props.statusOf(e().log_key)} onOpen={props.onOpen} />}
                  </Each>
                </View>
              )}
            </Each>
          </View>
        </Scroll>
      </If>
    </View>
  );
}
