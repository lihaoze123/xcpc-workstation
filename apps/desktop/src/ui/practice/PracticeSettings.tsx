// 设置 → 做题 (Phase 11C §4.4, 2026-12-07 对齐)：只有几行——接收开关与端口、收到题后、做题目录、
// 每道题的位置（示例路径，「修改」展开路径模板，边输边更新示例）、
// 外部编辑器（选「自定义命令」才展开输入框）、main.cpp 模板（在外部编辑器里编辑模板文件）。
// 开关和菜单立即生效；端口与命令在回车或失焦时保存。

import { computed, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { t } from "../i18n";
import { Btn, Chevron, FOCUS_RING, TruncText, tip } from "../kit";
import { Section, SectionRow } from "../layout";
import { abbreviateHome } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { preview } from "../store";
import { MONO } from "../theme";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { parseRes } from "./benchStore";
import {
  companionStatus,
  loadPracticeSettings,
  practiceSettings,
  savePracticeConfig,
  setCompanionEnabled,
  SWITCH_THUMB,
  SWITCH_TRACK,
  type PracticeConfig,
  type PracticeSettings,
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

export function PracticePane(props: {
  pickFolder?: (labels?: { title?: string }) => Promise<{ cancelled?: boolean; path?: string | null }>;
} = {}) {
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
  const portsInvalid = signal(false);
  const commitPorts = () => {
    const ports = parsePorts(portsDraft());
    if (!ports) {
      portsInvalid.set(true);
      return;
    }
    portsInvalid.set(false);
    if (ports.join(", ") !== (cfg()?.companion_ports ?? []).join(", ")) save({ companion_ports: ports });
    portsDraft.set(ports.join(", "));
  };
  const commandDraft = signal(cfg()?.editor_command ?? "");
  const commitCommand = () => {
    if (commandDraft().trim() !== (cfg()?.editor_command ?? "")) save({ editor_command: commandDraft().trim() });
  };

  const actionEntries = computed<MenuEntry[]>(() => ACTIONS.map((a) => ({ id: a, label: t(`settings.practice.action.${a}`), checked: cfg()?.companion_action === a })));
  const editorEntries = computed<MenuEntry[]>(() => EDITORS.map((e) => ({ id: e, label: t(`settings.practice.editor.${e}`), checked: cfg()?.editor_preset === e })));
  const portErrors = () => (cfg()?.companion_enabled ? companionStatus().ports.filter((p) => !p.ok) : []);

  // Each problem's place: a live example path; 「修改」 opens the contest path template.
  const layoutEditing = signal(false);
  const layoutDraft = signal(cfg()?.path_template_contest ?? "{platform}/{contest}/{index}");
  const layoutExample = computed(() => {
    void practiceSettings();
    return parseRes<{ path: string }>(preview.practicePathExample(layoutEditing() ? layoutDraft() : (cfg()?.path_template_contest ?? "")));
  });
  const commitLayout = () => {
    const ex = layoutExample();
    if (!ex.ok) return;
    if (layoutDraft().trim() !== cfg()?.path_template_contest) save({ path_template_contest: layoutDraft().trim() });
    layoutEditing.set(false);
  };

  const pickRoot = async () => {
    const picker = props.pickFolder ?? ((labels?: { title?: string }) => preview.pickFolder(labels));
    const picked = await picker({ title: t("settings.practice.rootLabel") });
    if (!picked.cancelled && picked.path) save({ root_dir: picked.path });
  };
  const editTemplate = () => {
    const res = preview.practiceTemplateEdit();
    if (!res.ok) showToast({ tone: "issues", text: res.error || t("bench.failed") });
    else loadPracticeSettings();
  };
  const resetTemplate = () => {
    const res = parseRes<PracticeSettings>(preview.practiceTemplateReset());
    if (res.ok) practiceSettings.set(res.data);
  };

  return (
    <View testID="settings-practice-pane" style={{ gap: SPACE[32] }}>
      <Section title={t("settings.practice.companionTitle")} description={t("settings.practice.companionDesc")}>
        <SectionRow
          first
          trailing={
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
              <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
                {t("settings.practice.portsLabel")}
              </Text>
              <Input
                testID="settings-companion-ports"
                value={portsDraft()}
                onChange={(e) => {
                  portsDraft.set(e.value);
                  portsInvalid.set(false);
                }}
                onSubmit={commitPorts}
                onBlur={commitPorts}
                class={INPUT_CLASS}
                style={{ height: CONTROL.md, width: 120, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
              />
              <Switch
                testID="settings-companion-switch"
                checked={Boolean(cfg()?.companion_enabled)}
                onChange={(e) => setCompanionEnabled(e.checked)}
                trackClass={SWITCH_TRACK}
                thumbClass={SWITCH_THUMB}
              />
            </View>
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Label text={t("settings.practice.companionSwitch")} />
            <If when={portsInvalid()}>
              <Text testID="settings-companion-ports-invalid" style={{ ...TYPE.caption }} class="text-destructive">
                {t("settings.practice.portsInvalid")}
              </Text>
            </If>
            <If when={portErrors().length > 0}>
              <Text testID="settings-companion-error" style={{ ...TYPE.caption }} class="text-destructive">
                {portErrors().map((p) => p.error ?? String(p.port)).join("\n")}
              </Text>
            </If>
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
          <Label text={t("settings.practice.actionLabel")} />
        </SectionRow>
      </Section>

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

        <SectionRow
          trailing={
            <Btn
              testID="settings-practice-layout-edit"
              variant="ghost"
              label={layoutEditing() ? t("settings.practice.layoutDone") : t("settings.practice.layoutEdit")}
              disabled={layoutEditing() && !layoutExample().ok}
              onPress={() => {
                if (layoutEditing()) commitLayout();
                else {
                  layoutDraft.set(cfg()?.path_template_contest ?? "");
                  layoutEditing.set(true);
                }
              }}
            />
          }
        >
          <View style={{ gap: SPACE[4], minWidth: 0 }}>
            <Label text={t("settings.practice.layoutLabel")} />
            <If when={layoutEditing()}>
              <Input
                testID="settings-practice-layout"
                value={layoutDraft()}
                autoFocus
                autoCapitalize="none"
                autoCorrect={false}
                onChange={(e) => layoutDraft.set(e.value)}
                onSubmit={commitLayout}
                class={INPUT_CLASS}
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
              />
            </If>
            <TruncText
              testID="settings-practice-layout-example"
              style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
              class={layoutExample().ok ? "text-secondary-foreground" : "text-destructive"}
            >
              {(() => {
                const ex = layoutExample();
                return ex.ok ? abbreviateHome(ex.data.path) : ex.error;
              })()}
            </TruncText>
            <If when={layoutEditing()}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                {t("settings.practice.layoutHint")}
              </Text>
            </If>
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
          <Label text={t("settings.practice.editorLabel")} />
        </SectionRow>

        <If when={cfg()?.editor_preset === "custom"}>
          <SectionRow>
            <View style={{ gap: SPACE[6] }}>
              <Label text={t("settings.practice.commandLabel")} hint={t("settings.practice.commandHint")} />
              <Input
                testID="settings-practice-command"
                value={commandDraft()}
                placeholder="zed {dir} {file}"
                autoCapitalize="none"
                autoCorrect={false}
                onChange={(e) => commandDraft.set(e.value)}
                onSubmit={commitCommand}
                onBlur={commitCommand}
                class={INPUT_CLASS}
                style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
              />
            </View>
          </SectionRow>
        </If>

        <SectionRow
          trailing={
            <View style={{ flexDirection: "row", gap: SPACE[8] }}>
              <If when={practiceSettings()?.custom_template}>
                <Btn testID="settings-practice-template-reset" variant="ghost" label={t("settings.practice.templateReset")} onPress={resetTemplate} />
              </If>
              <Btn testID="settings-practice-template-edit" icon="squareCode" label={t("settings.practice.templateEdit")} onPress={editTemplate} />
            </View>
          }
        >
          <Label text={t("settings.practice.templateLabel")} hint={t("settings.practice.templateHint")} />
        </SectionRow>
      </Section>
    </View>
  );
}
