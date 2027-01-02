// Compact single-page modal for creating a new workspace (Phase 8E-Craft R2):
// - Top: Segmented intent switcher ("刷题训练 | 出题与排版") + one-line description.
// - Middle: Location picker + workspace name input + conditional statement layout pills
//   (`olymp-classic` / `cnoi-classic` / `minimal`) when authoring is selected.
// - Bottom: Cancel (outline) + Create Workspace (primary).

import { colorScheme, computed, effect, Scroll, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { locale, t } from "./i18n";
import { ErrorDisplay } from "./ErrorDisplay";
import type { UiError } from "./errors";
import { Btn, FieldLabel, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "./kit";
import { abbreviateHome, toUiError } from "./logic";
import { Modal } from "./Modal";
import { preview } from "./store/bridge";
import { canHideSpace, goAuthoring, goSpace, setSpaceHidden, spaceHidden } from "./store/navigation";
import { openExampleContest } from "./store/studio";
import {
  adoptNewWorkspace,
  beginWorkspaceTransition,
  finishWorkspaceTransition,
  guardWorkspaceTransition,
  isLatestWorkspaceTransition,
} from "./store/workspace";
import { showToast } from "./Toast";
import { WorkspaceSkillsRow } from "./WorkspaceSkillsRow";
import { MONO } from "./theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";
import { armCompetitorOnboarding, disarmCompetitorOnboarding } from "./training/competitorOnboardingState";

type WorkspaceIntent = "training" | "authoring";
type DefaultTemplate = "olymp-classic" | "cnoi-classic" | "minimal";

const TEMPLATE_ITEMS: readonly { value: DefaultTemplate; label: string; testID: string }[] = [
  { value: "olymp-classic", label: "olymp-classic", testID: "new-workspace-tpl-olymp-classic" },
  { value: "cnoi-classic", label: "cnoi-classic", testID: "new-workspace-tpl-cnoi-classic" },
  { value: "minimal", label: "minimal", testID: "new-workspace-tpl-minimal" },
];

export function NewWorkspaceModal(props: { open: boolean; onClose: () => void; initialParentDir?: string }) {
  const dark = () => colorScheme() === "dark";
  const intent = signal<WorkspaceIntent>("training");
  const parentDir = signal("");
  const workspaceName = signal("");
  const selectedTemplate = signal<DefaultTemplate>("olymp-classic");
  const includeExample = signal(false);
  const creating = signal(false);
  const err = signal<{ error: UiError; fallbackText?: string } | undefined>(undefined);

  effect(() => {
    if (props.open) {
      intent.set("training");
      parentDir.set(props.initialParentDir ?? "");
      workspaceName.set("");
      selectedTemplate.set("olymp-classic");
      includeExample.set(false);
      creating.set(false);
      err.set(undefined);
    }
  });

  const intentItems = computed(() => [
    {
      value: "training" as const,
      label: t("newWorkspace.intent.training"),
      testID: "new-workspace-intent-training",
    },
    {
      value: "authoring" as const,
      label: t("newWorkspace.intent.authoring"),
      testID: "new-workspace-intent-authoring",
    },
  ]);

  const intentHint = () =>
    intent() === "training"
      ? t("newWorkspace.intentTrainingHint")
      : t("newWorkspace.intentAuthoringHint");

  const canSubmit = () => parentDir().trim().length > 0 && !creating();

  const pickLocation = async () => {
    err.set(undefined);
    const picked = await preview.pickFolder({
      title: t("dialog.pickFolder.title"),
      buttonLabel: t("dialog.pickFolder.button"),
    });
    if (picked.cancelled) return;
    if (picked.error) {
      err.set({ error: toUiError(picked) });
      return;
    }
    if (picked.path) {
      parentDir.set(picked.path);
    }
  };

  const submit = async () => {
    if (!canSubmit()) return;
    const base = parentDir().trim();
    const rawName = workspaceName().trim();
    if (rawName && (rawName.includes("/") || rawName.includes("\\") || rawName === "." || rawName === "..")) {
      err.set({ error: {}, fallbackText: t("newWorkspace.error.nameSeparators") });
      return;
    }
    const sep = base.includes("\\") && !base.includes("/") ? "\\" : "/";
    const trimmedBase = base.replace(/[\\/]+$/, "") || base;
    const targetPath = rawName ? `${trimmedBase}${sep}${rawName}` : base;
    const template = intent() === "authoring" ? selectedTemplate() : null;

    const example = template !== null && includeExample();
    creating.set(true);
    err.set(undefined);
    try {
      if (!guardWorkspaceTransition({ silent: true })) {
        err.set({ error: {}, fallbackText: t("workspace.transitionBlocked") });
        return;
      }
      const seq = beginWorkspaceTransition();
      let res;
      try {
        res = example
          ? await preview.initExampleWorkspace(targetPath, template, locale())
          : intent() === "training"
            ? await preview.initTrainingWorkspace(targetPath, null)
            : await preview.initWorkspace(targetPath, template);
      } finally {
        finishWorkspaceTransition();
      }
      if (!isLatestWorkspaceTransition(seq)) return;
      // Initialization failures can carry the previous workspace's non-empty root.
      if (res.error || !res.root || !adoptNewWorkspace(res, seq)) {
        err.set({ error: toUiError(res), fallbackText: t("ctx.newWorkspace") });
        return;
      }
      if (intent() === "training") {
        if (!spaceHidden("authoring") && canHideSpace("authoring")) {
          setSpaceHidden("authoring", true);
          showToast({ tone: "info", text: t("newWorkspace.authoringHiddenHint") });
        }
        armCompetitorOnboarding();
        goSpace("training");
      } else {
        disarmCompetitorOnboarding();
        if (spaceHidden("authoring")) {
          setSpaceHidden("authoring", false);
        }
        if (example) openExampleContest(selectedTemplate());
        else goAuthoring("problems");
      }
      props.onClose();
    } catch (e) {
      err.set({ error: toUiError(e), fallbackText: t("ctx.newWorkspace") });
    } finally {
      creating.set(false);
    }
  };

  return (
    <Modal
      open={props.open}
      onClose={props.onClose}
      width={460}
      backdropColor={dark() ? "rgba(0,0,0,0.68)" : "rgba(9,9,11,0.36)"}
    >
      <View testID="new-workspace-modal" style={{ minHeight: 0, flexShrink: 1, padding: SPACE[20], gap: SPACE[16] }}>
        {/* Header */}
        <View style={{ height: CONTROL.md, flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("newWorkspace.title")}
          </Text>
          <IconBtn icon="x" size="sm" tooltip={tip(t("common.close"), "escape")} onPress={props.onClose} />
        </View>

        {/* Top: Intent switcher + one-line description */}
        <View style={{ gap: SPACE[8] }}>
          <Segmented
            items={intentItems()}
            value={intent()}
            onChange={(next) => {
              if (intent() === next) return;
              intent.set(next);
              includeExample.set(false);
              err.set(undefined);
            }}
            fullWidth
            size="md"
          />
          <Text
            testID="new-workspace-intent-desc"
            style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
            class="text-secondary-foreground"
          >
            {intentHint()}
          </Text>
        </View>

        {/* Middle: Location + Name + conditional Statement Layout */}
        <Scroll style={{ minHeight: 0, flexShrink: 1 }} contentStyle={{ gap: SPACE[12] }}>
          <View style={{ gap: SPACE[6] }}>
            <FieldLabel label={t("newWorkspace.field.location")} />
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <View
                testID="new-workspace-location"
                onPress={() => void pickLocation()}
                class={`border border-border bg-muted/40 hover:bg-muted/70 ${FOCUS_RING}`}
                style={{
                  flex: 1,
                  minWidth: 0,
                  height: CONTROL.lg,
                  borderRadius: RADIUS.sm,
                  paddingLeft: SPACE[12],
                  paddingRight: SPACE[12],
                  justifyContent: "center",
                  ...colorTransition(),
                }}
              >
                <TruncText
                  label={parentDir() || undefined}
                  style={{
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                    fontSize: FONT_SIZE.caption,
                    lineHeight: LINE_HEIGHT.caption,
                    fontFamily: parentDir() ? MONO : undefined,
                  }}
                  class={parentDir() ? "text-foreground" : "text-muted-foreground"}
                >
                  {parentDir()
                    ? abbreviateHome(parentDir())
                    : t("newWorkspace.field.chooseFolder")}
                </TruncText>
              </View>
              <Btn
                testID="new-workspace-pick-dir"
                variant="outline"
                size="lg"
                icon="folderOpen"
                label={t("newWorkspace.field.browse")}
                onPress={() => void pickLocation()}
              />
            </View>
          </View>

          <View style={{ gap: SPACE[6] }}>
            <FieldLabel label={t("newWorkspace.field.name")} />
            <Input
              testID="new-workspace-name"
              value={workspaceName()}
              placeholder={t("newWorkspace.field.namePlaceholder")}
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => {
                workspaceName.set(e.value);
                if (err()) err.set(undefined);
              }}
              onSubmit={submit}
              class="h-8 px-3 rounded-md border border-border bg-card text-[13px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors"
            />
          </View>

          <If when={intent() === "authoring"}>
            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("newWorkspace.defaultTemplate")} />
              <Segmented
                items={TEMPLATE_ITEMS}
                value={selectedTemplate()}
                onChange={(next) => selectedTemplate.set(next)}
                fullWidth
                size="md"
              />
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], minHeight: CONTROL.md }}>
                <Text style={{ flex: 1, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                  {t("newWorkspace.includeExample")}
                </Text>
                <Switch
                  testID="new-workspace-example"
                  checked={includeExample()}
                  onChange={(e) => {
                    includeExample.set(e.checked);
                    err.set(undefined);
                  }}
                  trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                  thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
                />
              </View>
            </View>
          </If>

          <WorkspaceSkillsRow />

          <If when={Boolean(err())}>
            <ErrorDisplay
              testID="new-workspace-error"
              error={err()?.error}
              fallbackText={err()?.fallbackText}
            />
          </If>
        </Scroll>

        {/* Bottom: Cancel + Create Workspace */}
        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <Btn
            testID="new-workspace-cancel"
            variant="outline"
            size="lg"
            label={t("common.cancel")}
            onPress={props.onClose}
          />
          <Btn
            testID="new-workspace-submit"
            variant="primary"
            size="lg"
            label={t("newWorkspace.action.create")}
            disabled={!canSubmit()}
            onPress={submit}
          />
        </View>
      </View>
    </Modal>
  );
}
