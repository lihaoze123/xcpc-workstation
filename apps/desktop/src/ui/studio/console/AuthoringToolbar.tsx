import { effect, signal, Text, untracked, View } from "nsh";
import { Input, Popover } from "nsh/base";
import { Icon } from "../../Icon";
import { t } from "../../i18n";
import { Btn, FOCUS_RING, IconBtn, tip } from "../../kit";
import { AppMenu } from "../../Menu";
import { MONO, popoverShadow } from "../../theme";
import { CONTROL, FONT_WEIGHT, RADIUS, ROW, SPACE, TYPE } from "../../tokens";
import { StatusSlot } from "../StatusSlot";
import type { ToolbarCtrl } from "./consoleState";

/**
 * The authoring panel's 38pt toolbar (authoring-ui-refactor §5.1), same height and grammar as
 * the editor's 题面 / 样例 / 题解 row: the problem's status slot on the left, 「检查 ▾」 on the
 * right. Selecting matrix headers turns the primary into 「运行选中」; running swaps it in place
 * for 「取消」; a partial run ends with the brief 「✓ 完成」 (§6.5 tier 3).
 */
export function AuthoringToolbar(props: { ctrl: ToolbarCtrl; readOnly: boolean }) {
  const running = () => props.ctrl.running();
  const selected = () => props.ctrl.selectionCount();
  const primaryLabel = () => {
    if (props.ctrl.runningExternal()) return t("build.action.externalRunning");
    return selected() > 0 ? t("build.action.runSelected", { count: selected() }) : t("build.action.check");
  };
  const W = 132;
  const stressGen = signal("");
  const stressArgs = signal("");
  const stressSols = signal<string[]>([]);
  const stressMaxIter = signal("100");
  const stressTimeout = signal("30");

  effect(() => {
    if (props.ctrl.stressPopoverOpen()) {
      const gens = props.ctrl.availableGenerators();
      if (!gens.includes(untracked(stressGen))) {
        stressGen.set(gens[0] ?? "");
      }
      const validSols = props.ctrl.nonMainSolutions();
      stressSols.set(untracked(stressSols).filter((s) => validSols.includes(s)));
    }
  });

  const toggleStressSol = (name: string) => {
    const cur = stressSols();
    if (cur.includes(name)) stressSols.set(cur.filter((s) => s !== name));
    else stressSols.set([...cur, name]);
  };

  const submitStress = () => {
    const gen = stressGen().trim();
    if (!gen || props.ctrl.nonMainSolutions().length === 0) return;
    const maxIter = Math.max(1, Math.min(100_000, Number.parseInt(stressMaxIter(), 10) || 100));
    const timeoutSecs = Math.max(1, Math.min(600, Number.parseInt(stressTimeout(), 10) || 30));
    props.ctrl.startStress({
      generator: gen,
      args: stressArgs(),
      solutions: stressSols(),
      maxIter,
      timeoutSecs,
    });
  };
  return (
    <View
      testID="authoring-toolbar"
      style={{
        height: ROW.table,
        flexShrink: 0,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderBottomWidth: 1,
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "space-between",
        gap: SPACE[8],
      }}
      class="border-border"
    >
      <StatusSlot
        testID="build-status-slot"
        width={260}
        model={props.ctrl.statusModel()}
        open={props.ctrl.statusOpen()}
        onOpenChange={(open) => props.ctrl.setStatusOpen(open)}
      />
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
        <If when={selected() > 0 && !running()}>
          <IconBtn
            testID="build-clear-selection"
            icon="x"
            size="sm"
            tone="muted-foreground"
            tooltip={tip(t("build.action.clearSelection"))}
            onPress={() => props.ctrl.clearSelection()}
          />
        </If>
        <Popover
          open={props.ctrl.stressPopoverOpen() && !running()}
          onOpenChange={(e) => props.ctrl.setStressPopoverOpen(e.open)}
          placement="bottom"
          align="end"
          offset={6}
          popupClass="bg-popover border border-border"
          popupStyle={{ width: 300, padding: SPACE[12], gap: SPACE[8], borderRadius: RADIUS.lg, boxShadow: popoverShadow() }}
          trigger={
            <View style={{ width: W, flexDirection: "row", justifyContent: "flex-end", alignItems: "center" }}>
              <If
                when={!running()}
                else={
                  <Btn
                    testID="build-cancel-btn"
                    label={t("common.cancel")}
                    icon="x"
                    variant="outline"
                    onPress={() => props.ctrl.cancelRun()}
                    style={{ width: W }}
                  />
                }
              >
                <If
                  when={!props.ctrl.quickRunDone()}
                  else={
                    <Btn
                      testID="build-quick-run-done-btn"
                      label={t("build.action.done")}
                      icon="check"
                      variant="outline"
                      onPress={() => props.ctrl.startRun("verify")}
                      style={{ width: W }}
                    />
                  }
                >
                  <View style={{ flexDirection: "row", alignItems: "center" }}>
                    <Btn
                      testID="build-verify-btn"
                      label={primaryLabel()}
                      variant="primary"
                      disabled={props.readOnly || props.ctrl.runningExternal()}
                      tooltip={selected() > 0 ? undefined : tip(t("build.action.check"), "mod+b")}
                      onPress={() => props.ctrl.startRun(selected() > 0 ? "debug" : "verify")}
                      style={{ width: W - 26, borderTopRightRadius: RADIUS.none, borderBottomRightRadius: RADIUS.none }}
                    />
                    <AppMenu
                      align="end"
                      minWidth={200}
                      entries={[
                        { id: "debug", label: t("build.action.runSelectedOnly"), icon: "play", disabled: selected() === 0 },
                        { id: "sanitize", label: t("build.action.memoryCheck"), icon: "shieldCheck" },
                        { id: "stress", label: t("build.action.stressTest"), icon: "scale", disabled: props.readOnly },
                        { separator: true, id: "sep" },
                        { id: "external", label: t("build.action.tryExternal"), icon: "folderOpen", disabled: props.ctrl.runningExternal() },
                      ]}
                      onSelect={(id) => {
                        if (id === "debug") props.ctrl.startRun("debug");
                        else if (id === "sanitize") props.ctrl.startRun("sanitize");
                        else if (id === "stress") props.ctrl.setStressPopoverOpen(true);
                        else if (id === "external") props.ctrl.pickAndRunExternal();
                      }}
                      trigger={
                        <View
                          testID="build-verify-menu-trigger"
                          class={`bg-primary hover:bg-sidebar-primary border-l border-primary-foreground/20 ${FOCUS_RING}`}
                          style={{
                            width: 26,
                            height: CONTROL.md,
                            borderTopRightRadius: RADIUS.sm,
                            borderBottomRightRadius: RADIUS.sm,
                            alignItems: "center",
                            justifyContent: "center",
                            opacity: props.readOnly ? 0.5 : 1,
                          }}
                        >
                          <Icon name="chevronDown" size="sm" tone="primary-foreground" />
                        </View>
                      }
                    />
                  </View>
                </If>
              </If>
            </View>
          }
        >
          <View testID="build-stress-popover" style={{ gap: SPACE[8] }}>
            <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("build.stress.title")}
            </Text>
            <View style={{ gap: SPACE[4] }}>
              <Text style={TYPE.caption} class="text-secondary-foreground">
                {t("build.stress.generator")}
              </Text>
              <If
                when={props.ctrl.availableGenerators().length > 0}
                else={
                  <Text style={TYPE.caption} class="text-muted-foreground">
                    {t("build.stress.noGenerators")}
                  </Text>
                }
              >
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                  <Each of={props.ctrl.availableGenerators()} key={(g) => g}>
                    {(g) => (
                      <View
                        testID={`stress-gen-${g()}`}
                        onPress={() => stressGen.set(g())}
                        class={`${stressGen() === g() ? "bg-accent border border-border" : "bg-muted hover:bg-accent/60"} ${FOCUS_RING}`}
                        style={{ height: CONTROL.sm, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, justifyContent: "center" }}
                      >
                        <Text style={{ ...TYPE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                          {g()}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </If>
            </View>
            <View style={{ gap: SPACE[4] }}>
              <Text style={TYPE.caption} class="text-secondary-foreground">
                {t("build.stress.args")}
              </Text>
              <Input
                testID="stress-args-input"
                value={stressArgs()}
                placeholder={t("build.stress.argsPlaceholder")}
                onChange={(e) => stressArgs.set(e.value)}
                onSubmit={submitStress}
                class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontFamily: MONO }}
              />
            </View>
            <View style={{ gap: SPACE[4] }}>
              <Text style={TYPE.caption} class="text-secondary-foreground">
                {t("build.stress.solutions")}
              </Text>
              <If
                when={props.ctrl.nonMainSolutions().length > 0}
                else={
                  <Text style={TYPE.caption} class="text-muted-foreground">
                    {t("build.stress.noTargetSolutions")}
                  </Text>
                }
              >
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[4] }}>
                  <View
                    testID="stress-sol-all"
                    onPress={() => stressSols.set([])}
                    class={`${stressSols().length === 0 ? "bg-accent border border-border" : "bg-muted hover:bg-accent/60"} ${FOCUS_RING}`}
                    style={{ height: CONTROL.sm, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, justifyContent: "center" }}
                  >
                    <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                      {t("build.stress.allNonMain")}
                    </Text>
                  </View>
                  <Each of={props.ctrl.nonMainSolutions()} key={(s) => s}>
                    {(s) => (
                      <View
                        testID={`stress-sol-${s()}`}
                        onPress={() => toggleStressSol(s())}
                        class={`${stressSols().includes(s()) ? "bg-accent border border-border" : "bg-muted hover:bg-accent/60"} ${FOCUS_RING}`}
                        style={{ height: CONTROL.sm, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, justifyContent: "center" }}
                      >
                        <Text style={{ ...TYPE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                          {s()}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </If>
            </View>
            <View style={{ flexDirection: "row", gap: SPACE[8] }}>
              <View style={{ flex: 1, gap: SPACE[4] }}>
                <Text style={TYPE.caption} class="text-secondary-foreground">
                  {t("build.stress.maxIter")}
                </Text>
                <Input
                  testID="stress-max-iter-input"
                  value={stressMaxIter()}
                  onChange={(e) => stressMaxIter.set(e.value)}
                  onSubmit={submitStress}
                  class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                  style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontVariant: ["tabular-nums"] }}
                />
              </View>
              <View style={{ flex: 1, gap: SPACE[4] }}>
                <Text style={TYPE.caption} class="text-secondary-foreground">
                  {t("build.stress.timeout")}
                </Text>
                <Input
                  testID="stress-timeout-input"
                  value={stressTimeout()}
                  onChange={(e) => stressTimeout.set(e.value)}
                  onSubmit={submitStress}
                  class="bg-muted border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                  style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], ...TYPE.caption, fontVariant: ["tabular-nums"] }}
                />
              </View>
            </View>
            <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
              <Btn
                testID="build-stress-start-btn"
                variant="outline"
                icon="play"
                label={t("build.stress.start")}
                disabled={!stressGen().trim() || props.ctrl.nonMainSolutions().length === 0}
                onPress={submitStress}
              />
            </View>
          </View>
        </Popover>
      </View>
    </View>
  );
}
