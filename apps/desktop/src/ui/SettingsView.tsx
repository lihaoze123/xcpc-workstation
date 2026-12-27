// Grouped settings view: left category rail (workspace, layout, toolchain, accounts, extensions, …)
// paired with rounded cards on the right.

import {
  cleanup,
  Clipboard,
  computed,
  effect,
  Scroll,
  signal,
  Text,
  View,
} from "nsh";
import { Input, Switch } from "nsh/base";
import {
  Preview,
  type AboutInfoJs,
  type CliStatusJs,
  type JsonReportResultJs,
  type PluginsOverviewJs,
  type ToolchainStatusJs,
} from "xcpc-workstation/native";
import { BrandIcon } from "./BrandIcon";
import { AiSettingsPane } from "./ai/AiSettingsPane";
import { ErrorDisplay } from "./ErrorDisplay";
import { ExtensionsPane } from "./ExtensionsPane";
import { en, languagePref, locale, resolveLocalized, t, zhCN, type LanguagePref, type MessageKey } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { Btn, Chevron, createTransientFlag, DelayedSpinner, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "./kit";
import { practiceSettings } from "./practice/companionStore";
import { PracticePane } from "./practice/PracticeSettings";
import {
  SCHEDULE_REMINDER_OPTIONS,
  scheduleReminderMinutes,
  setScheduleReminderMinutes,
  type ScheduleReminderMinutes,
} from "./info/scheduleReminder";
import { Collapsible, GUTTER, Section, SectionRow } from "./layout";
import { abbreviateHome, pathBase } from "./logic";
import { AppMenu, MoreTrigger, type MenuEntry } from "./Menu";
import { OpenFolderButton } from "./OpenFolderButton";
import { DialogHeader, Modal } from "./Modal";
import { checkForUpdatesInteractive, isDevShell, setUpdateChannel, updateChannel, type UpdateChannel } from "./updater";
import {
  isOverridesBuiltin,
  OjAccountsCard,
  presentSyncReportToast,
  type ExtendedPluginSummary,
} from "./OjAccountsCard";
import { PluginTrustModal } from "./PluginTrustModal";
import { chevronTransition, colorTransition } from "./tokens";
import { ShortcutsList } from "./ShortcutsModal";
import {
  activeRevision,
  brandReplayOpen,
  cachedPluginsOverview,
  cancelInitPendingFolder,
  closeWorkspace,
  confirmInitPendingFolder,
  ensureToolchainLoaded,
  errorOf,
  globalLastSyncedAt,
  goSettings,
  hasWorkspace,
  info,
  loadPrefs,
  notifyPluginsChanged,
  openError,
  openGetMore,
  openRecent,
  pendingInitFolder,
  pluginsRevision,
  preview,
  quickStartPersonalWorkspace,
  refresh,
  refreshPluginsOverview,
  refreshToolchain,
  refreshWorkspaceProfile,
  removeRecentWorkspace,
  resetEditorTypography,
  selectThemePreset,
  setGlobalLastSyncedAt,
  settingsSection,
  spaceHidden,
  syncPrefsCache,
  toggleWorkspaceProfile,
  toolchainAdvancedOpen,
  toolchainState,
  updateAppearanceMode,
  updateEditorFontSize,
  updateEditorLigatures,
  updateEditorLineHeight,
  updateLanguagePref,
  workspaceVersion,
  type SettingsSection,
  type UiError,
} from "./store";
import { showErrorToast, showToast } from "./Toast";
import {
  editorialTemplates,
  encodeSingleOptionPatch,
  loadTemplatesCatalog,
  parsePluginTemplateRef,
  statementTemplates,
  type TemplateOptionMap,
} from "./templates";
import { ForkTemplateModal, InstallPresetModal, TemplateOptionsEditor, TemplatePicker } from "./TemplateOptionsEditor";
import {
  activeThemePreset,
  appearanceMode,
  DEFAULT_EDITOR_FONT_SIZE,
  DEFAULT_EDITOR_LIGATURES,
  DEFAULT_EDITOR_LINE_HEIGHT,
  editorFontSize,
  editorLigatures,
  editorLineHeight,
  hasCustomColorOverrides,
  MONO,
  THEME_PRESETS,
  token,
  uiFontSource,
  type AppearanceMode,
  type ThemePresetId,
} from "./theme";
import {
  customOverrideInputValue,
  dedupDetectedCompilers,
  hasInvalidCxxOverride,
  middleTruncatePath,
  normalizeCxxOverrideInput,
} from "./studio/buildLogic";

import { NavLayoutPane } from "./NavLayoutPane";
import { workspaceProfileStatus } from "./workspaceProfile";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, ICON_SIZE, LINE_HEIGHT, RADIUS, ROW, SPACE, TYPE } from "./tokens";
export interface SettingsNavItem {
  readonly id: SettingsSection;
  readonly labelKey: MessageKey;
  readonly icon: IconName;
}

export type SettingsNavGroupId = "workspace" | "practiceCode" | "accountsTools" | "preferences";

export interface SettingsNavGroup {
  readonly id: SettingsNavGroupId;
  readonly labelKey: MessageKey;
  readonly items: readonly SettingsNavItem[];
}

export const SETTINGS_NAV_GROUPS: readonly SettingsNavGroup[] = [
  {
    id: "workspace",
    labelKey: "settings.group.workspace",
    items: [
      { id: "workspace", labelKey: "settings.nav.workspace", icon: "folder" },
      { id: "navigation", labelKey: "settings.nav.navigation", icon: "compass" },
      { id: "layout", labelKey: "settings.nav.layout", icon: "fileText" },
    ],
  },
  {
    id: "practiceCode",
    labelKey: "settings.group.practiceCode",
    items: [
      { id: "practice", labelKey: "settings.nav.practice", icon: "flag" },
      { id: "toolchain", labelKey: "settings.nav.toolchain", icon: "terminal" },
    ],
  },
  {
    id: "accountsTools",
    labelKey: "settings.group.accountsTools",
    items: [
      { id: "accounts", labelKey: "settings.nav.accounts", icon: "circleUser" },
      { id: "extensions", labelKey: "settings.nav.extensions", icon: "package" },
      { id: "ai", labelKey: "settings.nav.ai", icon: "bot" },
    ],
  },
  {
    id: "preferences",
    labelKey: "settings.group.preferences",
    items: [
      { id: "appearance", labelKey: "settings.nav.appearance", icon: "palette" },
      { id: "shortcuts", labelKey: "settings.nav.shortcuts", icon: "keyboard" },
      { id: "about", labelKey: "settings.nav.about", icon: "info" },
    ],
  },
];

export function groupedSettingsNavItems(authoringHidden: boolean): readonly SettingsNavGroup[] {
  if (!authoringHidden) return SETTINGS_NAV_GROUPS;
  return SETTINGS_NAV_GROUPS.map((group) => ({
    ...group,
    items: group.items.filter((it) => it.id !== "layout"),
  })).filter((group) => group.items.length > 0);
}

export function orderedSettingsNavItems(authoringHidden: boolean): readonly SettingsNavItem[] {
  return groupedSettingsNavItems(authoringHidden).flatMap((g) => g.items);
}

export interface SettingsSearchEntry {
  readonly id: string;
  readonly section: SettingsSection;
  readonly labelKey: MessageKey;
  readonly keywords: readonly string[];
}

export const SETTINGS_SEARCH_ENTRIES: readonly SettingsSearchEntry[] = [
  // Workspace
  { id: "workspace-folder", section: "workspace", labelKey: "settings.workspace.title", keywords: ["workspace", "folder", "recent", "open", "close", "工作区", "文件夹", "目录", "最近"] },
  { id: "workspace-profile", section: "workspace", labelKey: "settings.workspace.profileLabel", keywords: ["profile", "xcpc", "git", "sync", "portable", "个人配置", "同步"] },
  // Navigation
  { id: "navigation-spaces", section: "navigation", labelKey: "settings.nav.navigation", keywords: ["navigation", "sidebar", "authoring", "training", "notes", "info", "snippets", "tools", "spaces", "reorder", "hide", "show", "导航", "侧栏", "出题", "训练", "笔记", "信息", "算法库", "工具", "空间", "排序", "隐藏", "显示"] },
  // Statement Layout
  { id: "layout-template", section: "layout", labelKey: "settings.layout.defaultTemplateTitle", keywords: ["statement", "layout", "template", "typst", "pdf", "editorial", "preamble", "题面", "版式", "模板", "题解", "排版"] },
  // Practice
  { id: "practice-companion", section: "practice", labelKey: "settings.practice.companionSwitch", keywords: ["competitive companion", "port", "10043", "capture", "browser", "接题", "端口", "监听"] },
  { id: "practice-root", section: "practice", labelKey: "settings.practice.rootLabel", keywords: ["practice", "root", "folder", "path", "layout", "做题", "目录", "路径"] },
  { id: "practice-editor", section: "practice", labelKey: "settings.practice.editorLabel", keywords: ["external editor", "vs code", "vscode", "cursor", "clion", "neovim", "nvim", "custom command", "外部编辑器", "编辑器"] },
  { id: "practice-editor-config", section: "practice", labelKey: "settings.practice.editorConfigLabel", keywords: ["vs code", "vscode", ".vscode", "clangd", "regenerate", "editor config", "编辑器配置", "重新生成"] },
  { id: "practice-template", section: "practice", labelKey: "settings.practice.templateLabel", keywords: ["main.cpp", "code template", "template", "代码模板", "模板"] },
  // Toolchain & Environment
  { id: "toolchain-compiler", section: "toolchain", labelKey: "settings.toolchain.title", keywords: ["compiler", "g++", "clang++", "cxx", "toolchain", "编译器", "工具链"] },
  { id: "toolchain-doctor", section: "toolchain", labelKey: "settings.env.doctorTitle", keywords: ["doctor", "environment", "pch", "precompiled", "gdb", "sanitizer", "环境检查", "预编译头", "调试"] },
  { id: "toolchain-mcp", section: "toolchain", labelKey: "settings.mcp.title", keywords: ["mcp", "cli", "xcpc", "command line", "terminal", "命令行", "终端"] },
  // Accounts
  { id: "accounts-oj", section: "accounts", labelKey: "settings.nav.accounts", keywords: ["account", "oj", "codeforces", "atcoder", "luogu", "nowcoder", "sync", "handle", "账号", "同步", "洛谷", "牛客"] },
  { id: "accounts-reminder", section: "accounts", labelKey: "settings.practice.scheduleReminderLabel", keywords: ["reminder", "contest", "schedule", "lead time", "notification", "赛程", "开赛提醒", "提醒", "提前时间", "通知"] },
  // Extensions
  { id: "extensions-plugins", section: "extensions", labelKey: "settings.nav.extensions", keywords: ["extension", "plugin", "repository", "mirror", "install", "扩展", "插件", "仓库", "镜像"] },
  { id: "extensions-lc", section: "extensions", labelKey: "settings.lc.title", keywords: ["library checker", "mirror", "local repo", "snippet", "verify", "算法库", "镜像", "本地仓库"] },
  // AI
  { id: "ai-assistant", section: "ai", labelKey: "settings.nav.ai", keywords: ["ai", "assistant", "llm", "model", "provider", "openai", "deepseek", "api key", "proxy", "助手", "模型", "服务商", "代理"] },
  { id: "ai-skills", section: "ai", labelKey: "settings.ai.skillsTitle", keywords: ["skills", "agent", "claude", "codex", "cursor", "技能"] },
  // Appearance
  { id: "appearance-theme", section: "appearance", labelKey: "settings.appearance.themeMode", keywords: ["appearance", "theme", "dark", "light", "color", "preset", "外观", "主题", "深色", "浅色", "配色"] },
  { id: "appearance-language", section: "appearance", labelKey: "settings.appearance.language", keywords: ["language", "locale", "english", "chinese", "语言", "中文", "英文"] },
  { id: "appearance-typography", section: "appearance", labelKey: "settings.nav.editor", keywords: ["font", "font size", "line height", "ligatures", "typography", "字体", "字号", "行高", "连字", "编辑器"] },
  // Shortcuts
  { id: "shortcuts-keys", section: "shortcuts", labelKey: "settings.nav.shortcuts", keywords: ["shortcut", "keybinding", "hotkey", "keyboard", "快捷键", "热键"] },
  // About
  { id: "about-version", section: "about", labelKey: "settings.nav.about", keywords: ["about", "version", "update", "channel", "stable", "preview", "nightly", "diagnostics", "license", "关于", "版本", "更新", "通道", "稳定版", "预览版", "诊断", "许可"] },
];

