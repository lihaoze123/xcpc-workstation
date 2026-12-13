// 3-step skippable competitor onboarding checklist embedded in Training Overview blank state
// (Phase 13 Batch 3, spec §3.2):
//   Step 1: Recommended extensions pack + OJ accounts
//   Step 2: External editor preset + Browser capture (Competitive Companion)
//   Step 3: Compiler check + Open first problem

import { cleanup, Clipboard, computed, effect, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { Preview, type JsonReportResultJs, type PluginSummaryJs, type ToolchainStatusJs } from "xcpc-workstation/native";
import {
  batchInstallingPack,
  catalogItems,
  COMPETITOR_RECOMMENDED_IDS,
  deferTrustToast,
  ensureCatalog,
  installRecommendedPack,
  installedPlugins,
  loadingCatalog,
  recommendedPackRows,
  trustInstalledPluginsBatch,
} from "../extensionCatalog";
import { getMoreRowAction } from "../GetMoreModal";
import { t, type MessageKey } from "../i18n";
import { Icon } from "../Icon";
import { Btn, createTransientFlag, FOCUS_RING, IconBtn, Segmented, tip } from "../kit";
import { isPendingTrust, OjAccountsCard, type ExtendedPluginSummary } from "../OjAccountsCard";
import { PluginTrustModal } from "../PluginTrustModal";
import { parseRes } from "../practice/benchStore";
import {
  companionStatus,
  loadPracticeSettings,
  practiceSettings,
  savePracticeConfig,
  setCompanionEnabled,
  SWITCH_THUMB,
  SWITCH_TRACK,
  type PracticeConfig,
} from "../practice/companionStore";
import { openProblem } from "../practice/miniWindow";
import { info, preview, toolchainState } from "../store";
import { MONO } from "../theme";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import {
  COMPANION_EXTENSION_URL,
  COMPETITOR_ONBOARDING_STEPS,
  compilerInstallCommandForOs,
  completeCompetitorOnboarding,
  nextOnboardingStep,
  prevOnboardingStep,
  type OnboardingStep,
} from "./competitorOnboardingState";
import type { NewProblemResult } from "./NewProblemModal";
import type { OnboardingOjSource } from "./OnboardingEmptyState";

const EDITOR_PRESETS = ["vscode", "cursor", "nvim", "clion", "custom"] as const;
const INPUT_CLASS =
  "bg-card border border-border text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors";

const PACK_FALLBACK_KEYS: Record<string, MessageKey> = {
  luogu: "onboarding.pack.luogu",
  nowcoder: "onboarding.pack.nowcoder",
  qoj: "onboarding.pack.qoj",
  "rankland-index": "onboarding.pack.rankland",
  "oi-wiki": "onboarding.pack.oiWiki",
  "graph-editor": "onboarding.pack.graphEditor",
};

export interface CompetitorOnboardingProps {
  sources: readonly OnboardingOjSource[];
  onAccountConfigured: () => void;
  onFirstProblemOpened?: (made: NewProblemResult) => void;
  onFinish?: () => void;
  /** Optional test seams. */
  initialStep?: OnboardingStep;
  onStepChange?: (step: OnboardingStep) => void;
  verifyPlugin?: (
    pluginId: string,
    handle: string,
  ) => Promise<{
    ok: boolean;
    message?: string | null;
    handle?: string | null;
    displayName?: string | null;
    uid?: string | null;
    error?: string | null;
  }>;
  setSyncHandle?: (pluginId: string, handle: string) => { ok: boolean; error?: string | null };
  checkToolchain?: () => Promise<ToolchainStatusJs>;
  envSetup?: (targetDir: string | null, editor: string | null) => Promise<JsonReportResultJs>;
  practiceNew?: (input: string) => { ok: boolean; reportJson?: string | null; error?: string | null; code?: string | null };
  openPracticeWindow?: (dir: string) => void;
  osOverride?: string;
}

export function CompetitorOnboarding(props: CompetitorOnboardingProps) {
  const step = signal<OnboardingStep>(props.initialStep ?? 1);
  const pendingBatchTrust = signal<readonly ExtendedPluginSummary[] | undefined>(undefined);

  const goStep = (next: OnboardingStep) => {
    step.set(next);
    props.onStepChange?.(next);
  };

  const skipAll = () => {
    completeCompetitorOnboarding();
    props.onFinish?.();
  };

  // Step 1: recommended pack status & catalog loading
  ensureCatalog();
  const packRows = computed(() => recommendedPackRows(catalogItems(), installedPlugins()));
  const installedById = computed(() => new Map(installedPlugins().map((p) => [p.id, p])));
  const allPackInstalled = computed(() =>
    COMPETITOR_RECOMMENDED_IDS.every((id) => {
      const inst = installedById().get(id);
      return Boolean(inst && inst.enabled && !isPendingTrust(inst));
    }),
  );
  const packDisplayItems = computed(() => {
    const byId = new Map(packRows().map((r) => [r.id, r]));
    return COMPETITOR_RECOMMENDED_IDS.map((id) => {
      const row = byId.get(id);
      const inst = installedById().get(id);
      const fallbackKey = PACK_FALLBACK_KEYS[id];
      const label = inst?.name || row?.name || (fallbackKey ? t(fallbackKey) : id);
      const ready = Boolean(inst && inst.enabled && !isPendingTrust(inst));
      return { id, label, ready };
    });
  });

  const runInstallPack = async () => {
    const targets = packRows().filter((r) => getMoreRowAction(r) !== "installed");
    if (targets.length === 0) return;
    const res = await installRecommendedPack(targets);
    if (res.pendingTrust.length > 0) {
      pendingBatchTrust.set(res.pendingTrust);
    }
  };

  // Step 2: external editor & browser capture
  if (!practiceSettings()) loadPracticeSettings();
  const cfg = () => practiceSettings()?.config;
  const savePractice = (patch: Partial<PracticeConfig>) => {
    const cur = cfg();
    if (!cur) return;
    const err = savePracticeConfig({ ...cur, ...patch });
    if (err) showToast({ tone: "issues", text: err });
  };
  const editorCommandDraft = signal(cfg()?.editor_command ?? "");
  effect(() => {
    const saved = cfg()?.editor_command ?? "";
    if (saved !== editorCommandDraft()) {
      editorCommandDraft.set(saved);
    }
  });
  const commitEditorCommand = () => {
    const trimmed = editorCommandDraft().trim();
    if (trimmed !== (cfg()?.editor_command ?? "")) {
      savePractice({ editor_command: trimmed });
    }
  };
  const editorItems = computed(() =>
    EDITOR_PRESETS.map((preset) => ({
      value: preset,
      label: t(`settings.practice.editor.${preset}` as MessageKey),
      testID: `onboarding-editor-${preset}`,
    })),
  );
  const activeEditorPreset = () => {
    const raw = cfg()?.editor_preset ?? "vscode";
    return (EDITOR_PRESETS as readonly string[]).includes(raw) ? raw : "vscode";
  };
  const companionEnabled = () => Boolean(cfg()?.companion_enabled);
  const companionPortErrors = () =>
    companionEnabled() ? companionStatus().ports.filter((p) => !p.ok) : [];

  // Step 3: compiler check + env setup + first problem
  const tcStatus = signal<ToolchainStatusJs | undefined>(toolchainState());
  const tcChecking = signal(false);
  const tcShowSpinner = signal(false);
  const cmdCopied = createTransientFlag(1200);
  const envSetupDone = createTransientFlag(1800);
  const envSetupBusy = signal(false);
  const firstProblemInput = signal("");
  const firstProblemError = signal("");

  let alive = true;
  let spinnerTimer: ReturnType<typeof setTimeout> | undefined;
  cleanup(() => {
    alive = false;
    if (spinnerTimer !== undefined) clearTimeout(spinnerTimer);
  });

  const runCompilerCheck = async () => {
    if (tcChecking()) return;
    tcChecking.set(true);
    tcShowSpinner.set(false);
    if (spinnerTimer !== undefined) clearTimeout(spinnerTimer);
    spinnerTimer = setTimeout(() => {
      if (alive && tcChecking()) tcShowSpinner.set(true);
    }, 150);
    try {
      const next = props.checkToolchain
        ? await props.checkToolchain()
        : typeof preview.toolchainStatusAsync === "function"
          ? await preview.toolchainStatusAsync()
          : preview.toolchainStatus();
      if (!alive) return;
      tcStatus.set(next);
      toolchainState.set(next);
    } catch {
      // Ignore in headless tests without native toolchain bridge.
    } finally {
      if (spinnerTimer !== undefined) {
        clearTimeout(spinnerTimer);
        spinnerTimer = undefined;
      }
      if (alive) {
        tcChecking.set(false);
        tcShowSpinner.set(false);
      }
    }
  };

  let step3CheckedOnce = false;
  effect(() => {
    if (step() === 3 && !step3CheckedOnce) {
      step3CheckedOnce = true;
      void runCompilerCheck();
    }
  });

  const detectedOs = () => {
    if (props.osOverride) return props.osOverride;
    try {
      return Preview.aboutInfo().os;
    } catch {
      return "linux";
    }
  };
  const installCmd = computed(() => compilerInstallCommandForOs(detectedOs()));

  const copyInstallCommand = () => {
    void Clipboard.writeText(installCmd());
    cmdCopied.trigger();
  };

  const runEnvSetup = async () => {
    const targetDir = (practiceSettings()?.root ?? info().root).trim() || null;
    if (envSetupBusy() || !targetDir) return;
    envSetupBusy.set(true);
    try {
      const res = props.envSetup
        ? await props.envSetup(targetDir, "all")
        : await preview.envSetupAsync(targetDir, "all");
      if (!alive) return;
      if (res.ok) {
        envSetupDone.trigger();
      } else {
        showToast({ tone: "issues", text: res.error || t("onboarding.step3.envSetupFailed") });
      }
    } catch (err) {
      if (alive) {
        showToast({ tone: "issues", text: err instanceof Error ? err.message : String(err) });
      }
    } finally {
      if (alive) envSetupBusy.set(false);
    }
  };

  const openFirstProblem = () => {
    const raw = firstProblemInput().trim();
    if (!raw) return;
    firstProblemError.set("");
    const call = props.practiceNew ?? ((v: string) => preview.practiceNew(v));
    const res = parseRes<NewProblemResult>(call(raw));
    if (!res.ok) {
      firstProblemError.set(res.error);
      return;
    }
    completeCompetitorOnboarding();
    if (props.openPracticeWindow) {
      props.openPracticeWindow(res.data.dir);
    } else {
      openProblem(res.data.dir);
    }
    props.onFirstProblemOpened?.(res.data);
    props.onFinish?.();
  };

  const stepTitleKey = (s: OnboardingStep): MessageKey =>
    s === 1
      ? "onboarding.step1.tab"
      : s === 2
        ? "onboarding.step2.tab"
        : "onboarding.step3.tab";

  return (
    <>
      <View
        testID="competitor-onboarding"
        style={{
          maxWidth: 640,
          width: "100%",
          alignSelf: "center",
          gap: SPACE[24],
        }}
      >
        {/* Top progress row: 3 lightweight step indicators + right-aligned ghost Skip */}
        <View
          testID="onboarding-progress-row"
          style={{
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "space-between",
            gap: SPACE[12],
          }}
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[16], flexWrap: "wrap", flex: 1, minWidth: 0 }}>
            <Each of={[...COMPETITOR_ONBOARDING_STEPS]} key={(s) => String(s)}>
              {(s) => {
                const isCurrent = () => step() === s();
                const isCompleted = () => step() > s();
                return (
                  <View
                    testID={`onboarding-step-indicator-${s()}`}
                    onPress={() => goStep(s())}
                    class={`hover:bg-muted ${FOCUS_RING}`}
                    style={{
                      height: CONTROL.md,
                      paddingHorizontal: SPACE[8],
                      marginLeft: s() === 1 ? -SPACE[8] : SPACE[0],
                      borderRadius: RADIUS.sm,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[6],
                      ...colorTransition(),
                    }}
                  >
                    <If
                      when={isCompleted()}
                      else={
                        <Text
                          style={{
                            ...TYPE.caption,
                            fontWeight: isCurrent() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                            fontVariant: ["tabular-nums"],
                            numberOfLines: 1,
                          }}
                          class={isCurrent() ? "text-foreground" : "text-muted-foreground"}
                        >
                          {String(s())}
                        </Text>
                      }
                    >
                      <Icon name="check" size="sm" tone="chart-2" />
                    </If>
                    <Text
                      style={{
                        ...TYPE.caption,
                        fontWeight: isCurrent() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class={isCurrent() ? "text-foreground" : isCompleted() ? "text-secondary-foreground" : "text-muted-foreground"}
                    >
                      {t(stepTitleKey(s()))}
                    </Text>
                  </View>
                );
              }}
            </Each>
          </View>

          <Btn
            testID="onboarding-skip-btn"
            variant="ghost"
            size="sm"
            label={t("onboarding.skip")}
            onPress={skipAll}
          />
        </View>

        {/* Step 1: Recommended Extensions + OJ Accounts */}
        <If when={step() === 1}>
          <View testID="onboarding-step-1" style={{ gap: SPACE[24] }}>
            {/* Compact recommended extensions row */}
            <View style={{ gap: SPACE[12] }}>
              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
                <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                  <Text
                    style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                    class="text-foreground"
                  >
                    {t("onboarding.step1.packTitle")}
                  </Text>
                  <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                    {t("onboarding.step1.packDesc")}
                  </Text>
                </View>

                <If
                  when={!allPackInstalled()}
                  else={
                    <View
                      testID="onboarding-pack-installed"
                      style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}
                    >
                      <Icon name="check" size="sm" tone="chart-2" />
                      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground">
                        {t("onboarding.packInstalled")}
                      </Text>
                    </View>
                  }
                >
                  <Btn
                    testID="onboarding-install-pack-btn"
                    variant="outline"
                    size="md"
                    icon="download"
                    disabled={batchInstallingPack() || loadingCatalog() || packRows().length === 0}
                    label={batchInstallingPack() ? t("onboarding.installingPack") : t("onboarding.installPack")}
                    onPress={() => void runInstallPack()}
                  />
                </If>
              </View>

              <View
                testID="onboarding-pack-items"
                style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}
              >
                <Each of={packDisplayItems()} key={(item) => item.id}>
                  {(item) => (
                    <View
                      class="bg-muted"
                      style={{
                        height: CONTROL.sm,
                        paddingHorizontal: SPACE[8],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                      }}
                    >
                      <If when={item().ready}>
                        <Icon name="check" size="sm" tone="chart-2" />
                      </If>
                      <Text
                        style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class={item().ready ? "text-foreground" : "text-secondary-foreground"}
                      >
                        {item().label}
                      </Text>
                    </View>
                  )}
                </Each>
              </View>
            </View>

            {/* OJ Accounts Card (reused directly) */}
            <View style={{ gap: SPACE[12] }}>
              <View style={{ gap: SPACE[2] }}>
                <Text
                  style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                  class="text-foreground"
                >
                  {t("onboarding.step1.accountsTitle")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("onboarding.step1.accountsDesc")}
                </Text>
              </View>

              <OjAccountsCard
                mode="onboarding"
                sourcesOverride={props.sources.length > 0 ? props.sources : undefined}
                onAccountConfigured={props.onAccountConfigured}
                verifyPlugin={props.verifyPlugin}
                setSyncHandle={props.setSyncHandle}
              />
            </View>

            {/* Bottom bar */}
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", paddingTop: SPACE[8] }}>
              <Btn
                testID="onboarding-next-btn"
                variant="primary"
                size="lg"
                label={t("onboarding.next")}
                onPress={() => goStep(nextOnboardingStep(1))}
              />
            </View>
          </View>
        </If>

        {/* Step 2: External Editor & Browser Capture */}
        <If when={step() === 2}>
          <View testID="onboarding-step-2" style={{ gap: SPACE[24] }}>
            {/* External editor selector */}
            <View style={{ gap: SPACE[12] }}>
              <View style={{ gap: SPACE[2] }}>
                <Text
                  style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                  class="text-foreground"
                >
                  {t("onboarding.step2.editorTitle")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("onboarding.step2.editorDesc")}
                </Text>
              </View>

              <Segmented
                items={editorItems()}
                value={activeEditorPreset()}
                onChange={(preset) => savePractice({ editor_preset: preset })}
                size="md"
                fullWidth
              />

              <If when={activeEditorPreset() === "custom"}>
                <Input
                  testID="onboarding-editor-command"
                  value={editorCommandDraft()}
                  placeholder="zed {dir} {file}"
                  autoCapitalize="none"
                  autoCorrect={false}
                  onChange={(e) => editorCommandDraft.set(e.value)}
                  onSubmit={commitEditorCommand}
                  onBlur={commitEditorCommand}
                  class={INPUT_CLASS}
                  style={{
                    height: CONTROL.lg,
                    borderRadius: RADIUS.sm,
                    paddingHorizontal: SPACE[12],
                    fontSize: FONT_SIZE.caption,
                    fontFamily: MONO,
                  }}
                />
              </If>
            </View>

            {/* Browser capture toggle */}
            <View style={{ gap: SPACE[12] }}>
              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[16] }}>
                <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                  <Text
                    style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                    class="text-foreground"
                  >
                    {t("onboarding.step2.companionTitle")}
                  </Text>
                  <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                    {t("onboarding.step2.companionDesc")}
                  </Text>
                </View>

                <Switch
                  testID="onboarding-companion-switch"
                  checked={companionEnabled()}
                  onChange={(e) => setCompanionEnabled(e.checked)}
                  class={SWITCH_TRACK}
                  thumbClass={SWITCH_THUMB}
                />
              </View>

              <If when={companionEnabled()}>
                <View
                  testID="onboarding-companion-status"
                  class="bg-muted"
                  style={{
                    borderRadius: RADIUS.sm,
                    paddingHorizontal: SPACE[12],
                    paddingVertical: SPACE[12],
                    flexDirection: "row",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: SPACE[12],
                    flexWrap: "wrap",
                  }}
                >
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flex: 1, minWidth: 0 }}>
                    <If
                      when={companionPortErrors().length === 0}
                      else={
                        <Text
                          testID="onboarding-companion-error"
                          style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                          class="text-destructive"
                        >
                          {t("onboarding.step2.portConflict", {
                            ports: companionPortErrors()
                              .map((p) => String(p.port))
                              .join(", "),
                          })}
                        </Text>
                      }
                    >
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                        <Icon name="check" size="sm" tone="chart-2" />
                        <Text
                          testID="onboarding-companion-listening"
                          style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1 }}
                          class="text-chart-2"
                        >
                          {t("onboarding.step2.listening")}
                        </Text>
                        <Text
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                          class="text-secondary-foreground"
                        >
                          {"127.0.0.1:10043"}
                        </Text>
                      </View>
                    </If>
                  </View>

                  <View
                    testID="onboarding-companion-ext-link"
                    onPress={() => Preview.openExternalUrl(COMPANION_EXTENSION_URL)}
                    class={`hover:bg-accent ${FOCUS_RING}`}
                    style={{
                      height: CONTROL.sm,
                      paddingHorizontal: SPACE[8],
                      borderRadius: RADIUS.sm,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[6],
                      ...colorTransition(),
                    }}
                  >
                    <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                      {t("onboarding.step2.installExtension")}
                    </Text>
                    <Icon name="externalLink" size="sm" tone="secondary-foreground" />
                  </View>
                </View>
              </If>
            </View>

            {/* Bottom bar */}
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingTop: SPACE[8] }}>
              <Btn
                testID="onboarding-prev-btn"
                variant="ghost"
                size="lg"
                label={t("onboarding.prev")}
                onPress={() => goStep(prevOnboardingStep(2))}
              />
              <Btn
                testID="onboarding-next-btn"
                variant="primary"
                size="lg"
                label={t("onboarding.next")}
                onPress={() => goStep(nextOnboardingStep(2))}
              />
            </View>
          </View>
        </If>

        {/* Step 3: Compiler Check & Open First Problem */}
        <If when={step() === 3}>
          <View testID="onboarding-step-3" style={{ gap: SPACE[24] }}>
            {/* Compiler status block */}
            <View style={{ gap: SPACE[12] }}>
              <Text
                style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                class="text-foreground"
              >
                {t("onboarding.step3.compilerTitle")}
              </Text>

              <If
                when={Boolean(tcStatus()?.active)}
                else={
                  <If
                    when={tcShowSpinner()}
                    else={
                      <If
                        when={tcStatus() !== undefined}
                        else={
                          <View style={{ minHeight: CONTROL.lg, justifyContent: "center" }}>
                            <Text style={{ ...TYPE.caption }} class="text-muted-foreground">
                              {t("onboarding.step3.checking")}
                            </Text>
                          </View>
                        }
                      >
                        <View
                          testID="onboarding-compiler-missing"
                          class="bg-muted"
                          style={{
                            borderRadius: RADIUS.sm,
                            padding: SPACE[12],
                            gap: SPACE[12],
                          }}
                        >
                          <Text style={{ ...TYPE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-foreground">
                            {t("onboarding.step3.compilerMissing")}
                          </Text>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                            <View
                              class="bg-card border border-border"
                              style={{
                                flex: 1,
                                minWidth: 0,
                                height: CONTROL.md,
                                borderRadius: RADIUS.sm,
                                paddingHorizontal: SPACE[8],
                                justifyContent: "center",
                              }}
                            >
                              <Text
                                testID="onboarding-install-cmd-text"
                                style={{
                                  ...TYPE.caption,
                                  fontFamily: MONO,
                                  numberOfLines: 1,
                                  textOverflow: "ellipsis",
                                }}
                                class="text-foreground"
                              >
                                {installCmd()}
                              </Text>
                            </View>
                            <IconBtn
                              testID="onboarding-copy-install-cmd"
                              icon={cmdCopied.active() ? "check" : "copy"}
                              size="sm"
                              tone={cmdCopied.active() ? "chart-2" : "muted-foreground"}
                              tooltip={tip(cmdCopied.active() ? t("common.copied") : t("common.copy"))}
                              onPress={copyInstallCommand}
                            />
                            <Btn
                              testID="onboarding-redetect-compiler-btn"
                              variant="outline"
                              size="sm"
                              icon="refreshCw"
                              disabled={tcChecking()}
                              label={t("settings.toolchain.redetect")}
                              onPress={() => void runCompilerCheck()}
                            />
                          </View>
                        </View>
                      </If>
                    }
                  >
                    <View style={{ minHeight: CONTROL.lg, justifyContent: "center" }}>
                      <Text style={{ ...TYPE.caption }} class="text-muted-foreground">
                        {t("onboarding.step3.checking")}
                      </Text>
                    </View>
                  </If>
                }
              >
                <View
                  testID="onboarding-compiler-ready"
                  class="bg-muted"
                  style={{
                    borderRadius: RADIUS.sm,
                    paddingHorizontal: SPACE[12],
                    paddingVertical: SPACE[12],
                    flexDirection: "row",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: SPACE[12],
                  }}
                >
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flex: 1, minWidth: 0 }}>
                    <Icon name="check" size="sm" tone="chart-2" />
                    <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                      <Text
                        testID="onboarding-compiler-name"
                        style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-foreground"
                      >
                        {tcStatus()!.active!.name}
                      </Text>
                      <Text
                        style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-secondary-foreground"
                      >
                        {tcStatus()!.active!.version}
                      </Text>
                    </View>
                  </View>

                  <Btn
                    testID="onboarding-env-setup-btn"
                    variant="outline"
                    size="sm"
                    icon={envSetupDone.active() ? "check" : "wrench"}
                    disabled={envSetupBusy()}
                    label={envSetupDone.active() ? t("onboarding.step3.envSetupDone") : t("onboarding.step3.envSetup")}
                    onPress={() => void runEnvSetup()}
                  />
                </View>
              </If>
            </View>

            {/* Open first problem */}
            <View style={{ gap: SPACE[12] }}>
              <View style={{ gap: SPACE[2] }}>
                <Text
                  style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                  class="text-foreground"
                >
                  {t("onboarding.step3.firstProblemTitle")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("onboarding.step3.firstProblemDesc")}
                </Text>
              </View>

              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <Input
                  testID="onboarding-first-problem-input"
                  value={firstProblemInput()}
                  placeholder={t("training.practice.newPlaceholder")}
                  autoCapitalize="none"
                  autoCorrect={false}
                  onChange={(e) => {
                    firstProblemInput.set(e.value);
                    if (firstProblemError()) firstProblemError.set("");
                  }}
                  onSubmit={openFirstProblem}
                  class={INPUT_CLASS}
                  style={{
                    flex: 1,
                    height: CONTROL.lg,
                    borderRadius: RADIUS.sm,
                    paddingHorizontal: SPACE[12],
                    fontSize: FONT_SIZE.caption,
                  }}
                />
                <Btn
                  testID="onboarding-open-first-btn"
                  variant="primary"
                  size="lg"
                  icon="play"
                  disabled={!firstProblemInput().trim()}
                  label={t("onboarding.step3.openFirstProblem")}
                  onPress={openFirstProblem}
                />
              </View>

              <If when={Boolean(firstProblemError())}>
                <Text testID="onboarding-first-problem-error" style={{ ...TYPE.caption }} class="text-destructive">
                  {firstProblemError()}
                </Text>
              </If>
            </View>

            {/* Bottom bar */}
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingTop: SPACE[8] }}>
              <Btn
                testID="onboarding-prev-btn"
                variant="ghost"
                size="lg"
                label={t("onboarding.prev")}
                onPress={() => goStep(prevOnboardingStep(3))}
              />
              <Btn
                testID="onboarding-enter-overview-btn"
                variant="ghost"
                size="lg"
                label={t("onboarding.step3.enterOverview")}
                onPress={skipAll}
              />
            </View>
          </View>
        </If>
      </View>

      <PluginTrustModal
        plugins={pendingBatchTrust()}
        onConfirmBatch={(plugins: readonly PluginSummaryJs[]) => {
          pendingBatchTrust.set(undefined);
          trustInstalledPluginsBatch(plugins);
        }}
        onCancel={() => {
          if (!pendingBatchTrust()) return;
          pendingBatchTrust.set(undefined);
          deferTrustToast();
        }}
      />
    </>
  );
}
