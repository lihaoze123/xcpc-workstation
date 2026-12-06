// 设置 → 工具链与环境 → 做题伴侣 / 做题目录与骨架 (Phase 11C)：接收器开关、端口与接收后动作；
// 做题根目录、main.cpp 骨架模板、外部编辑器预设与自定义命令。路径模板和平台短名不在界面上出现
// （只在 prefs.json 里改）。开关和菜单立即生效，文本字段显式保存。

import { computed, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { t } from "../i18n";
import { Btn, Chevron, createTransientFlag, FOCUS_RING, TruncText, tip } from "../kit";
import { Section, SectionRow } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { abbreviateHome } from "../logic";
import { preview } from "../store";
import { MONO } from "../theme";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import {
  companionStatus,
  loadPracticeSettings,
  practiceSettings,
  savePracticeConfig,
  setCompanionEnabled,
  SWITCH_THUMB,
  SWITCH_TRACK,
  type PracticeConfig,
} from "./companionStore";

const ACTIONS = ["notify", "open", "editor"] as const;
const EDITORS = ["vscode", "cursor", "nvim", "clion", "custom"] as const;
const INPUT_CLASS = "bg-muted border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring";

function Label(props: { text: string; hint?: string }) {
  return (
    <View style={{ gap: SPACE[2], minWidth: 0 }}>
      <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
        {props.text}
      </Text>
      <If when={props.hint}>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
          {props.hint ?? ""}
        </Text>
      </If>
    </View>
  );
}

function MenuTrigger(props: { testID: string; label: string }) {
  return (
    <View
      testID={props.testID}
      class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{ height: CONTROL.md, minWidth: 140, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, flexDirection: "row", alignItems: "center", gap: SPACE[6], ...colorTransition() }}
    >
      <Text style={{ ...TYPE.caption, flex: 1, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
        {props.label}
      </Text>
      <Chevron />
    </View>
  );
}

/** Parses `10043, 27121` into ports; `undefined` when any part is not a port. */
export function parsePorts(raw: string): number[] | undefined {
  const parts = raw.split(/[\s,，]+/).filter(Boolean);
  if (parts.length === 0) return undefined;
  const out: number[] = [];
  for (const p of parts) {
    const n = Number(p);
    if (!Number.isInteger(n) || n < 1 || n > 65535) return undefined;
    if (!out.includes(n)) out.push(n);
  }
  return out;
}

export function PracticeSettingsSections(props: {
  pickFolder?: (labels?: { title?: string }) => Promise<{ cancelled?: boolean; path?: string | null }>;
}) {
  if (!practiceSettings()) loadPracticeSettings();
  const cfg = () => practiceSettings()?.config;
  const save = (patch: Partial<PracticeConfig>): boolean => {
    const cur = cfg();
    if (!cur) return false;
    const err = savePracticeConfig({ ...cur, ...patch });
    if (err) showToast({ tone: "issues", text: err });
    return !err;
  };

  const portsDraft = signal((cfg()?.companion_ports ?? [10043]).join(", "));
  const portsSaved = createTransientFlag(1400);
  const portsValid = () => parsePorts(portsDraft()) !== undefined;
  const portsDirty = () => portsDraft().trim() !== (cfg()?.companion_ports ?? []).join(", ");

  const skeletonDraft = signal(cfg()?.skeleton_default ?? "");
  const skeletonSaved = createTransientFlag(1400);
  const skeletonDirty = () => skeletonDraft() !== (cfg()?.skeleton_default ?? "");

  const commandDraft = signal(cfg()?.editor_command ?? "");
  const commandSaved = createTransientFlag(1400);

  const actionEntries = computed<MenuEntry[]>(() => ACTIONS.map((a) => ({ id: a, label: t(`settings.practice.action.${a}`), checked: cfg()?.companion_action === a })));
  const editorEntries = computed<MenuEntry[]>(() => EDITORS.map((e) => ({ id: e, label: t(`settings.practice.editor.${e}`), checked: cfg()?.editor_preset === e })));
  const portErrors = () => (cfg()?.companion_enabled ? companionStatus().ports.filter((p) => !p.ok) : []);

  const pickRoot = async () => {
    const picker = props.pickFolder ?? ((labels?: { title?: string }) => preview.pickFolder(labels));
    const picked = await picker({ title: t("settings.practice.rootLabel") });
    if (!picked.cancelled && picked.path) save({ root_dir: picked.path });
  };

  return (
    <>
      <View testID="practice-companion-section">
        <Section title={t("settings.practice.companionTitle")} description={t("settings.practice.companionDesc")}>
          <SectionRow
            first
            trailing={
              <Switch
                testID="settings-companion-switch"
                checked={Boolean(cfg()?.companion_enabled)}
                onChange={(e) => setCompanionEnabled(e.checked)}
                trackClass={SWITCH_TRACK}
                thumbClass={SWITCH_THUMB}
              />
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Label text={t("settings.practice.companionSwitch")} />
              <If when={portErrors().length > 0}>
                <Text testID="settings-companion-error" style={{ ...TYPE.caption }} class="text-destructive">
                  {portErrors().map((p) => p.error ?? String(p.port)).join("\n")}
                </Text>
              </If>
            </View>
          </SectionRow>
          <SectionRow
            trailing={
              <Btn
                testID="settings-companion-ports-save"
                variant={portsDirty() && portsValid() ? "primary" : "outline"}
                icon={portsSaved.active() ? "check" : undefined}
                label={portsSaved.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                disabled={!portsDirty() || !portsValid()}
                onPress={() => {
                  const ports = parsePorts(portsDraft());
                  if (ports && save({ companion_ports: ports })) {
                    portsDraft.set(ports.join(", "));
                    portsSaved.trigger();
                  }
                }}
                style={{ minWidth: 78 }}
              />
            }
          >
            <View style={{ gap: SPACE[6] }}>
              <Label text={t("settings.practice.portsLabel")} hint={t("settings.practice.portsHint")} />
              <Input
                testID="settings-companion-ports"
                value={portsDraft()}
                onChange={(e) => portsDraft.set(e.value)}
                class={INPUT_CLASS}
                style={{ height: CONTROL.lg, maxWidth: 280, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[12], fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
              />
            </View>
          </SectionRow>
          <SectionRow
            trailing={
              <AppMenu
                entries={actionEntries()}
                align="end"
                minWidth={200}
                onSelect={(id) => save({ companion_action: id })}
                trigger={<MenuTrigger testID="settings-companion-action" label={t(`settings.practice.action.${(cfg()?.companion_action ?? "notify") as (typeof ACTIONS)[number]}`)} />}
              />
            }
          >
            <Label text={t("settings.practice.actionLabel")} hint={t("settings.practice.actionHint")} />
          </SectionRow>
        </Section>
      </View>

      <View testID="practice-dir-section">
        <Section title={t("settings.practice.dirTitle")} description={t("settings.practice.dirDesc")}>
          <SectionRow
            first
            trailing={
              <View style={{ flexDirection: "row", gap: SPACE[8] }}>
                <If when={cfg()?.root_dir}>
                  <Btn testID="settings-practice-root-reset" variant="ghost" label={t("settings.practice.rootReset")} onPress={() => save({ root_dir: null })} />
                </If>
                <Btn testID="settings-practice-root-pick" icon="folderOpen" label={t("settings.practice.rootPick")} onPress={() => void pickRoot()} />
              </View>
            }
          >
            <View style={{ gap: SPACE[4], minWidth: 0 }}>
              <Label text={t("settings.practice.rootLabel")} />
              <TruncText
                testID="settings-practice-root"
                tooltip={tip(practiceSettings()?.root ?? "")}
                style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                class="text-secondary-foreground"
              >
                {practiceSettings()?.root ? abbreviateHome(practiceSettings()?.root ?? "") : t("settings.practice.rootNone")}
              </TruncText>
            </View>
          </SectionRow>

          <SectionRow>
            <View style={{ gap: SPACE[6] }}>
              <Label text={t("settings.practice.skeletonLabel")} hint={t("settings.practice.skeletonHint")} />
              <Input
                testID="settings-practice-skeleton"
                multiline
                autoCapitalize="none"
                autoCorrect={false}
                value={skeletonDraft()}
                onChange={(e) => skeletonDraft.set(e.value)}
                class={INPUT_CLASS}
                style={{ minHeight: 160, maxHeight: 320, borderRadius: RADIUS.sm, padding: SPACE[8], fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
              />
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
                <Btn
                  testID="settings-practice-skeleton-reset"
                  variant="ghost"
                  label={t("settings.practice.skeletonReset")}
                  onPress={() => {
                    // An empty template restores the built-in one.
                    if (save({ skeleton_default: "" })) skeletonDraft.set(cfg()?.skeleton_default ?? "");
                  }}
                />
                <Btn
                  testID="settings-practice-skeleton-save"
                  variant={skeletonDirty() ? "primary" : "outline"}
                  icon={skeletonSaved.active() ? "check" : undefined}
                  label={skeletonSaved.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                  disabled={!skeletonDirty()}
                  onPress={() => {
                    if (save({ skeleton_default: skeletonDraft() })) skeletonSaved.trigger();
                  }}
                  style={{ minWidth: 78 }}
                />
              </View>
            </View>
          </SectionRow>

          <SectionRow
            trailing={
              <AppMenu
                entries={editorEntries()}
                align="end"
                minWidth={180}
                onSelect={(id) => save({ editor_preset: id })}
                trigger={<MenuTrigger testID="settings-practice-editor" label={t(`settings.practice.editor.${(cfg()?.editor_preset ?? "vscode") as (typeof EDITORS)[number]}`)} />}
              />
            }
          >
            <Label text={t("settings.practice.editorLabel")} hint={t("settings.practice.editorHint")} />
          </SectionRow>

          <If when={cfg()?.editor_preset === "custom"}>
            <SectionRow
              trailing={
                <Btn
                  testID="settings-practice-command-save"
                  variant={commandDraft() !== (cfg()?.editor_command ?? "") ? "primary" : "outline"}
                  icon={commandSaved.active() ? "check" : undefined}
                  label={commandSaved.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                  disabled={commandDraft() === (cfg()?.editor_command ?? "")}
                  onPress={() => {
                    if (save({ editor_command: commandDraft().trim() })) commandSaved.trigger();
                  }}
                  style={{ minWidth: 78 }}
                />
              }
            >
              <View style={{ gap: SPACE[6] }}>
                <Label text={t("settings.practice.commandLabel")} hint={t("settings.practice.commandHint")} />
                <Input
                  testID="settings-practice-command"
                  value={commandDraft()}
                  placeholder="zed {dir} {file}"
                  autoCapitalize="none"
                  autoCorrect={false}
                  onChange={(e) => commandDraft.set(e.value)}
                  class={INPUT_CLASS}
                  style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                />
              </View>
            </SectionRow>
          </If>
        </Section>
      </View>
    </>
  );
}