export function searchSettingsEntries(
  rawQuery: string,
  authoringHidden: boolean,
): readonly SettingsSearchEntry[] {
  const tokens = rawQuery
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
  if (tokens.length === 0) return [];
  const visibleItems = orderedSettingsNavItems(authoringHidden);
  const sectionLabelMap = new Map<SettingsSection, MessageKey>(
    visibleItems.map((it) => [it.id, it.labelKey]),
  );
  return SETTINGS_SEARCH_ENTRIES.filter((entry) => {
    const secLabelKey = sectionLabelMap.get(entry.section);
    if (!secLabelKey) return false;
    const haystack = [
      en[entry.labelKey],
      zhCN[entry.labelKey],
      en[secLabelKey],
      zhCN[secLabelKey],
      ...entry.keywords,
    ]
      .join(" ")
      .toLowerCase();
    return tokens.every((tok) => haystack.includes(tok));
  });
}

const NAV_ITEM_HEIGHT = CONTROL.lg;
const PRESET_SWATCH_SIZE = 18;

// 「跟随系统」 always comes first (P-5).
const APPEARANCE_OPTIONS: readonly { value: AppearanceMode; labelKey: MessageKey }[] = [
  { value: "system", labelKey: "settings.appearance.system" },
  { value: "light", labelKey: "settings.appearance.light" },
  { value: "dark", labelKey: "settings.appearance.dark" },
];

const LANGUAGE_OPTIONS: readonly { value: LanguagePref; label: () => string }[] = [
  { value: "system", label: () => t("settings.appearance.system") },
  { value: "zh-CN", label: () => "简体中文" },
  { value: "en", label: () => "English" },
];

const UPDATE_CHANNEL_OPTIONS: readonly { value: UpdateChannel; labelKey: MessageKey; descKey: MessageKey }[] = [
  { value: "stable", labelKey: "settings.about.channel.stable", descKey: "settings.about.channelDesc.stable" },
  { value: "preview", labelKey: "settings.about.channel.preview", descKey: "settings.about.channelDesc.preview" },
  { value: "nightly", labelKey: "settings.about.channel.nightly", descKey: "settings.about.channelDesc.nightly" },
];

const MIN_FONT_SIZE = 12;
const MAX_FONT_SIZE = 18;
const FONT_SIZE_STEP = 1;
const MIN_LINE_HEIGHT = 1.4;
const MAX_LINE_HEIGHT = 1.8;
const LINE_HEIGHT_STEP = 0.05;

export function readAboutInfo(): AboutInfoJs {
  try {
    return Preview.aboutInfo();
  } catch {
    return {
      version: "0.1.0",
      commit: "unknown",
      buildDate: "unknown",
      isDev: true,
      os: "unknown",
      arch: "unknown",
      fontSource: "unknown",
    };
  }
}

function formatVersion(version: string): string {
  return version.startsWith("v") ? version : `v${version}`;
}

function shortCommitOf(commit: string): string {
  const trimmed = commit.trim();
  if (!trimmed || trimmed.toLowerCase() === "unknown") return "";
  return trimmed.slice(0, 7);
}

/** Unified app version formatter shared by About page and Brand page footer (§2.7). */
export function formatAppVersion(about: Pick<AboutInfoJs, "version" | "commit" | "isDev">): string {
  const base = formatVersion(about.version);
  if (!about.isDev) return base;
  const shortCommit = shortCommitOf(about.commit);
  return shortCommit && shortCommit.toLowerCase() !== "dev"
    ? `${base}-dev (${shortCommit})`
    : `${base}-dev`;
}

function formatDiagnostics(about: AboutInfoJs): string {
  const commit = shortCommitOf(about.commit) || "unknown";
  return [
    `XCPC Workstation ${formatAppVersion(about)}`,
    `Commit: ${commit}`,
    `Build Date: ${about.buildDate}`,
    `Platform: ${about.os} (${about.arch})`,
    `Fonts: UI=${uiFontSource()}; Typesetting=${about.fontSource}`,
  ].join("\n");
}

/** A folder: its name over its path, with the full path on hover when it is cut off. */
function Folder(props: { path: string; note?: string }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
      <Icon name="folder" size="lg" />
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <TruncText
            style={{ numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }}
            class="text-foreground"
          >
            {pathBase(props.path)}
          </TruncText>
          {props.note && (
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
              {props.note}
            </Text>
          )}
        </View>
        <TruncText
          label={props.path}
          style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
          class="text-secondary-foreground"
        >
          {abbreviateHome(props.path)}
        </TruncText>
      </View>
    </View>
  );
}

/** Numeric stepper for editor font size and line height. */
function Stepper(props: {
  valueLabel: string;
  canDec: boolean;
  canInc: boolean;
  onDec: () => void;
  onInc: () => void;
  testIDPrefix?: string;
}) {
  return (
    <View
      style={{
        height: CONTROL.md,
        borderRadius: RADIUS.sm,
        borderWidth: 1,
        flexDirection: "row",
        alignItems: "center",
        paddingLeft: SPACE[2],
        paddingRight: SPACE[2],
        gap: SPACE[2],
      }}
      class="border-border bg-muted/50"
    >
      <IconBtn
        testID={props.testIDPrefix ? `${props.testIDPrefix}-dec` : undefined}
        icon="minus"
        size="sm"
        tooltip={tip(t("common.decrease"))}
        disabled={!props.canDec}
        onPress={props.onDec}
      />
      <Text
        style={{
          minWidth: 54,
          textAlign: "center",
          fontSize: FONT_SIZE.caption,
          lineHeight: LINE_HEIGHT.caption,
          fontVariant: ["tabular-nums"],
        }}
        class="text-foreground"
      >
        {props.valueLabel}
      </Text>
      <IconBtn
        testID={props.testIDPrefix ? `${props.testIDPrefix}-inc` : undefined}
        icon="plus"
        size="sm"
        tooltip={tip(t("common.increase"))}
        disabled={!props.canInc}
        onPress={props.onInc}
      />
    </View>
  );
}

// Keep a download in flight when the user switches settings panes.
const installingCli = signal(false);

async function installCli() {
  if (installingCli()) return;
  installingCli.set(true);
  try {
    const result = await preview.installCliAsync();
    if (!result.ok) throw new Error(result.error ?? undefined);
    showToast({ tone: "success", text: t("settings.mcp.installed") });
  } catch {
    showToast({
      tone: "issues",
      text: t("settings.mcp.installFailed"),
      action: {
        label: t("settings.mcp.manual"),
        run: () => Preview.openExternalUrl("https://github.com/lihaoze123/xcpc-workstation/releases"),
      },
    });
  } finally {
    installingCli.set(false);
  }
}

function WorkspacePane(props: { active: boolean }) {
  const revealError = signal<UiError | undefined>(undefined);
  const rev = activeRevision(() => props.active);
  const root = computed(() => info().root);

  const recent = computed(() => {
    void workspaceVersion();
    const cur = root();
    return preview.recentWorkspaces().filter((p) => p !== cur).slice(0, 5);
  });

  effect(() => {
    void workspaceVersion();
    void rev();
    revealError.set(undefined);
    if (props.active) {
      refreshWorkspaceProfile();
    }
  });

  const handleToggleWorkspaceProfile = (enabled: boolean) => {
    const res = toggleWorkspaceProfile(enabled);
    if (!res.ok) {
      showErrorToast(res, { context: t("settings.workspace.profileLabel") });
      return;
    }
    showToast({
      tone: "info",
      text: enabled ? t("settings.workspace.profileEnabledToast") : t("settings.workspace.profileDisabledToast"),
    });
  };

  const reveal = async () => {
    const res = await preview.revealInFolder(info().root);
    revealError.set(res.ok ? undefined : errorOf(res));
  };

  const sectionError = () => openError() ?? revealError();
  const clearErrors = () => {
    openError.set(undefined);
    revealError.set(undefined);
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      <Section title={t("settings.workspace.title")} description={t("settings.workspace.desc")}>
        <If
          when={Boolean(info().root)}
          else={
            <SectionRow
              first
              trailing={
                <Btn
                  label={t("brand.quickStart")}
                  variant="primary"
                  size="sm"
                  onPress={async () => {
                    const res = await quickStartPersonalWorkspace();
                    if (res.ok && res.hidAuthoring) {
                      showToast({ tone: "info", text: t("newWorkspace.authoringHiddenHint") });
                    }
                  }}
                />
              }
            >
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                {t("settings.workspace.noneOpen")}
              </Text>
            </SectionRow>
          }
        >
          <SectionRow
            first
            trailing={
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <Btn label={t("common.revealInFolder")} icon="folderOpen" onPress={() => void reveal()} />
                <Btn testID="settings-close-workspace" label={t("settings.workspace.close")} onPress={() => void closeWorkspace()} />
              </View>
            }
          >
            <Folder path={info().root} note={info().readOnly ? t("common.readOnly") : undefined} />
          </SectionRow>
        </If>
        <SectionRow
          trailing={
            <Switch
              testID="settings-workspace-profile-switch"
              checked={Boolean(root()) && workspaceProfileStatus().active}
              disabled={!root() || info().readOnly || workspaceProfileStatus().read_only}
              onChange={(e) => handleToggleWorkspaceProfile(e.checked)}
              trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
              thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.workspace.profileLabel")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.workspace.profileDesc")}
            </Text>
          </View>
        </SectionRow>
        <If when={Boolean(root()) && workspaceProfileStatus().active && workspaceProfileStatus().gitignore_ignores_xcpc}>
          <View
            testID="settings-workspace-profile-gitignore-hint"
            class="bg-muted/50"
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
              paddingLeft: SPACE[12],
              paddingRight: SPACE[12],
              paddingTop: SPACE[8],
              paddingBottom: SPACE[8],
              borderRadius: RADIUS.sm,
            }}
          >
            <Icon name="info" size="sm" tone="secondary-foreground" />
            <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.workspace.profileGitignoreHint")}
            </Text>
          </View>
        </If>
        <If when={recent().length > 0}>
          <View style={{ gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
              {t("settings.workspace.recent")}
            </Text>
            <View style={{ gap: SPACE[4] }}>
              <Each of={recent()} key={(p) => p}>
                {(path) => (
                  <View
                    class="hover:bg-muted"
                    style={{
                      height: 48,
                      paddingLeft: SPACE[8],
                      paddingRight: SPACE[6],
                      borderRadius: RADIUS.md,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[6],
                      ...colorTransition(),
                    }}
                  >
                    <View
                      onPress={() => void openRecent(path())}
                      class={`active:bg-accent ${FOCUS_RING}`}
                      style={{
                        flex: 1,
                        minWidth: 0,
                        height: "100%",
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[8],
                        borderRadius: RADIUS.sm,
                      }}
                    >
                      <View style={{ flex: 1, minWidth: 0 }}>
                        <Folder path={path()} />
                      </View>
                    </View>
                    <Btn
                      testID={`settings-remove-recent-${pathBase(path())}`}
                      icon="x"
                      variant="ghost"
                      size="sm"
                      tooltip={tip(t("settings.workspace.removeRecent"))}
                      onPress={() => removeRecentWorkspace(path())}
                    />
                  </View>
                )}
              </Each>
            </View>
          </View>
        </If>
        <If when={sectionError()}>
          <ErrorDisplay error={sectionError()} onDismiss={clearErrors} />
        </If>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8] }}>
          <OpenFolderButton testID="settings-workspace-open-folder" />
        </View>
      </Section>

      <Modal
        open={Boolean(pendingInitFolder())}
        onClose={cancelInitPendingFolder}
        width={420}
        testID="settings-init-non-empty-folder-modal"
      >
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader
            icon="folderPlus"
            title={t("dialog.initNonEmptyFolder.title")}
            description={t("dialog.initNonEmptyFolder.desc")}
          />
          <If when={Boolean(pendingInitFolder())}>
            <Text
              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-secondary-foreground"
            >
              {abbreviateHome(pendingInitFolder() ?? "")}
            </Text>
          </If>
          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn variant="outline" label={t("common.cancel")} onPress={cancelInitPendingFolder} />
            <Btn
              testID="settings-init-non-empty-folder-confirm"
              variant="primary"
              label={t("dialog.initNonEmptyFolder.confirm")}
              onPress={() => void confirmInitPendingFolder()}
            />
          </View>
        </View>
      </Modal>
    </View>
  );
}

export function NavigationPane() {
  return (
    <View testID="settings-navigation-pane" style={{ gap: SPACE[32] }}>
      <Section title={t("settings.nav.navigation")} description={t("settings.navLayout.desc")}>
        <NavLayoutPane />
      </Section>
    </View>
  );
}

