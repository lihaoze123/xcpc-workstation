// 设置 → 做题 (Phase 11C §4.4, 2026-12-07 对齐)：只有几行——接收开关与端口、收到题后、做题目录、
// 每道题的位置（示例路径，「修改」展开路径模板，边输边更新示例）、
// 外部编辑器（选「自定义命令」才展开输入框）、main.cpp 模板（在外部编辑器里编辑模板文件）。
// 开关和菜单立即生效；端口与命令在回车或失焦时保存。

import { cleanup, computed, signal, Text, View } from "nsh";
import { Button, Input, Switch } from "nsh/base";
import type { JsonReportResultJs } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Btn, Chevron, FOCUS_RING, TruncText, tip } from "../kit";
import { Section, SectionRow } from "../layout";
import { abbreviateHome } from "../logic";
import { AppMenu, type MenuEntry } from "../Menu";
import { info, preview } from "../store";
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
const INPUT_CLASS = "bg-card border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring";

export interface LayoutPreset {
  id: "platform" | "date" | "year_month" | "compact";
  contest: string;
  single: string;
  vp: string;
}

/** Formats the active `template.cpp` scope & path for the Settings → Practice row subtitle. */
export function formatPracticeTemplateSubtitle(
  settings: PracticeSettings | undefined,
  workspaceRoot?: string,
): string {
  const scope = settings?.template_scope;
  const rawPath = settings?.template_path?.trim();
  if (scope === "workspace" && rawPath) {
    const normRoot = (workspaceRoot ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
    const normPath = rawPath.replace(/\\/g, "/");
    const displayPath =
      normRoot && normPath.startsWith(`${normRoot}/`)
        ? normPath.slice(normRoot.length + 1)
        : abbreviateHome(rawPath);
    return t("settings.practice.templateScopeWorkspace", { path: displayPath });
  }
  if (scope === "global" && rawPath) {
    return t("settings.practice.templateScopeGlobal", { path: abbreviateHome(rawPath) });
  }
  if (scope === "builtin") {
    return t("settings.practice.templateScopeBuiltin");
  }
  return t("settings.practice.templateHint");
}

export const LAYOUT_PRESETS: readonly LayoutPreset[] = [
  { id: "platform", contest: "{platform}/{contest}/{index}", single: "{platform}/{id}", vp: "vp/{contest}/{index}" },
  { id: "date", contest: "{date}/{platform}/{contest}/{index}", single: "{date}/{platform}/{id}", vp: "{date}/vp/{contest}/{index}" },
  { id: "year_month", contest: "{year}/{month}/{platform}/{contest}/{index}", single: "{year}/{month}/{platform}/{id}", vp: "{year}/{month}/vp/{contest}/{index}" },
  { id: "compact", contest: "{platform}/{contest}{index}", single: "{platform}/{id}", vp: "vp/{contest}-{index}" },
];

export const DEFAULT_PLATFORM_ALIASES: Record<string, string> = {
  codeforces: "cf",
  atcoder: "atc",
  luogu: "luogu",
  nowcoder: "nc",
};

export const PLACEHOLDER_CHIPS = [
  "{date}",
  "{year}",
  "{month}",
  "{day}",
  "{ym}",
  "{time}",
  "{date:%Y%m%d}",
  "{platform}",
  "{platform_full}",
  "{contest}",
  "{index}",
  "{index_lower}",
  "{id}",
  "{id_lower}",
  "{title}",
] as const;

export function detectLayoutPreset(contest: string, single: string, vp: string): LayoutPreset["id"] | "custom" {
  const c = contest.trim();
  const s = single.trim();
  const v = vp.trim();
  for (const preset of LAYOUT_PRESETS) {
    if (preset.contest === c && preset.single === s && preset.vp === v) return preset.id;
  }
  return "custom";
}

interface PathPreviewSlot {
  ok: boolean;
  path?: string;
  file?: string;
  error?: string;
}

interface PathPreviewReport {
  contest: PathPreviewSlot;
  single: PathPreviewSlot;
  vp: PathPreviewSlot;
  source_file: PathPreviewSlot;
  valid: boolean;
}

type TemplateField = "contest" | "single" | "vp" | "source";

function Label(props: { text: string; hint?: string }) {
  return (
    <View style={{ gap: SPACE[2], minWidth: 0 }}>
      <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
        {props.text}
      </Text>
      <If when={props.hint}>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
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

export interface PracticePaneProps {
  pickFolder?: (labels?: { title?: string }) => Promise<{ cancelled?: boolean; path?: string | null }>;
  envSetup?: (targetDir?: string | null, editor?: string | null) => Promise<JsonReportResultJs>;
  workspaceRoot?: () => string;
}

interface PracticeEditorFileReport {
  status: "created" | "updated" | "unchanged";
}

interface PracticeEditorSetupReport {
  files: PracticeEditorFileReport[];
}

export function PracticePane(props: PracticePaneProps = {}) {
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

  const editorBusy = signal(false);
  let alive = true;
  cleanup(() => {
    alive = false;
  });

  const effectiveTargetDir = (): string | null =>
    (props.workspaceRoot?.() ?? practiceSettings()?.root ?? info().root ?? "").trim() || null;

  const envSetupCall =
    props.envSetup ??
    ((targetDir?: string | null, editor?: string | null) => preview.envSetupAsync(targetDir ?? null, editor ?? null));

  const handleEditorSetup = async (editor: "vscode" | "clangd" | "all") => {
    const targetDir = effectiveTargetDir();
    if (editorBusy() || !targetDir) return;
    editorBusy.set(true);
    try {
      const res = await envSetupCall(targetDir, editor);
      if (!alive) return;
      const parsed = parseRes<PracticeEditorSetupReport>(res);
      if (parsed.ok) {
        const files = parsed.data.files ?? [];
        const created = files.filter((f) => f.status === "created").length;
        const updated = files.filter((f) => f.status === "updated").length;
        const unchanged = files.filter((f) => f.status === "unchanged").length;
        showToast({
          tone: "success",
          text: t("settings.env.editorSuccess", {
            created: String(created),
            updated: String(updated),
            unchanged: String(unchanged),
          }),
        });
      } else {
        showToast({
          tone: "issues",
          text: t("settings.env.editorFailed", { error: parsed.error }),
        });
      }
    } catch (err) {
      if (!alive) return;
      showToast({
        tone: "issues",
        text: t("settings.env.editorFailed", {
          error: err instanceof Error ? err.message : String(err),
        }),
      });
    } finally {
      if (alive) editorBusy.set(false);
    }
  };

  // Each problem's place: preset selector + live example; 「自定义」 expands all three
  // path templates, placeholder chips, default source filename, and platform aliases.
  const layoutEditing = signal(false);
  const contestDraft = signal(cfg()?.path_template_contest ?? "{platform}/{contest}/{index}");
  const singleDraft = signal(cfg()?.path_template_single ?? "{platform}/{id}");
  const vpDraft = signal(cfg()?.path_template_vp ?? "vp/{contest}/{index}");
  const sourceFileDraft = signal(cfg()?.source_file_template ?? "main.cpp");
  const aliasesDraft = signal<Record<string, string>>({ ...(cfg()?.platform_aliases ?? DEFAULT_PLATFORM_ALIASES) });
  const newAliasPlatform = signal("");
  const newAliasShort = signal("");
  const activeField = signal<TemplateField>("contest");

  const openLayoutEditor = () => {
    const cur = cfg();
    contestDraft.set(cur?.path_template_contest ?? "{platform}/{contest}/{index}");
    singleDraft.set(cur?.path_template_single ?? "{platform}/{id}");
    vpDraft.set(cur?.path_template_vp ?? "vp/{contest}/{index}");
    sourceFileDraft.set(cur?.source_file_template ?? "main.cpp");
    aliasesDraft.set({ ...(cur?.platform_aliases ?? DEFAULT_PLATFORM_ALIASES) });
    newAliasPlatform.set("");
    newAliasShort.set("");
    activeField.set("contest");
    layoutEditing.set(true);
  };

  const activePresetId = computed(() => {
    const c = layoutEditing() ? contestDraft() : (cfg()?.path_template_contest ?? "{platform}/{contest}/{index}");
    const s = layoutEditing() ? singleDraft() : (cfg()?.path_template_single ?? "{platform}/{id}");
    const v = layoutEditing() ? vpDraft() : (cfg()?.path_template_vp ?? "vp/{contest}/{index}");
    return detectLayoutPreset(c, s, v);
  });

  const presetEntries = computed<MenuEntry[]>(() => {
    const cur = layoutEditing() ? "custom" : activePresetId();
    return [
      ...LAYOUT_PRESETS.map((p) => ({
        id: p.id,
        label: t(`settings.practice.layoutPreset.${p.id}`),
        checked: cur === p.id,
      })),
      {
        id: "custom",
        label: t("settings.practice.layoutPreset.custom"),
        checked: cur === "custom",
      },
    ];
  });

  const applyPreset = (id: string) => {
    if (id === "custom") {
      openLayoutEditor();
      return;
    }
    const preset = LAYOUT_PRESETS.find((p) => p.id === id);
    if (!preset) return;
    if (layoutEditing()) {
      contestDraft.set(preset.contest);
      singleDraft.set(preset.single);
      vpDraft.set(preset.vp);
    } else {
      save({
        path_template_contest: preset.contest,
        path_template_single: preset.single,
        path_template_vp: preset.vp,
      });
    }
  };

  const formatExamplePath = (fullPath?: string) => {
    if (!fullPath) return "";
    const root = practiceSettings()?.root?.replace(/[\\/]+$/, "");
    if (root && (fullPath.startsWith(`${root}/`) || fullPath.startsWith(`${root}\\`))) {
      return fullPath.slice(root.length + 1);
    }
    return abbreviateHome(fullPath);
  };

  const layoutPreview = computed<PathPreviewReport>(() => {
    void practiceSettings();
    const editing = layoutEditing();
    const cur = cfg();
    const payload = {
      path_template_contest: editing ? contestDraft() : (cur?.path_template_contest ?? "{platform}/{contest}/{index}"),
      path_template_single: editing ? singleDraft() : (cur?.path_template_single ?? "{platform}/{id}"),
      path_template_vp: editing ? vpDraft() : (cur?.path_template_vp ?? "vp/{contest}/{index}"),
      source_file_template: editing ? sourceFileDraft() : (cur?.source_file_template ?? "main.cpp"),
      platform_aliases: editing ? aliasesDraft() : (cur?.platform_aliases ?? DEFAULT_PLATFORM_ALIASES),
    };
    const res = parseRes<PathPreviewReport>(preview.practicePathPreview(JSON.stringify(payload)));
    if (res.ok) return res.data;
    const fallback: PathPreviewSlot = { ok: false, error: res.error };
    return { contest: fallback, single: fallback, vp: fallback, source_file: fallback, valid: false };
  });

  const insertPlaceholder = (chip: string) => {
    const field = activeField();
    if (field === "contest") contestDraft.set(contestDraft() + chip);
    else if (field === "single") singleDraft.set(singleDraft() + chip);
    else if (field === "vp") vpDraft.set(vpDraft() + chip);
    else sourceFileDraft.set(sourceFileDraft() + chip);
  };

  const aliasEntries = computed(() =>
    Object.entries(aliasesDraft()).sort(([a], [b]) => a.localeCompare(b)),
  );

  const setAliasValue = (platform: string, value: string) => {
    aliasesDraft.set({ ...aliasesDraft(), [platform]: value });
  };

  const removeAlias = (platform: string) => {
    const next = { ...aliasesDraft() };
    delete next[platform];
    aliasesDraft.set(next);
  };

  const addAlias = () => {
    const p = newAliasPlatform().trim().toLowerCase();
    const s = newAliasShort().trim();
    if (!p || !s) return;
    aliasesDraft.set({ ...aliasesDraft(), [p]: s });
    newAliasPlatform.set("");
    newAliasShort.set("");
  };

  const commitLayout = () => {
    const pv = layoutPreview();
    if (!pv.valid) return;
    const cleanedAliases: Record<string, string> = {};
    for (const [k, v] of Object.entries(aliasesDraft())) {
      const ck = k.trim().toLowerCase();
      const cv = v.trim();
      if (ck && cv) cleanedAliases[ck] = cv;
    }
    save({
      path_template_contest: contestDraft().trim(),
      path_template_single: singleDraft().trim(),
      path_template_vp: vpDraft().trim(),
      source_file_template: sourceFileDraft().trim() || "main.cpp",
      platform_aliases: cleanedAliases,
    });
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
    else showToast({ tone: "issues", text: res.error || t("bench.failed") });
  };

  return (
    <View testID="settings-practice-pane" style={{ gap: SPACE[32] }}>
      <Section title={t("settings.practice.workspaceSectionTitle")} description={t("settings.practice.companionDesc")}>
        <SectionRow
          first
          trailing={
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
              <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-secondary-foreground">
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
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <If when={layoutEditing()}>
                <Btn
                  testID="settings-practice-layout-cancel"
                  variant="ghost"
                  label={t("settings.practice.layoutCancel")}
                  onPress={() => layoutEditing.set(false)}
                />
                <Btn
                  testID="settings-practice-layout-edit"
                  variant="primary"
                  label={t("settings.practice.layoutDone")}
                  disabled={!layoutPreview().valid}
                  onPress={commitLayout}
                />
              </If>
              <If when={!layoutEditing()}>
                <AppMenu
                  entries={presetEntries()}
                  align="end"
                  minWidth={180}
                  onSelect={applyPreset}
                  trigger={
                    <MenuTrigger
                      testID="settings-practice-layout-preset"
                      label={t(`settings.practice.layoutPreset.${activePresetId()}`)}
                    />
                  }
                />
              </If>
            </View>
          }
        >
          <View style={{ gap: SPACE[4], minWidth: 0 }}>
            <Label text={t("settings.practice.layoutLabel")} />
            <If when={!layoutEditing()}>
              <TruncText
                testID="settings-practice-layout-example"
                tooltip={layoutPreview().contest.ok ? tip(layoutPreview().contest.path ?? "") : undefined}
                style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                class={layoutPreview().contest.ok ? "text-secondary-foreground" : "text-destructive"}
              >
                {layoutPreview().contest.ok
                  ? formatExamplePath(layoutPreview().contest.path)
                  : (layoutPreview().contest.error ?? "")}
              </TruncText>
            </If>
          </View>
        </SectionRow>

        <If when={layoutEditing()}>
          <SectionRow>
            <View testID="settings-practice-layout-panel" style={{ gap: SPACE[16], width: "100%" }}>
              <View style={{ gap: SPACE[12] }}>
                <View style={{ gap: SPACE[4] }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.practice.layoutContest")}
                  </Text>
                  <Input
                    testID="settings-practice-layout"
                    value={contestDraft()}
                    autoFocus
                    autoCapitalize="none"
                    autoCorrect={false}
                    onFocus={() => activeField.set("contest")}
                    onChange={(e) => contestDraft.set(e.value)}
                    onSubmit={commitLayout}
                    class={INPUT_CLASS}
                    style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  />
                  <TruncText
                    testID="settings-practice-layout-example"
                    tooltip={layoutPreview().contest.ok ? tip(layoutPreview().contest.path ?? "") : undefined}
                    style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                    class={layoutPreview().contest.ok ? "text-secondary-foreground" : "text-destructive"}
                  >
                    {layoutPreview().contest.ok
                      ? formatExamplePath(layoutPreview().contest.path)
                      : (layoutPreview().contest.error ?? "")}
                  </TruncText>
                </View>

                <View style={{ gap: SPACE[4] }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.practice.layoutSingle")}
                  </Text>
                  <Input
                    testID="settings-practice-layout-single"
                    value={singleDraft()}
                    autoCapitalize="none"
                    autoCorrect={false}
                    onFocus={() => activeField.set("single")}
                    onChange={(e) => singleDraft.set(e.value)}
                    onSubmit={commitLayout}
                    class={INPUT_CLASS}
                    style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  />
                  <TruncText
                    testID="settings-practice-layout-single-example"
                    tooltip={layoutPreview().single.ok ? tip(layoutPreview().single.path ?? "") : undefined}
                    style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                    class={layoutPreview().single.ok ? "text-secondary-foreground" : "text-destructive"}
                  >
                    {layoutPreview().single.ok
                      ? formatExamplePath(layoutPreview().single.path)
                      : (layoutPreview().single.error ?? "")}
                  </TruncText>
                </View>

                <View style={{ gap: SPACE[4] }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.practice.layoutVp")}
                  </Text>
                  <Input
                    testID="settings-practice-layout-vp"
                    value={vpDraft()}
                    autoCapitalize="none"
                    autoCorrect={false}
                    onFocus={() => activeField.set("vp")}
                    onChange={(e) => vpDraft.set(e.value)}
                    onSubmit={commitLayout}
                    class={INPUT_CLASS}
                    style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  />
                  <TruncText
                    testID="settings-practice-layout-vp-example"
                    tooltip={layoutPreview().vp.ok ? tip(layoutPreview().vp.path ?? "") : undefined}
                    style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                    class={layoutPreview().vp.ok ? "text-secondary-foreground" : "text-destructive"}
                  >
                    {layoutPreview().vp.ok
                      ? formatExamplePath(layoutPreview().vp.path)
                      : (layoutPreview().vp.error ?? "")}
                  </TruncText>
                </View>
              </View>

              <View style={{ gap: SPACE[6] }}>
                <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                  {t("settings.practice.layoutChipsLabel")}
                </Text>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                  {PLACEHOLDER_CHIPS.map((chip) => (
                    <Button
                      testID={`settings-practice-chip-${chip}`}
                      onPress={() => insertPlaceholder(chip)}
                      class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                      style={{ height: CONTROL.sm, paddingHorizontal: SPACE[8], borderRadius: RADIUS.sm, justifyContent: "center", alignItems: "center", ...colorTransition() }}
                    >
                      <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                        {chip}
                      </Text>
                    </Button>
                  ))}
                </View>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("settings.practice.layoutHint")}
                </Text>
              </View>

              <View style={{ gap: SPACE[4] }}>
                <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {t("settings.practice.layoutSourceFile")}
                </Text>
                <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                  <Input
                    testID="settings-practice-source-file"
                    value={sourceFileDraft()}
                    placeholder="main.cpp"
                    autoCapitalize="none"
                    autoCorrect={false}
                    onFocus={() => activeField.set("source")}
                    onChange={(e) => sourceFileDraft.set(e.value)}
                    onSubmit={commitLayout}
                    class={INPUT_CLASS}
                    style={{ height: CONTROL.md, width: 220, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  />
                  <TruncText
                    testID="settings-practice-source-file-example"
                    style={{ flex: 1, numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                    class={layoutPreview().source_file.ok ? "text-secondary-foreground" : "text-destructive"}
                  >
                    {layoutPreview().source_file.ok
                      ? (layoutPreview().source_file.file ?? "")
                      : (layoutPreview().source_file.error ?? "")}
                  </TruncText>
                </View>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("settings.practice.layoutSourceFileHint")}
                </Text>
              </View>

              <View style={{ gap: SPACE[8] }}>
                <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
                  <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.practice.aliasesLabel")}
                  </Text>
                  <Btn
                    testID="settings-practice-aliases-reset"
                    variant="ghost"
                    label={t("settings.practice.aliasesReset")}
                    onPress={() => aliasesDraft.set({ ...DEFAULT_PLATFORM_ALIASES })}
                  />
                </View>
                <View style={{ gap: SPACE[6] }}>
                  {aliasEntries().map(([platform, shortName]) => (
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                      <Text
                        style={{ width: 120, fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-secondary-foreground"
                      >
                        {platform}
                      </Text>
                      <Input
                        testID={`settings-practice-alias-${platform}`}
                        value={shortName}
                        autoCapitalize="none"
                        autoCorrect={false}
                        onChange={(e) => setAliasValue(platform, e.value)}
                        class={INPUT_CLASS}
                        style={{ height: CONTROL.sm, flex: 1, maxWidth: 180, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                      />
                      <Btn
                        testID={`settings-practice-alias-remove-${platform}`}
                        variant="ghost"
                        icon="x"
                        onPress={() => removeAlias(platform)}
                      />
                    </View>
                  ))}
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], paddingTop: SPACE[2] }}>
                    <Input
                      testID="settings-practice-alias-new-platform"
                      value={newAliasPlatform()}
                      placeholder={t("settings.practice.aliasesPlatformPlaceholder")}
                      autoCapitalize="none"
                      autoCorrect={false}
                      onChange={(e) => newAliasPlatform.set(e.value)}
                      onSubmit={addAlias}
                      class={INPUT_CLASS}
                      style={{ height: CONTROL.sm, width: 140, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                    />
                    <Input
                      testID="settings-practice-alias-new-short"
                      value={newAliasShort()}
                      placeholder={t("settings.practice.aliasesShortPlaceholder")}
                      autoCapitalize="none"
                      autoCorrect={false}
                      onChange={(e) => newAliasShort.set(e.value)}
                      onSubmit={addAlias}
                      class={INPUT_CLASS}
                      style={{ height: CONTROL.sm, width: 120, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                    />
                    <Btn
                      testID="settings-practice-alias-add"
                      variant="ghost"
                      label={t("settings.practice.aliasesAdd")}
                      disabled={!newAliasPlatform().trim() || !newAliasShort().trim()}
                      onPress={addAlias}
                    />
                  </View>
                </View>
              </View>
            </View>
          </SectionRow>
        </If>

      </Section>

      <Section title={t("settings.practice.editorSectionTitle")}>
        <SectionRow
          first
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
            <Btn
              testID="env-editor-regen-btn"
              variant="primary"
              label={editorBusy() ? t("settings.env.editorGenerating") : t("settings.practice.editorConfigRegenerate")}
              disabled={editorBusy() || !effectiveTargetDir()}
              onPress={() => void handleEditorSetup("all")}
            />
          }
        >
          <Label
            text={t("settings.practice.editorConfigLabel")}
            hint={t("settings.practice.editorConfigHint")}
          />
        </SectionRow>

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
          <Label
            text={t("settings.practice.templateLabel")}
            hint={formatPracticeTemplateSubtitle(practiceSettings(), info().root)}
          />
        </SectionRow>
      </Section>
    </View>
  );
}