function LayoutPane(props: { active: boolean }) {
  const err = signal<UiError | undefined>(undefined);
  const forkOpen = signal(false);
  const presetOpen = signal(false);
  const rev = activeRevision(() => props.active);

  const catalog = computed(() => {
    void rev();
    void workspaceVersion();
    return loadTemplatesCatalog();
  });

  const wsReadOnly = () => info().readOnly;
  const stmtTemplates = computed(() => statementTemplates(catalog()));
  const edTemplates = computed(() => editorialTemplates(catalog()));
  const tplId = () => catalog().default || "olymp-classic";
  const tplInfo = computed(() => catalog().templates.find((t) => t.id === tplId()));
  const stmtDefaultName = () => (tplInfo() ? resolveLocalized(tplInfo()!.name) || tplId() : tplId());
  const pluginRef = computed(() => parsePluginTemplateRef(tplId()));
  const isPluginTemplate = computed(() => tplInfo()?.source?.kind === "plugin");
  const canInstallMissingPreset = () => !tplInfo() && !pluginRef() && catalog().presets.some((p) => p.id === tplId());
  const wsOpts = computed<TemplateOptionMap>(() => catalog().workspaceOptions[tplId()] ?? {});
  const hasBookFields = computed(() => (tplInfo()?.schema.fields ?? []).some((f) => f.scope === "book"));
  const hasCustomOpts = computed(() => Object.keys(wsOpts()).length > 0);

  // Editorial template (optional; null = follow statement template)
  const edTplExplicit = () => catalog().defaultEditorial;
  const edTplId = () => edTplExplicit() || tplId();
  const edTplInfo = computed(() => catalog().templates.find((t) => t.id === edTplId()));
  const edPluginRef = computed(() => (edTplExplicit() ? parsePluginTemplateRef(edTplExplicit()!) : null));
  const isEdPluginTemplate = computed(() => !!edTplExplicit() && edTplInfo()?.source?.kind === "plugin");
  const hasDistinctEditorial = () => !!edTplExplicit() && edTplExplicit() !== tplId();
  const edWsOpts = computed<TemplateOptionMap>(() => (hasDistinctEditorial() ? (catalog().workspaceOptions[edTplId()] ?? {}) : {}));
  const hasEdBookFields = computed(() => hasDistinctEditorial() && (edTplInfo()?.schema.fields ?? []).some((f) => f.scope === "book"));
  const hasEdCustomOpts = computed(() => Object.keys(edWsOpts()).length > 0);

  const apply = (res: { ok: boolean; code?: string | null; error?: string | null }, ctx: string) => {
    err.set(errorOf(res, ctx));
    if (res.ok) refresh();
  };

  const ejectEditorialPluginTemplate = () => {
    const src = edTplInfo()?.source;
    if (src?.kind !== "plugin" || typeof preview.ejectPluginTemplate !== "function") return;
    const res = preview.ejectPluginTemplate(src.plugin_id, src.template_id, null);
    if (!res.ok) {
      err.set(errorOf(res, t("ctx.ejectPluginTemplate")));
      return;
    }
    try {
      const parsed = res.reportJson ? (JSON.parse(res.reportJson) as { name?: string }) : {};
      if (parsed.name) {
        apply(preview.updateWorkspaceEditorialTemplate(parsed.name, false, null), t("ctx.switchDefaultTemplate"));
      } else {
        refresh();
      }
    } catch {
      refresh();
    }
  };

  const resetAllEdOpts = () => {
    const keys = Object.keys(edWsOpts());
    if (keys.length === 0) return;
    const clearMap: Record<string, null> = {};
    for (const k of keys) clearMap[k] = null;
    apply(
      preview.updateWorkspaceEditorialTemplate(null, false, JSON.stringify({ [edTplId()]: clearMap })),
      t("ctx.restoreDefaultLayout"),
    );
  };

  const ejectCurrentPluginTemplate = () => {
    const src = tplInfo()?.source;
    if (src?.kind !== "plugin" || typeof preview.ejectPluginTemplate !== "function") return;
    const res = preview.ejectPluginTemplate(src.plugin_id, src.template_id, null);
    if (!res.ok) {
      err.set(errorOf(res, t("ctx.ejectPluginTemplate")));
      return;
    }
    try {
      const parsed = res.reportJson ? (JSON.parse(res.reportJson) as { name?: string }) : {};
      if (parsed.name) {
        apply(preview.updateWorkspaceTemplate(parsed.name, false, null), t("ctx.switchDefaultTemplate"));
      } else {
        refresh();
      }
    } catch {
      refresh();
    }
  };

  const resetAllOpts = () => {
    const keys = Object.keys(wsOpts());
    if (keys.length === 0) return;
    const clearMap: Record<string, null> = {};
    for (const k of keys) clearMap[k] = null;
    apply(
      preview.updateWorkspaceTemplate(null, false, JSON.stringify({ [tplId()]: clearMap })),
      t("ctx.restoreDefaultLayout"),
    );
  };

  const stmtMoreEntries = (): MenuEntry[] => {
    const items: MenuEntry[] = [
      { id: "preset", label: t("settings.layout.addFromPreset"), icon: "plus" },
    ];
    if (tplInfo() && !isPluginTemplate()) {
      items.push(
        { id: "edit", label: t("settings.layout.editTemplate"), icon: "filePenLine" },
        { id: "fork", label: t("settings.layout.forkTemplate"), icon: "copy" },
      );
    } else if (isPluginTemplate()) {
      items.push({ id: "eject", label: t("template.ejectToWorkspace"), icon: "copy" });
    }
    items.push(
      { separator: true, id: "sep-preamble" },
      { id: "preamble", label: t("settings.layout.preamble"), icon: "code" },
    );
    return items;
  };

  const editorialMoreEntries = (): MenuEntry[] => {
    if (!hasDistinctEditorial() || !edTplInfo()) return [];
    if (isEdPluginTemplate()) {
      return [{ id: "eject", label: t("template.ejectToWorkspace"), icon: "copy" }];
    }
    return [{ id: "edit", label: t("settings.layout.editTemplate"), icon: "filePenLine" }];
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      <Section
        title={t("settings.layout.defaultTemplateTitle")}
        description={t("settings.layout.defaultTemplateDesc")}
      >
        <View style={{ paddingTop: SPACE[8], gap: SPACE[12] }}>
          <TemplatePicker
            templates={stmtTemplates()}
            value={tplId()}
            width={240}
            hideLabel
            readOnly={wsReadOnly()}
            onChange={(nextId) => apply(preview.updateWorkspaceTemplate(nextId, false, null), t("ctx.switchDefaultTemplate"))}
            onAddFromPreset={!wsReadOnly() ? () => presetOpen.set(true) : undefined}
            trailing={
              !wsReadOnly() ? (
                <AppMenu
                  align="start"
                  entries={stmtMoreEntries()}
                  onSelect={(id) => {
                    if (id === "preset") presetOpen.set(true);
                    else if (id === "edit") void preview.openTemplateFile(tplId()).then((res) => !res.ok && err.set(errorOf(res, t("ctx.openTemplateFile"))));
                    else if (id === "fork") forkOpen.set(true);
                    else if (id === "eject") ejectCurrentPluginTemplate();
                    else if (id === "preamble") void preview.openPreambleFile().then((res) => !res.ok && err.set(errorOf(res, t("ctx.openPreambleFile"))));
                  }}
                  trigger={<MoreTrigger testID="layout-template-more" />}
                />
              ) : undefined
            }
          />
          <If when={!tplInfo()}>
            <View class="border border-border bg-muted/40" style={{ borderRadius: RADIUS.md, padding: SPACE[12], gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Icon name="triangleAlert" size="sm" tone="destructive" />
                <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {pluginRef()
                    ? t("template.missingPluginTitle", { pluginId: pluginRef()!.pluginId })
                    : t("settings.layout.missingTemplateTitle", { id: tplId() })}
                </Text>
              </View>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {pluginRef()
                  ? t("template.missingPluginDesc", { pluginId: pluginRef()!.pluginId })
                  : t("settings.layout.missingTemplateDesc")}
              </Text>
              <If when={!wsReadOnly()}>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6], paddingTop: SPACE[2] }}>
                  <If
                    when={!!pluginRef()}
                    else={
                      <If
                        when={canInstallMissingPreset()}
                        else={
                          <Btn
                            variant="outline"
                            label={t("settings.layout.addFromPreset")}
                            icon="plus"
                            onPress={() => presetOpen.set(true)}
                          />
                        }
                      >
                        <Btn
                          variant="outline"
                          label={t("settings.layout.installFromPreset")}
                          icon="plus"
                          onPress={() => apply(preview.installPresetTemplate(tplId(), tplId()), t("ctx.installPresetTemplate"))}
                        />
                      </If>
                    }
                  >
                    <Btn
                      variant="outline"
                      label={t("getMore.title.template")}
                      icon="download"
                      onPress={() => openGetMore("template")}
                    />
                  </If>
                </View>
              </If>
            </View>
          </If>
        </View>
      </Section>

      <If when={hasBookFields()}>
        <Section
          title={t("settings.layout.defaultParamsTitle")}
          description={t("settings.layout.defaultParamsDesc")}
          trailing={
            <If when={!wsReadOnly() && hasCustomOpts()}>
              <Btn label={t("common.restoreDefault")} icon="rotateCcw" variant="ghost" onPress={resetAllOpts} />
            </If>
          }
        >
          <View style={{ paddingTop: SPACE[8] }}>
            <TemplateOptionsEditor
              ownerKey={`workspace:${info().root}:${tplId()}`}
              template={tplInfo()}
              scope="book"
              baseValues={{}}
              overrideValues={wsOpts()}
              fonts={catalog().fonts}
              readOnly={wsReadOnly()}
              restoreTooltip={t("common.restoreTemplateDefault")}
              onChange={(key, value) =>
                apply(
                  preview.updateWorkspaceTemplate(null, false, encodeSingleOptionPatch(tplId(), key, value)),
                  t("ctx.updateDefaultLayout"),
                )
              }
            />
          </View>
        </Section>
      </If>

      <Section
        title={t("settings.layout.editorialTemplateTitle")}
        description={t("settings.layout.editorialTemplateDesc")}
      >
        <View style={{ paddingTop: SPACE[8], gap: SPACE[12] }}>
          <TemplatePicker
            templates={edTemplates()}
            value={edTplId()}
            width={240}
            hideLabel
            testId="editorial-template-picker"
            followLabel={t("template.followStatementNamed", { name: stmtDefaultName() })}
            following={!edTplExplicit()}
            onFollow={() => apply(preview.updateWorkspaceEditorialTemplate(null, true, null), t("ctx.switchDefaultTemplate"))}
            readOnly={wsReadOnly()}
            onChange={(nextId) => apply(preview.updateWorkspaceEditorialTemplate(nextId, false, null), t("ctx.switchDefaultTemplate"))}
            trailing={
              !wsReadOnly() && editorialMoreEntries().length > 0 ? (
                <AppMenu
                  align="start"
                  entries={editorialMoreEntries()}
                  onSelect={(id) => {
                    if (id === "edit") void preview.openTemplateFile(edTplId()).then((res) => !res.ok && err.set(errorOf(res, t("ctx.openTemplateFile"))));
                    else if (id === "eject") ejectEditorialPluginTemplate();
                  }}
                  trigger={<MoreTrigger testID="layout-editorial-more" />}
                />
              ) : undefined
            }
          />
          <If when={!!edTplExplicit() && !edTplInfo()}>
            <View class="border border-border bg-muted/40" style={{ borderRadius: RADIUS.md, padding: SPACE[12], gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Icon name="triangleAlert" size="sm" tone="destructive" />
                <Text style={{ flex: 1, fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {edPluginRef()
                    ? t("template.missingPluginTitle", { pluginId: edPluginRef()!.pluginId })
                    : t("settings.layout.missingTemplateTitle", { id: edTplId() })}
                </Text>
              </View>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {edPluginRef()
                  ? t("template.missingPluginDesc", { pluginId: edPluginRef()!.pluginId })
                  : t("settings.layout.missingTemplateDesc")}
              </Text>
              <If when={!wsReadOnly() && !!edPluginRef()}>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6], paddingTop: SPACE[2] }}>
                  <Btn
                    variant="outline"
                    label={t("getMore.title.template")}
                    icon="download"
                    onPress={() => openGetMore("template")}
                  />
                </View>
              </If>
            </View>
          </If>
        </View>
      </Section>

      <If when={hasEdBookFields()}>
        <Section
          title={t("settings.layout.editorialParamsTitle")}
          description={t("settings.layout.editorialParamsDesc")}
          trailing={
            <If when={!wsReadOnly() && hasEdCustomOpts()}>
              <Btn label={t("common.restoreDefault")} icon="rotateCcw" variant="ghost" onPress={resetAllEdOpts} />
            </If>
          }
        >
          <View style={{ paddingTop: SPACE[8] }}>
            <TemplateOptionsEditor
              ownerKey={`workspace-editorial:${info().root}:${edTplId()}`}
              template={edTplInfo()}
              scope="book"
              baseValues={{}}
              overrideValues={edWsOpts()}
              fonts={catalog().fonts}
              readOnly={wsReadOnly()}
              restoreTooltip={t("common.restoreTemplateDefault")}
              onChange={(key, value) =>
                apply(
                  preview.updateWorkspaceEditorialTemplate(null, false, encodeSingleOptionPatch(edTplId(), key, value)),
                  t("ctx.updateDefaultLayout"),
                )
              }
            />
          </View>
        </Section>
      </If>

      <ErrorDisplay error={err()} slot onDismiss={() => err.set(undefined)} />

      <ForkTemplateModal
        open={forkOpen()}
        sourceId={tplId()}
        sourceName={tplInfo() ? resolveLocalized(tplInfo()!.name) || tplId() : tplId()}
        existingIds={catalog().templates.map((t) => t.id)}
        onCreated={(newId) => apply(preview.updateWorkspaceTemplate(newId, false, null), t("ctx.switchDefaultTemplate"))}
        onClose={() => forkOpen.set(false)}
      />

      <InstallPresetModal
        open={presetOpen()}
        presets={catalog().presets}
        existingIds={catalog().templates.map((t) => t.id)}
        initialTargetName={!tplInfo() ? tplId() : undefined}
        onInstalled={(installedId) => apply(preview.updateWorkspaceTemplate(installedId, false, null), t("ctx.switchDefaultTemplate"))}
        onClose={() => presetOpen.set(false)}
      />
    </View>
  );
}

const EMPTY_TOOLCHAIN: ToolchainStatusJs = {
  active: null,
  overridePath: null,
  compilers: [],
  installGuide: "",
  installCommands: [],
};

export type EnvCheckStatus = "ok" | "warn" | "missing";
export type EnvFixAction = "build_pch" | "setup_editor" | "configure_compiler";

export interface EnvInstallCommand {
  label: string;
  command: string;
}

export interface EnvCheckItem {
  id: string;
  title: string;
  status: EnvCheckStatus;
  summary: string;
  detail?: string;
  install_commands: EnvInstallCommand[];
  fix_action?: EnvFixAction;
}

export interface EnvDoctorReport {
  overall: EnvCheckStatus;
  ok_count: number;
  warn_count: number;
  missing_count: number;
  checks: EnvCheckItem[];
}

export interface PchSpec {
  std: string;
  define_local: boolean;
  sanitize: boolean;
  extra_flags: string[];
}

export interface PchEntry {
  fingerprint: string;
  include_dir: string;
  gch_path: string;
  size_bytes: number;
  valid: boolean;
}

export interface PchStatusReport {
  cache_dir: string;
  active_compiler?: { name: string; version: string; path: string };
  spec: PchSpec;
  expected_fingerprint?: string;
  ready: boolean;
  active_entry?: PchEntry;
  entries: PchEntry[];
  total_size_bytes: number;
}

export interface PchBuildResult {
  fingerprint: string;
  include_dir: string;
  gch_path: string;
  rebuilt: boolean;
  size_bytes: number;
  duration_ms: number;
}

export interface PchCleanResult {
  removed_count: number;
  freed_bytes: number;
  removed_fingerprints: string[];
}

export type EditorFileStatus = "created" | "updated" | "unchanged";

export interface EditorFileReport {
  path: string;
  relative_path: string;
  status: EditorFileStatus;
}

export interface EditorSetupReport {
  target_dir: string;
  target: string;
  compiler_path?: string;
  gdb_path?: string;
  std: string;
  snippets_dir?: string;
  files: EditorFileReport[];
}

export interface ToolchainPaneEnvService {
  envDoctor?: (targetDir?: string | null, companionPort?: number | null) => Promise<JsonReportResultJs>;
  envPchStatus?: () => Promise<JsonReportResultJs>;
  envPchBuild?: (force: boolean) => Promise<JsonReportResultJs>;
  envPchClean?: (fingerprint?: string | null) => Promise<JsonReportResultJs>;
  envSetup?: (targetDir?: string | null, editor?: string | null) => Promise<JsonReportResultJs>;
  pickFolder?: (labels?: { title?: string }) => Promise<{ cancelled: boolean; path: string }>;
  workspaceRoot?: () => string;
}

export interface ToolchainPaneProps {
  active?: boolean;
  envService?: ToolchainPaneEnvService;
  skipAutoLoad?: boolean;
}

function formatByteSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatCppStdLabel(std: string): string {
  if (std === "cpp17") return "C++17";
  if (std === "cpp23") return "C++23";
  return "C++20";
}

function parseJsonReport<T>(res: JsonReportResultJs): { ok: true; data: T } | { ok: false; error: string } {
  if (!res.ok || !res.reportJson) {
    return { ok: false, error: res.error ?? "unknown error" };
  }
  try {
    return { ok: true, data: JSON.parse(res.reportJson) as T };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

function doctorStatusIcon(status: EnvCheckStatus): { name: IconName; tone: "chart-2" | "chart-4" | "destructive" } {
  if (status === "ok") return { name: "circleCheck", tone: "chart-2" };
  if (status === "warn") return { name: "triangleAlert", tone: "chart-4" };
  return { name: "circleAlert", tone: "destructive" };
}

export function ToolchainPane(props: ToolchainPaneProps = {}) {
  const status = signal<ToolchainStatusJs>(toolchainState() ?? EMPTY_TOOLCHAIN);
  const compilers = computed(() => dedupDetectedCompilers(status().compilers, status().active));
  const draft = signal(customOverrideInputValue(status().overridePath, compilers()));
  const redetected = createTransientFlag(1400);
  const overrideApplied = createTransientFlag(1500);
  const compileSaved = createTransientFlag(1500);

  const initialPrefs = loadPrefs();
  const savedCppStd = signal<string>(initialPrefs.defaultCppStd ?? "c++20");
  const savedDefineLocal = signal<boolean>(initialPrefs.defineLocal ?? true);
  const savedExtraFlags = signal<string>((initialPrefs.extraCompileFlags ?? []).join(" "));
  const draftCppStd = signal<string>(savedCppStd());
  const draftDefineLocal = signal<boolean>(savedDefineLocal());
  const draftExtraFlags = signal<string>(savedExtraFlags());
  const compileError = signal<string | null>(null);

  const cppStdItems = [
    { value: "c++17", label: "C++17" },
    { value: "c++20", label: "C++20" },
    { value: "c++23", label: "C++23" },
  ];

  const dirtyCompileDefaults = () =>
    draftCppStd() !== savedCppStd() ||
    draftDefineLocal() !== savedDefineLocal() ||
    draftExtraFlags().trim() !== savedExtraFlags().trim();

  const saveCompileDefaults = () => {
    compileError.set(null);
    const res = preview.setCompileDefaults(draftCppStd(), draftDefineLocal(), draftExtraFlags());
    const parsed = parseJsonReport<{
      default_cpp_std?: string | null;
      define_local: boolean;
      extra_compile_flags: string[];
    }>(res);
    if (!parsed.ok) {
      compileError.set(t("settings.toolchain.compileFlagsInvalid"));
      return;
    }
    const nextStd = parsed.data.default_cpp_std ?? "c++20";
    const nextLocal = parsed.data.define_local;
    const nextFlags = parsed.data.extra_compile_flags ?? [];
    savedCppStd.set(nextStd);
    savedDefineLocal.set(nextLocal);
    savedExtraFlags.set(nextFlags.join(" "));
    draftCppStd.set(nextStd);
    draftDefineLocal.set(nextLocal);
    draftExtraFlags.set(nextFlags.join(" "));
    syncPrefsCache({
      defaultCppStd: parsed.data.default_cpp_std ?? null,
      defineLocal: nextLocal,
      extraCompileFlags: nextFlags,
    });
    compileSaved.trigger();
    void runDoctor(false);
  };

  if (!props.skipAutoLoad) {
    ensureToolchainLoaded();
  }
  effect(() => {
    const next = toolchainState();
    if (!next) return;
    status.set(next);
    const deduped = dedupDetectedCompilers(next.compilers, next.active);
    draft.set(customOverrideInputValue(next.overridePath, deduped));
  });

  const envDoctorCall =
    props.envService?.envDoctor ??
    ((targetDir?: string | null, companionPort?: number | null) =>
      preview.envDoctorAsync(targetDir ?? null, companionPort ?? null));
  const envPchBuildCall = props.envService?.envPchBuild ?? ((force: boolean) => preview.envPchBuildAsync(force));
  const envPchCleanCall =
    props.envService?.envPchClean ?? ((fingerprint?: string | null) => preview.envPchCleanAsync(fingerprint ?? null));
  const getWorkspaceRoot = props.envService?.workspaceRoot ?? (() => practiceSettings()?.root ?? info().root);

  const doctorReport = signal<EnvDoctorReport | null>(null);
  const doctorError = signal<string | null>(null);
  const doctorBusy = signal(false);
  const doctorRefreshed = createTransientFlag(1400);
  /** Healthy checks stay folded behind 「查看全部」. */
  const doctorShowAll = signal(false);

  const pchBuilding = signal(false);
  const pchCleaning = signal(false);
  const pchBusy = () => pchBuilding() || pchCleaning();

  const copied = createTransientFlag();
  const pathCopied = createTransientFlag();
  const cli = signal<CliStatusJs | undefined>(undefined);
  const showJson = signal(false);
  const wsRoot = computed(() => info().root);
  const wsReadOnly = computed(() => info().readOnly);
  const cliSnippet = () => cli()?.snippet ?? "";

  effect(() => {
    void wsRoot();
    void wsReadOnly();
    if (props.skipAutoLoad || props.active === false) return;
    if (typeof preview.cliStatusAsync !== "function") return;
    const installing = installingCli();
    let cancelled = false;
    cleanup(() => { cancelled = true; });
    if (installing) return;
    cli.set(undefined);
    copied.clear();
    pathCopied.clear();
    void preview.cliStatusAsync().then((st) => {
      if (!cancelled) cli.set(st);
    }).catch(() => {
      if (!cancelled) cli.set({ path: "", snippet: "", needsUpdate: false });
    });
  });

  const copyCli = (value: string, flag: typeof copied) => {
    if (!value) return;
    void Clipboard.writeText(value).then(() => flag.trigger()).catch(() => {
      showToast({ tone: "issues", text: t("settings.mcp.copyFailed") });
    });
  };

  const effectiveTargetDir = (): string | null => getWorkspaceRoot().trim() || null;

  let alive = true;
  cleanup(() => {
    alive = false;
  });

  const runDoctor = async (interactive: boolean) => {
    if (doctorBusy()) return;
    doctorBusy.set(true);
    try {
      const res = await envDoctorCall(effectiveTargetDir(), null);
      if (!alive) return;
      const parsed = parseJsonReport<EnvDoctorReport>(res);
      if (parsed.ok) {
        doctorReport.set(parsed.data);
        doctorError.set(null);
        if (interactive) doctorRefreshed.trigger();
      } else {
        doctorError.set(parsed.error);
      }
    } catch (err) {
      if (!alive) return;
      doctorError.set(err instanceof Error ? err.message : String(err));
    } finally {
      if (alive) doctorBusy.set(false);
    }
  };

  const handlePchBuild = async (force: boolean) => {
    if (pchBusy()) return;
    pchBuilding.set(true);
    try {
      const res = await envPchBuildCall(force);
      if (!alive) return;
      const parsed = parseJsonReport<PchBuildResult>(res);
      if (parsed.ok) {
        showToast({
          tone: "success",
          text: t("settings.env.pchBuildSuccess", {
            size: formatByteSize(parsed.data.size_bytes),
            ms: String(parsed.data.duration_ms),
          }),
        });
        await runDoctor(false);
      } else {
        showErrorToast(parsed, { context: t("settings.env.pchBuildContext") });
      }
    } catch (err) {
      if (!alive) return;
      showErrorToast(err, { context: t("settings.env.pchBuildContext") });
    } finally {
      if (alive) pchBuilding.set(false);
    }
  };

  const handlePchClean = async () => {
    if (pchBusy()) return;
    pchCleaning.set(true);
    try {
      const res = await envPchCleanCall(null);
      if (!alive) return;
      const parsed = parseJsonReport<PchCleanResult>(res);
      if (parsed.ok) {
        showToast({
          tone: "success",
          text: t("settings.env.pchCleanSuccess", {
            count: String(parsed.data.removed_count),
            size: formatByteSize(parsed.data.freed_bytes),
          }),
        });
        await runDoctor(false);
      } else {
        showErrorToast(parsed, { context: t("settings.env.pchCleanContext") });
      }
    } catch (err) {
      if (!alive) return;
      showErrorToast(err, { context: t("settings.env.pchCleanContext") });
    } finally {
      if (alive) pchCleaning.set(false);
    }
  };

  if (!props.skipAutoLoad) {
    void runDoctor(false);
  }

  const syncFromStatus = (next: ToolchainStatusJs) => {
    status.set(next);
    toolchainState.set(next);
    syncPrefsCache({ cxxOverride: next.overridePath ?? null });
    const deduped = dedupDetectedCompilers(next.compilers, next.active);
    draft.set(customOverrideInputValue(next.overridePath, deduped));
  };

  const redetect = () => {
    syncFromStatus(refreshToolchain());
    redetected.trigger();
    void runDoctor(false);
  };

  const applyOverride = () => {
    const normalized = normalizeCxxOverrideInput(draft());
    const next = preview.setCxxOverride(normalized);
    syncFromStatus(next);
    if (!next.error) {
      overrideApplied.trigger();
      void runDoctor(false);
    }
  };

  const clearOverride = () => {
    syncFromStatus(preview.setCxxOverride(null));
    void runDoctor(false);
  };

  const selectCompiler = (path: string) => {
    syncFromStatus(preview.setCxxOverride(path));
    void runDoctor(false);
  };

  const invalidOverride = () => hasInvalidCxxOverride(status());
  const currentCustomVal = () => customOverrideInputValue(status().overridePath, compilers());
  const dirtyDraft = () => (normalizeCxxOverrideInput(draft()) ?? "") !== currentCustomVal();

  return (
    <View testID="settings-toolchain-pane" style={{ gap: SPACE[32] }}>
      <Section
        title={t("settings.toolchain.title")}
        description={t("settings.toolchain.desc")}
        trailing={
          <Btn
            testID="toolchain-redetect-btn"
            label={redetected.active() ? t("settings.toolchain.refreshed") : t("settings.toolchain.redetect")}
            icon={redetected.active() ? "check" : "refreshCw"}
            style={{ minWidth: 96 }}
            onPress={redetect}
          />
        }
      >
        <If
          when={compilers().length > 0}
          else={
            <SectionRow first>
              <View style={{ gap: SPACE[2] }}>
                <Text testID="toolchain-not-found" style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {t("settings.toolchain.notFound")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                  {t("settings.toolchain.noDetected")}
                </Text>
              </View>
            </SectionRow>
          }
        >
          <Each of={compilers()} key={(c) => c.path}>
            {(compiler, idx) => {
              const isActive = () => status().active?.path === compiler().path;
              return (
                <SectionRow
                  first={idx() === 0}
                  trailing={
                    isActive() ? (
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                        <Icon name="check" size="sm" tone="secondary-foreground" />
                        <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                          {t("settings.toolchain.active")}
                        </Text>
                        <If when={Boolean(status().overridePath) && idx() > 0}>
                          <Btn label={t("settings.toolchain.clearOverride")} variant="ghost" onPress={clearOverride} />
                        </If>
                      </View>
                    ) : (
                      <Btn
                        testID={`toolchain-use-${compiler().name}`}
                        label={t("settings.toolchain.useCompiler")}
                        onPress={() => selectCompiler(compiler().path)}
                      />
                    )
                  }
                >
                  <View style={{ minWidth: 0, gap: SPACE[2] }}>
                    <Text
                      testID={isActive() ? "toolchain-active-name" : undefined}
                      style={{ fontSize: FONT_SIZE.strong, fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular }}
                      class="text-foreground"
                    >
                      {compiler().name}
                    </Text>
                    <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                      {compiler().version}
                    </Text>
                    <TruncText
                      tooltip={tip(compiler().path)}
                      style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
                      class="text-secondary-foreground"
                    >
                      {middleTruncatePath(compiler().path, 42)}
                    </TruncText>
                  </View>
                </SectionRow>
              );
            }}
          </Each>
        </If>

        <SectionRow>
          <View style={{ gap: SPACE[8] }}>
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.toolchain.customPathLabel")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {t("settings.toolchain.overrideDesc")}
              </Text>
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Input
                testID="toolchain-override-input"
                value={draft()}
                placeholder={t("settings.toolchain.overridePlaceholder")}
                autoCapitalize="none"
                autoCorrect={false}
                onChange={(e) => draft.set(e.value)}
                onSubmit={applyOverride}
                class="flex-1 h-8 px-2.5 rounded-md border border-border bg-card text-[13px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors"
                style={{ fontFamily: MONO }}
              />
              <Btn
                testID="toolchain-override-save"
                label={overrideApplied.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                icon={overrideApplied.active() ? "check" : undefined}
                variant={dirtyDraft() && !overrideApplied.active() ? "primary" : "outline"}
                disabled={!dirtyDraft() && !overrideApplied.active()}
                style={{ minWidth: 72 }}
                onPress={applyOverride}
              />
              <If when={Boolean(currentCustomVal())}>
                <Btn testID="toolchain-override-clear" label={t("settings.toolchain.clearOverride")} onPress={clearOverride} />
              </If>
            </View>
            <If when={Boolean(status().error) || invalidOverride()}>
              <Text testID="toolchain-override-invalid" style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-destructive">
                {status().error ?? t("settings.toolchain.overrideInvalid", { path: status().overridePath ?? "" })}
              </Text>
            </If>
          </View>
        </SectionRow>

        <SectionRow>
          <View testID="toolchain-compile-defaults" style={{ gap: SPACE[12] }}>
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.toolchain.compileDefaultsTitle")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {t("settings.toolchain.compileDefaultsDesc")}
              </Text>
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
              <Text style={{ fontSize: FONT_SIZE.body }} class="text-foreground">
                {t("settings.toolchain.defaultStdLabel")}
              </Text>
              <Segmented
                items={cppStdItems}
                value={draftCppStd()}
                onChange={(v) => {
                  draftCppStd.set(v);
                  compileError.set(null);
                }}
                itemWidth={68}
              />
            </View>
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
              <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                <Text style={{ fontSize: FONT_SIZE.body }} class="text-foreground">
                  {t("settings.toolchain.defineLocalLabel")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("settings.toolchain.defineLocalDesc")}
                </Text>
              </View>
              <Switch
                testID="toolchain-define-local-switch"
                checked={draftDefineLocal()}
                onChange={(e) => {
                  draftDefineLocal.set(e.checked);
                  compileError.set(null);
                }}
              />
            </View>
            <View style={{ gap: SPACE[6] }}>
              <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                {t("settings.toolchain.extraFlagsLabel")}
              </Text>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <Input
                  testID="toolchain-extra-flags-input"
                  value={draftExtraFlags()}
                  placeholder={t("settings.toolchain.extraFlagsPlaceholder")}
                  autoCapitalize="none"
                  autoCorrect={false}
                  onChange={(e) => {
                    draftExtraFlags.set(e.value);
                    compileError.set(null);
                  }}
                  onSubmit={saveCompileDefaults}
                  class="flex-1 h-8 px-2.5 rounded-md border border-border bg-card text-[13px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors"
                  style={{ fontFamily: MONO }}
                />
                <Btn
                  testID="toolchain-compile-defaults-save"
                  label={compileSaved.active() ? t("settings.toolchain.compileDefaultsSaved") : t("settings.toolchain.saveCompileDefaults")}
                  icon={compileSaved.active() ? "check" : undefined}
                  variant="outline"
                  disabled={!dirtyCompileDefaults() && !compileSaved.active()}
                  style={{ minWidth: 72 }}
                  onPress={saveCompileDefaults}
                />
              </View>
            </View>
            <If when={Boolean(compileError())}>
              <Text testID="toolchain-compile-defaults-error" style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-destructive">
                {compileError() ?? ""}
              </Text>
            </If>
          </View>
        </SectionRow>
      </Section>

      <If when={!status().active}>
        <Section title={t("settings.toolchain.installTitle")} description={t("settings.toolchain.installDesc")}>
          <Each of={status().installCommands} key={(c) => c.label}>
            {(c, idx) => (
              <SectionRow first={idx() === 0}>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                    {c().label}
                  </Text>
                  <CopyableCommand command={c().command} />
                </View>
              </SectionRow>
            )}
          </Each>
        </Section>
      </If>

      {/* Environment Check (local C++ readiness) */}
      <View testID="env-doctor-section">
        <Section
          title={t("settings.env.doctorTitle")}
          description={t("settings.env.doctorDesc")}
        >
          <If when={Boolean(doctorError())}>
            <SectionRow first>
              <Text
                testID="env-doctor-error"
                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                class="text-destructive"
              >
                {t("settings.env.doctorFailed", { error: doctorError() ?? "" })}
              </Text>
            </SectionRow>
          </If>

          <If when={!doctorReport() && !doctorError()}>
            <SectionRow first>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                {t("settings.env.loading")}
              </Text>
            </SectionRow>
          </If>

          <If when={doctorReport() !== null}>
            {() => {
              const report = () => doctorReport()!;
              return (
                <>
                  <SectionRow
                    first
                    trailing={
                      <Btn
                        testID="env-doctor-show-all"
                        variant="ghost"
                        label={doctorShowAll() ? t("settings.env.showProblemsOnly") : t("settings.env.showAll", { count: report().checks.length })}
                        onPress={() => doctorShowAll.set(!doctorShowAll())}
                      />
                    }
                  >
                    <View
                      testID="env-doctor-summary"
                      style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[12] }}
                    >
                      <If
                        when={report().warn_count > 0 || report().missing_count > 0}
                        else={
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                            <Icon name="circleCheck" size="sm" tone="chart-2" />
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                fontWeight: FONT_WEIGHT.semibold,
                                fontVariant: ["tabular-nums"],
                              }}
                              class="text-foreground"
                            >
                              {t("settings.env.doctorAllReady")}
                            </Text>
                          </View>
                        }
                      >
                        <If when={report().missing_count > 0}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                            <Icon name="circleAlert" size="sm" tone="destructive" />
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                fontWeight: FONT_WEIGHT.semibold,
                                fontVariant: ["tabular-nums"],
                              }}
                              class="text-destructive"
                            >
                              {t("settings.env.doctorMissingCount", { count: String(report().missing_count) })}
                            </Text>
                          </View>
                        </If>
                        <If when={report().warn_count > 0}>
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                            <Icon name="triangleAlert" size="sm" tone="chart-4" />
                            <Text
                              style={{
                                fontSize: FONT_SIZE.caption,
                                fontWeight: FONT_WEIGHT.semibold,
                                fontVariant: ["tabular-nums"],
                              }}
                              class="text-chart-4"
                            >
                              {t("settings.env.doctorWarnCount", { count: String(report().warn_count) })}
                            </Text>
                          </View>
                        </If>
                      </If>
                    </View>
                  </SectionRow>

                  <Each of={report().checks.filter((c) => doctorShowAll() || c.status !== "ok")} key={(item) => item.id}>
                    {(item) => {
                      const stIcon = () => doctorStatusIcon(item().status);
                      const expanded = () => item().status !== "ok";
                      const fixAction = () => item().fix_action;
                      return (
                        <SectionRow
                          trailing={
                            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                              <If when={item().id === "pch_cache"}>
                                <Btn
                                  testID="env-pch-build-btn"
                                  label={pchBuilding() ? t("settings.env.pchBuilding") : item().status === "ok" ? t("settings.env.pchRebuild") : t("settings.env.fixBuildPch")}
                                  disabled={pchBusy()}
                                  onPress={() => void handlePchBuild(item().status === "ok")}
                                />
                                <If when={item().status === "ok"}>
                                  <Btn testID="env-pch-clean-btn" variant="ghost" label={t("settings.env.pchClean")} disabled={pchBusy()} onPress={() => void handlePchClean()} />
                                </If>
                              </If>
                              <If when={item().id === "editor_config"}>
                                <Btn
                                  testID="env-editor-open-practice-btn"
                                  label={t("settings.env.openPracticeSettings")}
                                  onPress={() => goSettings("practice")}
                                />
                              </If>
                              <If when={fixAction() === "configure_compiler"}>
                                <Btn
                                  testID={`env-doctor-fix-${item().id}`}
                                  label={t("settings.env.fixConfigureCompiler")}
                                  onPress={redetect}
                                />
                              </If>
                            </View>
                          }
                        >
                          <View testID={`env-doctor-item-${item().id}`} style={{ minWidth: 0, gap: SPACE[4] }}>
                            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                              <Icon name={stIcon().name} size="sm" tone={stIcon().tone} />
                              <Text
                                style={{
                                  fontSize: FONT_SIZE.body,
                                  fontWeight: FONT_WEIGHT.semibold,
                                  lineHeight: LINE_HEIGHT.body,
                                }}
                                class="text-foreground"
                              >
                                {item().title}
                              </Text>
                            </View>
                            <Text
                              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                              class="text-secondary-foreground"
                            >
                              {item().summary}
                            </Text>
                            <If when={expanded() && Boolean(item().detail)}>
                              <Text
                                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                                class="text-secondary-foreground"
                              >
                                {item().detail}
                              </Text>
                            </If>
                            <If when={expanded() && item().install_commands.length > 0}>
                              <View style={{ gap: SPACE[6], paddingTop: SPACE[4] }}>
                                <Each of={item().install_commands} key={(cmd) => `${cmd.label}:${cmd.command}`}>
                                  {(cmd) => (
                                    <View style={{ gap: SPACE[4] }}>
                                      <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                                        {cmd().label}
                                      </Text>
                                      <CopyableCommand command={cmd().command} />
                                    </View>
                                  )}
                                </Each>
                              </View>
                            </If>
                          </View>
                        </SectionRow>
                      );
                    }}
                  </Each>
                </>
              );
            }}
          </If>
        </Section>
      </View>

      <Section
        title={t("settings.mcp.title")}
        description={t("settings.mcp.desc")}
      >
        <SectionRow
          first
          wrap
          trailing={
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <DelayedSpinner active={!cli() || installingCli()} />
              <If when={!!cli()?.path}>
                <Btn
                  testID="cli-copy-path"
                  label={pathCopied.active() ? t("common.copied") : t("settings.mcp.copyPath")}
                  icon={pathCopied.active() ? "check" : "copy"}
                  variant="outline"
                  style={{ minWidth: 104 }}
                  onPress={() => copyCli(cli()?.path ?? "", pathCopied)}
                />
              </If>
              <If when={!!cli() && (!cli()?.path || cli()?.needsUpdate)}>
                <Btn
                  testID="cli-install"
                  label={cli()?.needsUpdate ? t("settings.mcp.update") : t("settings.mcp.install")}
                  icon="download"
                  variant="primary"
                  disabled={installingCli()}
                  onPress={() => void installCli()}
                />
              </If>
            </View>
          }
        >
          <TruncText style={{ fontSize: FONT_SIZE.body, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {cli()?.path || (cli() ? t("settings.mcp.missing") : "xcpc")}
          </TruncText>
        </SectionRow>
        <If when={!installingCli() && !!cli()?.path && !!wsRoot() && !!cliSnippet()}>
          <SectionRow
            first
            trailing={
              <Btn
                label={copied.active() ? t("common.copied") : t("settings.mcp.copyConfig")}
                icon={copied.active() ? "check" : "copy"}
                variant="outline"
                onPress={() => copyCli(cliSnippet(), copied)}
                style={{ minWidth: 104 }}
              />
            }
          >
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
              <Icon name="bot" size="lg" />
              <Text style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
                {info().readOnly ? t("settings.mcp.descReadOnly") : t("settings.mcp.hint")}
              </Text>
            </View>
          </SectionRow>
          <View style={{ gap: SPACE[8] }}>
            <View
              onPress={() => showJson.set(!showJson())}
              class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
              style={{
                height: ROW.menu,
                alignSelf: "flex-start",
                paddingLeft: SPACE[6],
                paddingRight: SPACE[8],
                borderRadius: RADIUS.sm,
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[6],
                ...colorTransition(),
              }}
            >
              <Icon
                name="chevronDown"
                size="sm"
                tone="muted-foreground"
                style={{
                  transform: showJson() ? "rotate(0deg)" : "rotate(-90deg)",
                  ...chevronTransition(),
                }}
              />
              <Text style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                {showJson() ? t("settings.mcp.hideConfig") : t("settings.mcp.showConfig")}
              </Text>
            </View>
            <Collapsible open={showJson()}>
              <View style={{ borderRadius: RADIUS.md }} class="bg-muted/50">
                <Scroll horizontal style={{ maxWidth: "100%" }}>
                  <View style={{ padding: SPACE[12] }}>
                    <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                      {cliSnippet()}
                    </Text>
                  </View>
                </Scroll>
              </View>
            </Collapsible>
          </View>
        </If>
      </Section>

      <View style={{ gap: SPACE[8] }}>
        <View
          testID="toolchain-advanced-toggle"
          onPress={() => toolchainAdvancedOpen.set(!toolchainAdvancedOpen())}
          class={FOCUS_RING}
          style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], alignSelf: "flex-start", borderRadius: RADIUS.xs }}
        >
          <Icon name={toolchainAdvancedOpen() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
          <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground hover:text-foreground">
            {t("settings.toolchain.advanced")}
          </Text>
        </View>
        <Collapsible open={toolchainAdvancedOpen()}>
          <View testID="toolchain-advanced" style={{ gap: SPACE[12] }}>
            <View style={{ paddingLeft: SPACE[16], gap: SPACE[6] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                {t("settings.toolchain.advancedPath")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                {t("settings.toolchain.advancedEnv")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                {t("settings.toolchain.advancedFlags")}
              </Text>
              <If when={Boolean(status().envOverride)}>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body, fontFamily: MONO }} class="text-secondary-foreground">
                  {t("settings.toolchain.envNotice", { path: status().envOverride ?? "" })}
                </Text>
              </If>
            </View>
          </View>
        </Collapsible>
      </View>
    </View>
  );
}

/** A shell command in a code block with a copy button (Settings → Toolchain). */
function CopyableCommand(props: { command: string }) {
  const copied = createTransientFlag(1200);
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[8],
        paddingLeft: SPACE[12],
        paddingRight: SPACE[4],
        paddingTop: SPACE[6],
        paddingBottom: SPACE[6],
        borderRadius: RADIUS.sm,
      }}
      class="bg-muted"
    >
      <Text style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.strong, fontFamily: MONO }} class="text-foreground">
        {props.command}
      </Text>
      <IconBtn
        icon={copied.active() ? "check" : "copy"}
        size="sm"
        tone="secondary-foreground"
        tooltip={tip(copied.active() ? t("common.copied") : t("settings.toolchain.copyCommand"))}
        onPress={() => {
          void Clipboard.writeText(props.command).then(() => copied.trigger());
        }}
      />
    </View>
  );
}

function formatSyncTime(iso?: string | null): string {
  if (!iso) return t("settings.plugins.neverSynced");
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function AccountsPane() {
  const initial = cachedPluginsOverview() ?? refreshPluginsOverview(false);
  if (globalLastSyncedAt() === null && initial.lastSyncedAt) {
    setGlobalLastSyncedAt(initial.lastSyncedAt);
  }
  const overview = signal<PluginsOverviewJs>(initial);
  const syncing = signal(false);
  const pendingTrustPlugin = signal<ExtendedPluginSummary | undefined>(undefined);
  const pendingUninstall = signal<ExtendedPluginSummary | undefined>(undefined);

  const syncOverviewFromStore = (reload = false) => {
    const next = refreshPluginsOverview(reload);
    overview.set(next);
    setGlobalLastSyncedAt(next.lastSyncedAt ?? null);
    if (reload) notifyPluginsChanged();
  };

  let lastPluginsRev = pluginsRevision();
  effect(() => {
    const rev = pluginsRevision();
    if (rev === lastPluginsRev) return;
    lastPluginsRev = rev;
    const next = cachedPluginsOverview() ?? refreshPluginsOverview(false);
    overview.set(next);
    setGlobalLastSyncedAt(next.lastSyncedAt ?? null);
  });

  const ojPlugins = computed(() =>
    overview().plugins.filter((p) => p.capabilities.includes("oj_source")) as ExtendedPluginSummary[],
  );

  const hasConfiguredAccount = computed(() =>
    ojPlugins().some((p) => p.enabled && (p.handle ?? "").trim().length > 0),
  );

  const effectiveLastSyncedAt = () => globalLastSyncedAt() ?? overview().lastSyncedAt ?? null;

  const runManualSync = async (full = false) => {
    if (syncing() || !hasConfiguredAccount()) return;
    syncing.set(true);
    showToast({
      tone: "info",
      text: full ? t("settings.plugins.fullSyncingToast") : t("settings.plugins.syncingToast"),
      durationMs: 60000,
    });
    try {
      const report = await preview.syncOj(null, full);
      syncOverviewFromStore(false);
      refresh();
      if (!report.ok && report.error) {
        showErrorToast(report, { plugin: true });
        return;
      }
      presentSyncReportToast(
        report.platforms ?? [],
        ojPlugins(),
        () => syncOverviewFromStore(false),
      );
    } catch (err) {
      showErrorToast(err, { plugin: true });
    } finally {
      syncing.set(false);
    }
  };

  const toggleAutoSync = (enabled: boolean) => {
    const res = preview.setAutoSyncOnStartup(enabled);
    if (res.ok) {
      syncOverviewFromStore(false);
    } else if (res.error) {
      showErrorToast(res, { plugin: true });
    }
  };

  const confirmTrustPlugin = () => {
    const plugin = pendingTrustPlugin();
    if (!plugin) return;
    const res = preview.trustPlugin(plugin.id);
    pendingTrustPlugin.set(undefined);
    syncOverviewFromStore(false);
    notifyPluginsChanged([plugin.id]);
    if (res.ok) {
      showToast({
        tone: "success",
        text: t("plugin.toast.trustedAndEnabled", { name: plugin.name }),
      });
    } else if (res.error) {
      showErrorToast(res, { plugin: true });
    }
  };

  const cancelTrustPlugin = () => {
    if (!pendingTrustPlugin()) return;
    pendingTrustPlugin.set(undefined);
    showToast({
      tone: "info",
      text: t("plugin.toast.installedAwaitingTrust"),
    });
  };

  const executeUninstall = (plugin: ExtendedPluginSummary) => {
    const res = preview.uninstallPlugin(plugin.id);
    if (res.ok) {
      if (plugin.isLinked) {
        showToast({
          tone: "info",
          text: t("plugin.toast.unlinked", { name: plugin.name }),
        });
      } else if (isOverridesBuiltin(plugin)) {
        showToast({
          tone: "success",
          text: t("plugin.toast.restoredBuiltin", { name: plugin.name }),
        });
      } else {
        showToast({
          tone: "info",
          text: t("plugin.toast.uninstalled", { name: plugin.name }),
        });
      }
      syncOverviewFromStore(true);
    } else if (res.error) {
      showErrorToast(res, { plugin: true });
    }
  };

  const syncMoreEntries = (): MenuEntry[] => [
    {
      id: "fullSync",
      label: t("settings.plugins.fullResync"),
      icon: "refreshCw",
      disabled: syncing() || !hasConfiguredAccount(),
    },
  ];

  const reminderEntries = computed<MenuEntry[]>(() =>
    SCHEDULE_REMINDER_OPTIONS.map((mins) => ({
      id: String(mins),
      label: t("settings.practice.scheduleReminderOption", { minutes: mins }),
      checked: scheduleReminderMinutes() === mins,
    })),
  );

  return (
    <View testID="settings-accounts-pane" style={{ gap: SPACE[32] }}>
      <Section>
        <OjAccountsCard
          mode="settings"
          plugins={ojPlugins()}
          onReload={() => syncOverviewFromStore(false)}
          onRequestTrust={(p) => pendingTrustPlugin.set(p)}
          onUnlinkOrRevert={executeUninstall}
          onRequestUninstall={(p) => pendingUninstall.set(p)}
        >
          {/* Chapter divider between OJ account rows and sync controls */}
          <View class="border-t border-border" style={{ paddingTop: SPACE[20], gap: SPACE[16] }}>
          {/* Sync trigger & status row */}
          <SectionRow
            trailing={
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                <Btn
                  testID="plugins-sync-now"
                  label={t("settings.plugins.syncNow")}
                  variant="outline"
                  size="sm"
                  icon="refreshCw"
                  disabled={syncing() || !hasConfiguredAccount()}
                  style={syncing() || !hasConfiguredAccount() ? { opacity: 0.42 } : undefined}
                  tooltip={!hasConfiguredAccount() ? tip(t("settings.plugins.fillAccountFirst")) : undefined}
                  onPress={() => void runManualSync(false)}
                />
                <View style={syncing() || !hasConfiguredAccount() ? { opacity: 0.42, pointerEvents: "none" } : undefined}>
                  <AppMenu
                    align="end"
                    entries={syncMoreEntries()}
                    onSelect={(id) => {
                      if (id === "fullSync") void runManualSync(true);
                    }}
                    trigger={<MoreTrigger testID="plugins-sync-more" />}
                  />
                </View>
              </View>
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.plugins.syncNowLabel")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                {hasConfiguredAccount()
                  ? t("settings.plugins.lastSyncedAt", { time: formatSyncTime(effectiveLastSyncedAt()) })
                  : t("settings.plugins.fillAccountFirst")}
              </Text>
            </View>
          </SectionRow>

          {/* Auto-sync toggle */}
          <SectionRow
            trailing={
              <Switch
                checked={overview().autoSyncOnStartup}
                onChange={(e) => toggleAutoSync(e.checked)}
                trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
              />
            }
          >
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.plugins.autoSyncLabel")}
            </Text>
          </SectionRow>
          </View>
        </OjAccountsCard>
      </Section>

      <Section title={t("settings.accounts.scheduleTitle")}>
        <SectionRow
          first
          trailing={
            <AppMenu
              entries={reminderEntries()}
              align="end"
              minWidth={160}
              onSelect={(id) => {
                const mins = Number(id) as ScheduleReminderMinutes;
                if ((SCHEDULE_REMINDER_OPTIONS as readonly number[]).includes(mins)) {
                  setScheduleReminderMinutes(mins);
                }
              }}
              trigger={
                <View
                  testID="settings-practice-schedule-reminder"
                  class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                  style={{
                    height: CONTROL.md,
                    minWidth: 140,
                    paddingHorizontal: SPACE[8],
                    borderRadius: RADIUS.sm,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[6],
                    ...colorTransition(),
                  }}
                >
                  <Text style={{ ...TYPE.caption, flex: 1, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                    {t("settings.practice.scheduleReminderOption", { minutes: scheduleReminderMinutes() })}
                  </Text>
                  <Chevron />
                </View>
              }
            />
          }
        >
          <View style={{ gap: SPACE[2], minWidth: 0 }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.practice.scheduleReminderLabel")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.practice.scheduleReminderHint")}
            </Text>
          </View>
        </SectionRow>
      </Section>

      <PluginTrustModal
        plugin={pendingTrustPlugin()}
        onConfirm={confirmTrustPlugin}
        onCancel={cancelTrustPlugin}
      />

      <Modal
        open={pendingUninstall() !== undefined}
        onClose={() => pendingUninstall.set(undefined)}
        width={420}
        testID="plugin-uninstall-modal"
      >
        <If when={pendingUninstall()}>
          {(plugin) => (
            <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
              <DialogHeader
                icon="trash"
                tone="destructive"
                title={t("plugin.uninstall.title", { name: plugin().name })}
                description={t("plugin.uninstall.desc")}
              />
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
                <Btn
                  testID="plugin-uninstall-cancel"
                  label={t("common.cancel")}
                  variant="outline"
                  onPress={() => pendingUninstall.set(undefined)}
                />
                <Btn
                  testID="plugin-uninstall-confirm"
                  label={t("oj.accounts.uninstall")}
                  variant="danger"
                  onPress={() => {
                    const target = plugin();
                    pendingUninstall.set(undefined);
                    executeUninstall(target);
                  }}
                />
              </View>
            </View>
          )}
        </If>
      </Modal>
    </View>
  );
}

export function AppearancePane(props: {
  onSelectPreset?: (id: ThemePresetId) => { ok: boolean; code?: string | null; error?: string | null };
} = {}) {
  const presetError = signal<UiError | undefined>(undefined);
  const appearanceItems = computed(() =>
    APPEARANCE_OPTIONS.map((o) => ({ value: o.value, label: t(o.labelKey) })),
  );
  const languageItems = computed(() =>
    LANGUAGE_OPTIONS.map((o) => ({ value: o.value, label: o.label() })),
  );

  const handleSelectPreset = (id: ThemePresetId) => {
    const res = (props.onSelectPreset ?? selectThemePreset)(id);
    presetError.set(res.ok ? undefined : errorOf(res, t("settings.appearance.colorPreset")));
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      <View testID="settings-appearance-theme" style={{ gap: SPACE[16] }}>
        <SectionRow
          first
          trailing={
            <Segmented
              items={appearanceItems()}
              value={appearanceMode()}
              onChange={(mode) => updateAppearanceMode(mode)}
              itemWidth={76}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.appearance.themeMode")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.appearance.themeModeDesc")}
            </Text>
          </View>
        </SectionRow>
        <SectionRow
          trailing={
            <Segmented
              items={languageItems()}
              value={languagePref()}
              onChange={(pref) => updateLanguagePref(pref)}
              itemWidth={76}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.appearance.language")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.appearance.languageDesc")}
            </Text>
          </View>
        </SectionRow>
        <View style={{ gap: SPACE[12], paddingTop: SPACE[2], paddingBottom: SPACE[2] }}>
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.appearance.colorPreset")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.appearance.colorPresetDesc")}
            </Text>
          </View>
          <View
            testID="theme-preset-grid"
            role="radiogroup"
            accessibilityLabel={t("settings.appearance.colorPreset")}
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
              gap: SPACE[8],
            }}
          >
            <Each of={THEME_PRESETS} key={(p) => p.id}>
              {(preset) => {
                const selected = () => activeThemePreset() === preset().id;
                const label = () => t(preset().nameKey as MessageKey);
                return (
                  <View
                    testID={`theme-preset-${preset().id}`}
                    role="radio"
                    accessibilityLabel={label()}
                    accessibilityState={{ checked: selected(), pressed: selected() }}
                    onPress={() => handleSelectPreset(preset().id)}
                    class={`${selected() ? "bg-accent" : "hover:bg-muted"} ${FOCUS_RING}`}
                    style={{
                      height: ROW.list,
                      borderRadius: RADIUS.md,
                      paddingLeft: SPACE[12],
                      paddingRight: SPACE[12],
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[8],
                      ...colorTransition(),
                    }}
                  >
                    <View
                      style={{
                        width: PRESET_SWATCH_SIZE,
                        height: PRESET_SWATCH_SIZE,
                        borderRadius: RADIUS.full,
                        borderWidth: 1,
                        overflow: "hidden",
                        flexDirection: "row",
                        flexShrink: 0,
                      }}
                      class="border-border"
                    >
                      <View style={{ flex: 1, height: "100%", backgroundColor: preset().swatchBg }} />
                      <View style={{ flex: 1, height: "100%", backgroundColor: preset().swatchAccent }} />
                    </View>
                    <TruncText
                      style={{
                        flex: 1,
                        minWidth: 0,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                        fontSize: FONT_SIZE.body,
                        lineHeight: LINE_HEIGHT.body,
                      }}
                      class={selected() ? "text-foreground" : "text-secondary-foreground"}
                    >
                      {label()}
                    </TruncText>
                    <View
                      style={{
                        width: ICON_SIZE.sm,
                        height: ICON_SIZE.sm,
                        alignItems: "center",
                        justifyContent: "center",
                        flexShrink: 0,
                      }}
                    >
                      <If when={selected()}>
                        <Icon name="check" size="sm" color={token("ring")} />
                      </If>
                    </View>
                  </View>
                );
              }}
            </Each>
          </View>
          <If when={presetError()}>
            <ErrorDisplay error={presetError()} onDismiss={() => presetError.set(undefined)} />
          </If>
        </View>
        <SectionRow
          trailing={
            <Btn
              label={t("settings.appearance.openThemeFile")}
              icon="palette"
              onPress={() => void preview.openThemeFile()}
              testID="open-theme-file"
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.appearance.themeCustom")}
            </Text>
            <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {t("settings.appearance.themeCustomDesc")}
              </Text>
              <If when={hasCustomColorOverrides()}>
                <Text
                  testID="theme-custom-overrides-active"
                  style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                  class="text-ring"
                >
                  {t("settings.appearance.customOverridesActive")}
                </Text>
              </If>
            </View>
          </View>
        </SectionRow>
      </View>

      <EditorTypographySection />
    </View>
  );
}

/** Editor typography section inside Settings → 外观: font size, line height ratio, ligatures. */
function EditorTypographySection() {
  const isDefaultTypography = () =>
    editorFontSize() === DEFAULT_EDITOR_FONT_SIZE &&
    editorLineHeight() === DEFAULT_EDITOR_LINE_HEIGHT &&
    editorLigatures() === DEFAULT_EDITOR_LIGATURES;

  const decFontSize = () => updateEditorFontSize(Math.max(MIN_FONT_SIZE, editorFontSize() - FONT_SIZE_STEP));
  const incFontSize = () => updateEditorFontSize(Math.min(MAX_FONT_SIZE, editorFontSize() + FONT_SIZE_STEP));
  const decLineHeight = () => updateEditorLineHeight(Math.max(MIN_LINE_HEIGHT, Number((editorLineHeight() - LINE_HEIGHT_STEP).toFixed(2))));
  const incLineHeight = () => updateEditorLineHeight(Math.min(MAX_LINE_HEIGHT, Number((editorLineHeight() + LINE_HEIGHT_STEP).toFixed(2))));

  return (
    <View
      testID="settings-appearance-editor-section"
      class="border-t border-border"
      style={{ marginTop: SPACE[8], paddingTop: SPACE[32], gap: SPACE[16] }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
        <Text style={TYPE.heading} class="text-foreground">
          {t("settings.nav.editor")}
        </Text>
        <If when={!isDefaultTypography()}>
          <Btn
            testID="editor-reset-typography"
            label={t("common.restoreDefault")}
            icon="rotateCcw"
            variant="ghost"
            onPress={resetEditorTypography}
          />
        </If>
      </View>
      <View testID="settings-editor-typography" style={{ gap: SPACE[16] }}>
        <SectionRow
          first
          trailing={
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
              <Stepper
                testIDPrefix="editor-font-size"
                valueLabel={String(Math.round(editorFontSize()))}
                canDec={editorFontSize() > MIN_FONT_SIZE}
                canInc={editorFontSize() < MAX_FONT_SIZE}
                onDec={decFontSize}
                onInc={incFontSize}
              />
              <Text style={{ fontSize: FONT_SIZE.caption, width: 18, numberOfLines: 1 }} class="text-secondary-foreground">
                px
              </Text>
            </View>
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.fontSize")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.editor.fontSizeDesc")}
            </Text>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
              <Stepper
                testIDPrefix="editor-line-height"
                valueLabel={editorLineHeight().toFixed(2)}
                canDec={editorLineHeight() > MIN_LINE_HEIGHT}
                canInc={editorLineHeight() < MAX_LINE_HEIGHT}
                onDec={decLineHeight}
                onInc={incLineHeight}
              />
              <View style={{ width: 18 }} />
            </View>
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.lineHeight")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.editor.lineHeightDesc")}
            </Text>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <Switch
              testID="editor-ligatures"
              checked={editorLigatures()}
              onChange={(e) => updateEditorLigatures(e.checked)}
              trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
              thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.ligatures")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.editor.ligaturesDesc")}
            </Text>
          </View>
        </SectionRow>
      </View>
    </View>
  );
}

export function AboutPane(props?: { devShell?: boolean }) {
  const about = readAboutInfo();
  const devShell = props?.devShell ?? isDevShell();
  const copiedDiag = signal(false);
  const checkingUpdate = signal(false);
  const updateChannelItems = computed(() =>
    UPDATE_CHANNEL_OPTIONS.map((o) => ({
      value: o.value,
      label: t(o.labelKey),
      testID: `update-channel-${o.value}`,
    })),
  );
  const updateChannelDesc = computed(() => {
    const current = updateChannel();
    const match = UPDATE_CHANNEL_OPTIONS.find((o) => o.value === current) ?? UPDATE_CHANNEL_OPTIONS[0];
    return t(match.descKey);
  });

  let diagTimer: number | undefined;
  cleanup(() => clearTimeout(diagTimer));

  const copyDiagnostics = () => {
    void Clipboard.writeText(formatDiagnostics(about)).then(() => {
      copiedDiag.set(true);
      clearTimeout(diagTimer);
      diagTimer = setTimeout(() => copiedDiag.set(false), 1800);
    });
  };

  const handleCheckUpdate = async () => {
    if (devShell || checkingUpdate()) return;
    checkingUpdate.set(true);
    try {
      await checkForUpdatesInteractive(locale());
    } finally {
      checkingUpdate.set(false);
    }
  };

  return (
    <View style={{ gap: SPACE[32] }}>
      {/* Centered brand mark, wordmark, and version subtitle */}
      <View style={{ alignItems: "center", paddingTop: SPACE[12], paddingBottom: SPACE[4], gap: SPACE[12] }}>
        <BrandIcon testID="about-brand-icon" size={88} replayOnPress />
        <View style={{ alignItems: "center", gap: SPACE[4] }}>
          <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.semibold, letterSpacing: -0.35 }} class="text-foreground">
              XCPC
            </Text>
            <Text style={{ fontSize: FONT_SIZE.display, lineHeight: LINE_HEIGHT.display, fontWeight: FONT_WEIGHT.regular, letterSpacing: -0.25 }} class="text-secondary-foreground">
              Workstation
            </Text>
          </View>
          <Text
            testID="about-version"
            style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }}
            class="text-secondary-foreground"
          >
            {formatAppVersion(about)}
          </Text>
        </View>
      </View>

      {/* Software update, first-launch replay, and diagnostics */}
      <View style={{ gap: SPACE[16] }}>
        <SectionRow
          first
          trailing={
            devShell ? undefined : (
              <Btn
                testID="check-update-btn"
                label={checkingUpdate() ? t("settings.about.checking") : t("settings.about.checkNow")}
                disabled={checkingUpdate()}
                onPress={() => void handleCheckUpdate()}
              />
            )
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.checkUpdate")}
            </Text>
            <If when={devShell}>
              <Text
                testID="update-summary"
                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                class="text-secondary-foreground"
              >
                {t("update.devBuild")}
              </Text>
            </If>
          </View>
        </SectionRow>

        <If when={!devShell}>
          <SectionRow
            trailing={
              <Segmented
                items={updateChannelItems()}
                value={updateChannel()}
                onChange={(ch) => setUpdateChannel(ch)}
                itemWidth={76}
              />
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.about.updateChannel")}
              </Text>
              <Text
                testID="update-channel-desc"
                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                class="text-secondary-foreground"
              >
                {updateChannelDesc()}
              </Text>
            </View>
          </SectionRow>
        </If>

        <SectionRow
          trailing={
            <Btn
              testID="replay-brand-btn"
              label={t("settings.about.play")}
              onPress={() => brandReplayOpen.set(true)}
            />
          }
        >
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.about.replayIntro")}
          </Text>
        </SectionRow>

        <SectionRow
          trailing={
            <Btn
              testID="about-copy-diagnostics"
              label={copiedDiag() ? t("common.copied") : t("settings.about.copyDiagnostics")}
              icon={copiedDiag() ? "check" : "copy"}
              onPress={copyDiagnostics}
              style={{ minWidth: 124 }}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.diagnostics")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
              {t("settings.about.diagnosticsDesc")}
            </Text>
          </View>
        </SectionRow>
      </View>

      {/* Credits & licenses */}
      <Section separated title={t("settings.about.creditsTitle")}>
        <SectionRow first>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.openSource")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
              olymp.sty (GassaFM/olymp.sty), fuzzy-cnoi-statement (Wallbreaker5th), Typst, NSH, MiTeX, CeTZ (LGPL-3.0), oxifmt, Pinit, Mannot, Tiptoe
            </Text>
          </View>
        </SectionRow>
        <SectionRow>
          <View style={{ gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.fontLicense")}
            </Text>
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                Inter (SIL Open Font License, OFL)
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                Latin Modern (GUST Font License)
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                JetBrains Mono — UI &amp; Typesetting (SIL Open Font License, OFL)
              </Text>
            </View>
          </View>
        </SectionRow>
        <SectionRow>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.about.license")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
              Apache-2.0 License
            </Text>
          </View>
        </SectionRow>
      </Section>

      {/* Quiet dedication footer */}
      <View style={{ alignItems: "center", paddingTop: SPACE[4], paddingBottom: SPACE[12] }}>
        <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
          {t("settings.about.dedication")}
        </Text>
      </View>
    </View>
  );
}

export function SettingsView(props: { active?: boolean } = {}) {
  const isActive = () => props.active ?? true;
  const searchQuery = signal("");
  const authoringHidden = () => spaceHidden("authoring");
  const navGroups = computed(() => groupedSettingsNavItems(authoringHidden()));
  const navItems = computed(() => orderedSettingsNavItems(authoringHidden()));

  const trimmedQuery = computed(() => searchQuery().trim());
  const isSearching = computed(() => trimmedQuery().length > 0);
  const searchHits = computed(() => searchSettingsEntries(trimmedQuery(), authoringHidden()));
  const matchingSectionSet = computed(() => new Set(searchHits().map((h) => h.section)));

  const visibleNavGroups = computed(() => {
    if (!isSearching()) return navGroups();
    const matched = matchingSectionSet();
    return navGroups()
      .map((group) => ({
        ...group,
        items: group.items.filter((it) => matched.has(it.id)),
      }))
      .filter((group) => group.items.length > 0);
  });

  effect(() => {
    const items = navItems();
    if (!items.some((it) => it.id === settingsSection()) && items[0]) {
      settingsSection.set(items[0].id);
    }
  });

  effect(() => {
    if (!isSearching()) return;
    const hits = searchHits();
    if (hits.length > 0 && !matchingSectionSet().has(settingsSection())) {
      settingsSection.set(hits[0]!.section);
    }
  });

  const active = () => settingsSection();
  const selectFirstSearchHit = () => {
    const first = searchHits()[0];
    if (first) settingsSection.set(first.section);
  };

  return (
    <View style={{ flex: 1, flexDirection: "row" }} class="bg-card">
      {/* Left section rail: search input + 4 workflow domain groups */}
      {/* token-exempt: the settings section rail is a fixed narrow nav list, not a collapsible Sidebar */}
      <View
        style={{
          width: 196,
          borderRightWidth: 1,
          flexDirection: "column",
          flexShrink: 0,
        }}
        class="border-border bg-card"
      >
        <View
          style={{
            paddingTop: SPACE[12],
            paddingLeft: SPACE[8],
            paddingRight: SPACE[8],
            paddingBottom: SPACE[8],
          }}
        >
          <View
            class="border border-border bg-card focus-within:border-primary"
            style={{
              height: CONTROL.lg,
              borderRadius: RADIUS.md,
              paddingLeft: SPACE[8],
              paddingRight: SPACE[4],
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[6],
            }}
          >
            <Icon name="search" size="sm" tone="muted-foreground" />
            <Input
              testID="settings-search-input"
              value={searchQuery()}
              placeholder={t("settings.search.placeholder")}
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => searchQuery.set(e.value)}
              onSubmit={selectFirstSearchHit}
              onKeyDown={(e) => {
                if (e.key === "Escape" && searchQuery().length > 0) {
                  searchQuery.set("");
                }
              }}
              class="flex-1 min-w-0 bg-transparent text-foreground placeholder:text-muted-foreground"
              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
            />
            <If when={searchQuery().length > 0}>
              <IconBtn
                testID="settings-search-clear"
                icon="x"
                size="sm"
                tone="muted-foreground"
                tooltip={tip(t("settings.search.clear"))}
                onPress={() => searchQuery.set("")}
              />
            </If>
          </View>
        </View>

        <Scroll smoothWheel style={{ flex: 1 }}>
          <View
            testID="settings-nav-list"
            style={{
              paddingLeft: SPACE[8],
              paddingRight: SPACE[8],
              paddingBottom: SPACE[12],
              gap: SPACE[16],
            }}
          >
            <If
              when={!isSearching() || visibleNavGroups().length > 0}
              else={
                <View testID="settings-search-empty" style={{ paddingLeft: SPACE[8], paddingRight: SPACE[8], paddingTop: SPACE[8] }}>
                  <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                    {t("settings.search.empty")}
                  </Text>
                </View>
              }
            >
              <Each of={visibleNavGroups()} key={(g) => g.id}>
                {(group) => (
                  <View testID={`settings-nav-group-${group().id}`} style={{ gap: SPACE[4] }}>
                    <Text
                      style={{
                        paddingLeft: SPACE[8],
                        paddingRight: SPACE[8],
                        fontSize: FONT_SIZE.micro,
                        lineHeight: LINE_HEIGHT.micro,
                        fontWeight: FONT_WEIGHT.semibold,
                        letterSpacing: 0.6,
                        textTransform: "uppercase",
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-muted-foreground"
                    >
                      {t(group().labelKey)}
                    </Text>
                    <View style={{ gap: SPACE[2] }}>
                      <Each of={group().items} key={(it) => it.id}>
                        {(item) => {
                          const selected = () => active() === item().id;
                          const sectionHits = () =>
                            isSearching() ? searchHits().filter((h) => h.section === item().id) : [];
                          return (
                            <View style={{ gap: SPACE[2] }}>
                              <View
                                testID={`settings-nav-${item().id}`}
                                onPress={() => settingsSection.set(item().id)}
                                class={
                                  selected()
                                    ? `bg-accent ${FOCUS_RING}`
                                    : `hover:bg-muted active:bg-accent ${FOCUS_RING}`
                                }
                                style={{
                                  height: NAV_ITEM_HEIGHT,
                                  paddingLeft: SPACE[8],
                                  paddingRight: SPACE[8],
                                  borderRadius: RADIUS.sm,
                                  flexDirection: "row",
                                  alignItems: "center",
                                  gap: SPACE[8],
                                  ...colorTransition(),
                                }}
                              >
                                <Icon
                                  name={item().icon}
                                  size="md"
                                  tone={selected() ? "foreground" : "muted-foreground"}
                                />
                                <Text
                                  style={{
                                    flex: 1,
                                    minWidth: 0,
                                    fontSize: FONT_SIZE.body,
                                    lineHeight: LINE_HEIGHT.body,
                                    fontWeight: selected() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class={selected() ? "text-foreground" : "text-secondary-foreground"}
                                >
                                  {t(item().labelKey)}
                                </Text>
                              </View>
                              <If when={sectionHits().length > 0}>
                                <View style={{ paddingLeft: SPACE[20], gap: SPACE[2] }}>
                                  <Each of={sectionHits()} key={(h) => h.id}>
                                    {(hit) => (
                                      <View
                                        testID={`settings-search-hit-${hit().id}`}
                                        onPress={() => settingsSection.set(hit().section)}
                                        class={`hover:bg-muted ${FOCUS_RING}`}
                                        style={{
                                          paddingLeft: SPACE[8],
                                          paddingRight: SPACE[8],
                                          paddingTop: SPACE[2],
                                          paddingBottom: SPACE[2],
                                          borderRadius: RADIUS.xs,
                                          ...colorTransition(),
                                        }}
                                      >
                                        <Text
                                          style={{
                                            fontSize: FONT_SIZE.micro,
                                            lineHeight: LINE_HEIGHT.micro,
                                            numberOfLines: 1,
                                            textOverflow: "ellipsis",
                                          }}
                                          class="text-muted-foreground"
                                        >
                                          {t(hit().labelKey)}
                                        </Text>
                                      </View>
                                    )}
                                  </Each>
                                </View>
                              </If>
                            </View>
                          );
                        }}
                      </Each>
                    </View>
                  </View>
                )}
              </Each>
            </If>
          </View>
        </Scroll>
      </View>

      {/* Right detail pane: full-width Scroll (scrollbar flush right) with centered 680px reading column (S4: no redundant page header) */}
      <View style={{ flex: 1, minWidth: 0, flexDirection: "column" }} class="bg-card">
        <Scroll smoothWheel style={{ flex: 1 }} contentStyle={{ alignItems: "center" }}>
          <View
            style={{
              width: "100%",
              maxWidth: 680 + GUTTER * 2,
              paddingTop: SPACE[24],
              paddingBottom: SPACE[32],
              paddingLeft: GUTTER,
              paddingRight: GUTTER,
            }}
          >
            <If when={active() === "workspace"}>
              <WorkspacePane active={isActive()} />
            </If>
            <If when={active() === "navigation"}>
              <NavigationPane />
            </If>
            <If when={active() === "layout"}>
              <LayoutPane active={isActive()} />
            </If>
            <If when={active() === "practice"}>
              <PracticePane />
            </If>
            <If when={active() === "toolchain"}>
              <ToolchainPane active={isActive()} />
            </If>
            <If when={active() === "accounts"}>
              <AccountsPane />
            </If>
            <If when={active() === "extensions"}>
              <ExtensionsPane />
            </If>
            <If when={active() === "ai"}>
              <AiSettingsPane />
            </If>
            <If when={active() === "appearance"}>
              <AppearancePane />
            </If>
            <If when={active() === "shortcuts"}>
              <ShortcutsList />
            </If>
            <If when={active() === "about"}>
              <AboutPane />
            </If>
          </View>
        </Scroll>
      </View>
    </View>
  );
}
