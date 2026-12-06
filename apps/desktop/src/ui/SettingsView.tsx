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
  type JsonReportResultJs,
  type PluginsOverviewJs,
  type ToolchainStatusJs,
} from "xcpc-workstation/native";
import { BrandIcon } from "./BrandIcon";
import { ErrorDisplay } from "./ErrorDisplay";
import { ExtensionsPane } from "./ExtensionsPane";
import { languagePref, locale, resolveLocalized, t, type LanguagePref, type MessageKey } from "./i18n";
import { Icon, type IconName } from "./Icon";
import { Btn, createTransientFlag, FOCUS_RING, IconBtn, Segmented, tip, TruncText } from "./kit";
import { PracticeSettingsSections } from "./practice/PracticeSettings";
import { Collapsible, DetailHeader, GUTTER, Section, SectionRow } from "./layout";
import { abbreviateHome, pathBase } from "./logic";
import { AppMenu, MoreTrigger, type MenuEntry } from "./Menu";
import { DialogHeader, Modal } from "./Modal";
import { checkForUpdatesInteractive, isDevShell, previewUpdates, setPreviewUpdates } from "./updater";
import {
  isOverridesBuiltin,
  OjAccountsCard,
  presentSyncReportToast,
  type ExtendedPluginSummary,
} from "./OjAccountsCard";
import { PluginTrustModal } from "./PluginTrustModal";
import { chevronTransition, colorTransition, indicatorTransition } from "./tokens";
import { ShortcutsList } from "./ShortcutsModal";
import {
  activeRevision,
  brandReplayOpen,
  cachedPluginsOverview,
  closeWorkspace,
  ensureToolchainLoaded,
  errorOf,
  globalLastSyncedAt,
  hasWorkspace,
  info,
  notifyPluginsChanged,
  openError,
  openGetMore,
  openRecent,
  pickWorkspace,
  pluginsRevision,
  preview,
  quickStartPersonalWorkspace,
  refresh,
  refreshPluginsOverview,
  refreshToolchain,
  removeRecentWorkspace,
  requestNewWorkspace,
  resetEditorTypography,
  selectThemePreset,
  setGlobalLastSyncedAt,
  settingsSection,
  spaceHidden,
  syncPrefsCache,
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
import { showToast } from "./Toast";
import { formatPluginError } from "./tools/pluginErrors";
import { zhEn } from "./training/locale";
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
import { CONTROL, FONT_SIZE, FONT_WEIGHT, ICON_SIZE, LINE_HEIGHT, RADIUS, ROW, SPACE } from "./tokens";
interface SettingsNavItem {
  readonly id: SettingsSection;
  readonly labelKey: MessageKey;
  readonly icon: IconName;
  readonly subdued?: boolean;
}

const BASE_NAV_ITEMS: readonly SettingsNavItem[] = [
  { id: "accounts", labelKey: "settings.nav.accounts", icon: "circleUser" },
  { id: "extensions", labelKey: "settings.nav.extensions", icon: "package" },
  { id: "appearance", labelKey: "settings.nav.appearance", icon: "palette" },
  { id: "sidebar", labelKey: "settings.nav.sidebar", icon: "panelLeft" },
  { id: "editor", labelKey: "settings.nav.editor", icon: "squareCode" },
  { id: "workspace", labelKey: "settings.nav.workspace", icon: "folder" },
  { id: "toolchain", labelKey: "settings.nav.toolchain", icon: "terminal" },
  { id: "layout", labelKey: "settings.nav.layout", icon: "fileText" },
  { id: "shortcuts", labelKey: "settings.nav.shortcuts", icon: "keyboard" },
  { id: "about", labelKey: "settings.nav.about", icon: "info" },
];

export function orderedSettingsNavItems(authoringHidden: boolean): readonly SettingsNavItem[] {
  if (!authoringHidden) return BASE_NAV_ITEMS;
  const withoutLayout = BASE_NAV_ITEMS.filter((it) => it.id !== "layout");
  const layoutItem = BASE_NAV_ITEMS.find((it) => it.id === "layout")!;
  const aboutIdx = withoutLayout.findIndex((it) => it.id === "about");
  const next = [...withoutLayout];
  next.splice(aboutIdx >= 0 ? aboutIdx : next.length, 0, { ...layoutItem, subdued: true });
  return next;
}

const NAV_ITEM_HEIGHT = CONTROL.lg;
const NAV_ITEM_GAP = 4;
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

const MIN_FONT_SIZE = 12;
const MAX_FONT_SIZE = 18;
const FONT_SIZE_STEP = 0.5;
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
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
              {props.note}
            </Text>
          )}
        </View>
        <TruncText
          label={props.path}
          style={{ numberOfLines: 1, textOverflow: "ellipsis", fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }}
          class="text-muted-foreground"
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
        disabled={!props.canInc}
        onPress={props.onInc}
      />
    </View>
  );
}

function WorkspacePane(props: { active: boolean }) {
  const copied = signal(false);
  const showJson = signal(false);
  const revealError = signal<UiError | undefined>(undefined);
  const rev = activeRevision(() => props.active);
  const root = computed(() => info().root);

  const snippet = computed(() => {
    void rev();
    return root() ? preview.mcpConfigSnippet() : "";
  });
  const recent = computed(() => {
    void workspaceVersion();
    const cur = root();
    return preview.recentWorkspaces().filter((p) => p !== cur).slice(0, 5);
  });

  let copyTimer: number | undefined;
  cleanup(() => clearTimeout(copyTimer));

  effect(() => {
    void workspaceVersion();
    revealError.set(undefined);
  });

  const copy = () => {
    void Clipboard.writeText(snippet()).then(() => {
      copied.set(true);
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => copied.set(false), 1500);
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
                  onPress={() => {
                    const res = quickStartPersonalWorkspace();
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
                <Btn testID="settings-close-workspace" label={t("settings.workspace.close")} onPress={() => closeWorkspace()} />
              </View>
            }
          >
            <Folder path={info().root} note={info().readOnly ? t("common.readOnly") : undefined} />
          </SectionRow>
        </If>
        <If when={recent().length > 0}>
          <View style={{ gap: SPACE[6] }}>
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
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
                      onPress={() => openRecent(path())}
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
                      <Icon name="arrowRight" size="md" tone="muted-foreground" />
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
          <Btn label={t("settings.workspace.openExisting")} icon="folderOpen" onPress={() => void pickWorkspace()} />
          <Btn label={t("settings.workspace.newWorkspace")} icon="folderPlus" onPress={() => requestNewWorkspace()} />
        </View>
      </Section>

      <Section
        title={t("settings.mcp.title")}
        description={
          info().readOnly
            ? t("settings.mcp.descReadOnly")
            : t("settings.mcp.desc")
        }
      >
        <SectionRow
          first
          trailing={
            <Btn
              label={copied() ? t("common.copied") : t("settings.mcp.copyConfig")}
              icon={copied() ? "check" : "copy"}
              variant="outline"
              onPress={copy}
              style={{ minWidth: 104 }}
            />
          }
        >
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Icon name="bot" size="lg" />
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body }} class="text-foreground">
              {t("settings.mcp.hint")}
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
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
              {showJson() ? t("settings.mcp.hideConfig") : t("settings.mcp.showConfig")}
            </Text>
          </View>
          <Collapsible open={showJson()}>
            <View style={{ borderRadius: RADIUS.md }} class="bg-muted/50">
              <Scroll horizontal style={{ maxWidth: "100%" }}>
                <View style={{ padding: SPACE[12] }}>
                  <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, lineHeight: LINE_HEIGHT.body }} class="text-secondary-foreground">
                    {snippet()}
                  </Text>
                </View>
              </Scroll>
            </View>
          </Collapsible>
        </View>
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

function doctorStatusLabel(status: EnvCheckStatus): string {
  if (status === "ok") return t("settings.env.statusOk");
  if (status === "warn") return t("settings.env.statusWarn");
  return t("settings.env.statusMissing");
}

function doctorStatusClass(status: EnvCheckStatus): string {
  if (status === "ok") return "text-chart-2";
  if (status === "warn") return "text-chart-4";
  return "text-destructive";
}

function editorFileStatusLabel(status: EditorFileStatus): string {
  if (status === "created") return t("settings.env.editorFileCreated");
  if (status === "updated") return t("settings.env.editorFileUpdated");
  return t("settings.env.editorFileUnchanged");
}

function editorFileStatusClass(status: EditorFileStatus): string {
  if (status === "created") return "text-chart-2";
  if (status === "updated") return "text-primary";
  return "text-muted-foreground";
}

export function ToolchainPane(props: ToolchainPaneProps = {}) {
  const status = signal<ToolchainStatusJs>(toolchainState() ?? EMPTY_TOOLCHAIN);
  const compilers = computed(() => dedupDetectedCompilers(status().compilers, status().active));
  const draft = signal(customOverrideInputValue(status().overridePath, compilers()));
  const redetected = createTransientFlag(1400);
  const overrideApplied = createTransientFlag(1500);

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
  const envPchStatusCall = props.envService?.envPchStatus ?? (() => preview.envPchStatusAsync());
  const envPchBuildCall = props.envService?.envPchBuild ?? ((force: boolean) => preview.envPchBuildAsync(force));
  const envPchCleanCall =
    props.envService?.envPchClean ?? ((fingerprint?: string | null) => preview.envPchCleanAsync(fingerprint ?? null));
  const envSetupCall =
    props.envService?.envSetup ??
    ((targetDir?: string | null, editor?: string | null) => preview.envSetupAsync(targetDir ?? null, editor ?? null));
  const pickFolderCall =
    props.envService?.pickFolder ?? ((labels?: { title?: string }) => preview.pickFolder(labels));
  const getWorkspaceRoot = props.envService?.workspaceRoot ?? (() => info().root);

  const doctorReport = signal<EnvDoctorReport | null>(null);
  const doctorError = signal<string | null>(null);
  const doctorBusy = signal(false);
  const doctorRefreshed = createTransientFlag(1400);
  const expandedDoctorIds = signal<Record<string, boolean>>({});

  const pchReport = signal<PchStatusReport | null>(null);
  const pchError = signal<string | null>(null);
  const pchBuilding = signal(false);
  const pchCleaning = signal(false);
  const pchBusy = () => pchBuilding() || pchCleaning();

  const editorTargetOverride = signal<string | null>(null);
  const editorBusy = signal(false);
  const editorResult = signal<EditorSetupReport | null>(null);

  const effectiveTargetDir = (): string | null => {
    const ov = editorTargetOverride()?.trim();
    if (ov) return ov;
    const ws = getWorkspaceRoot().trim();
    return ws || null;
  };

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

  const loadPchStatus = async () => {
    try {
      const res = await envPchStatusCall();
      if (!alive) return;
      const parsed = parseJsonReport<PchStatusReport>(res);
      if (parsed.ok) {
        pchReport.set(parsed.data);
        pchError.set(null);
      } else {
        pchError.set(parsed.error);
      }
    } catch (err) {
      if (!alive) return;
      pchError.set(err instanceof Error ? err.message : String(err));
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
        await Promise.all([loadPchStatus(), runDoctor(false)]);
      } else {
        showToast({
          tone: "issues",
          text: t("settings.env.pchBuildFailed", { error: parsed.error }),
        });
      }
    } catch (err) {
      if (!alive) return;
      showToast({
        tone: "issues",
        text: t("settings.env.pchBuildFailed", {
          error: err instanceof Error ? err.message : String(err),
        }),
      });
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
        await Promise.all([loadPchStatus(), runDoctor(false)]);
      } else {
        showToast({
          tone: "issues",
          text: t("settings.env.pchCleanFailed", { error: parsed.error }),
        });
      }
    } catch (err) {
      if (!alive) return;
      showToast({
        tone: "issues",
        text: t("settings.env.pchCleanFailed", {
          error: err instanceof Error ? err.message : String(err),
        }),
      });
    } finally {
      if (alive) pchCleaning.set(false);
    }
  };

  const pickEditorDir = async () => {
    const picked = await pickFolderCall({
      title: t("settings.env.editorTargetLabel"),
    });
    if (!alive) return;
    if (!picked.cancelled && picked.path) {
      editorTargetOverride.set(picked.path);
      editorResult.set(null);
      void runDoctor(false);
    }
  };

  const handleEditorSetup = async (editor: "vscode" | "clangd" | "all") => {
    const targetDir = effectiveTargetDir();
    if (editorBusy() || !targetDir) return;
    editorBusy.set(true);
    try {
      const res = await envSetupCall(targetDir, editor);
      if (!alive) return;
      const parsed = parseJsonReport<EditorSetupReport>(res);
      if (parsed.ok) {
        editorResult.set(parsed.data);
        const created = parsed.data.files.filter((f) => f.status === "created").length;
        const updated = parsed.data.files.filter((f) => f.status === "updated").length;
        const unchanged = parsed.data.files.filter((f) => f.status === "unchanged").length;
        showToast({
          tone: "success",
          text: t("settings.env.editorSuccess", {
            created: String(created),
            updated: String(updated),
            unchanged: String(unchanged),
          }),
        });
        void runDoctor(false);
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

  const toggleDoctorDetail = (id: string) => {
    const cur = expandedDoctorIds();
    expandedDoctorIds.set({ ...cur, [id]: !cur[id] });
  };

  if (!props.skipAutoLoad) {
    void runDoctor(false);
    void loadPchStatus();
  }

  const initPrefs = preview.loadPrefs();
  const savedLcMirror = signal(initPrefs.libraryCheckerMirrorUrl ?? "");
  const savedLcRepo = signal(initPrefs.libraryCheckerLocalRepoPath ?? "");
  const lcMirror = signal(initPrefs.libraryCheckerMirrorUrl ?? "");
  const lcLocalRepo = signal(initPrefs.libraryCheckerLocalRepoPath ?? "");
  const lcSaved = createTransientFlag(1600);
  const lcDirty = () =>
    lcMirror().trim() !== savedLcMirror().trim() || lcLocalRepo().trim() !== savedLcRepo().trim();

  const saveLcConfig = () => {
    const mirror = lcMirror().trim();
    const repo = lcLocalRepo().trim();
    const res = preview.setLibraryCheckerConfig(mirror || null, repo || null);
    if (res.ok) {
      savedLcMirror.set(mirror);
      savedLcRepo.set(repo);
      syncPrefsCache({
        libraryCheckerMirrorUrl: mirror || null,
        libraryCheckerLocalRepoPath: repo || null,
      });
      lcSaved.trigger();
    }
  };

  const pickLcDir = async () => {
    const picked = await pickFolderCall({
      title: t("settings.lc.localRepoLabel"),
    });
    if (!picked.cancelled && picked.path) {
      lcLocalRepo.set(picked.path);
    }
  };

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
    void loadPchStatus();
  };

  const applyOverride = () => {
    const normalized = normalizeCxxOverrideInput(draft());
    const next = preview.setCxxOverride(normalized);
    syncFromStatus(next);
    if (!next.error) {
      overrideApplied.trigger();
      void runDoctor(false);
      void loadPchStatus();
    }
  };

  const clearOverride = () => {
    syncFromStatus(preview.setCxxOverride(null));
    void runDoctor(false);
    void loadPchStatus();
  };

  const selectCompiler = (path: string) => {
    syncFromStatus(preview.setCxxOverride(path));
    void runDoctor(false);
    void loadPchStatus();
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
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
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
                      class="text-muted-foreground"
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
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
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
      </Section>

      <If when={!status().active}>
        <Section title={t("settings.toolchain.installTitle")} description={t("settings.toolchain.installDesc")}>
          <Each of={status().installCommands} key={(c) => c.label}>
            {(c, idx) => (
              <SectionRow first={idx() === 0}>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                    {c().label}
                  </Text>
                  <CopyableCommand command={c().command} />
                </View>
              </SectionRow>
            )}
          </Each>
        </Section>
      </If>

      {/* Environment Doctor (10-item local C++ readiness check) */}
      <View testID="env-doctor-section">
        <Section
          title={t("settings.env.doctorTitle")}
          description={t("settings.env.doctorDesc")}
          trailing={
            <Btn
              testID="env-doctor-refresh-btn"
              label={doctorRefreshed.active() ? t("settings.toolchain.refreshed") : t("settings.env.doctorRefresh")}
              icon={doctorRefreshed.active() ? "check" : "refreshCw"}
              disabled={doctorBusy()}
              style={{ minWidth: 96 }}
              onPress={() => void runDoctor(true)}
            />
          }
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
                  <SectionRow first>
                    <View
                      testID="env-doctor-summary"
                      style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[16] }}
                    >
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
                          {t("settings.env.doctorOkCount", { count: String(report().ok_count) })}
                        </Text>
                      </View>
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
                    </View>
                  </SectionRow>

                  <Each of={report().checks} key={(item) => item.id}>
                    {(item) => {
                      const stIcon = () => doctorStatusIcon(item().status);
                      const hasExtra = () => Boolean(item().detail) || item().install_commands.length > 0;
                      const expanded = () =>
                        item().status !== "ok" || Boolean(expandedDoctorIds()[item().id]);
                      const fixAction = () => item().fix_action;
                      return (
                        <SectionRow
                          trailing={
                            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                              <If when={fixAction() === "build_pch"}>
                                <Btn
                                  testID={`env-doctor-fix-${item().id}`}
                                  label={t("settings.env.fixBuildPch")}
                                  disabled={pchBusy()}
                                  onPress={() => void handlePchBuild(false)}
                                />
                              </If>
                              <If when={fixAction() === "setup_editor"}>
                                <Btn
                                  testID={`env-doctor-fix-${item().id}`}
                                  label={t("settings.env.fixSetupEditor")}
                                  disabled={editorBusy() || !effectiveTargetDir()}
                                  onPress={() => void handleEditorSetup("all")}
                                />
                              </If>
                              <If when={fixAction() === "configure_compiler"}>
                                <Btn
                                  testID={`env-doctor-fix-${item().id}`}
                                  label={t("settings.env.fixConfigureCompiler")}
                                  onPress={redetect}
                                />
                              </If>
                              <If when={item().status === "ok" && hasExtra()}>
                                <Btn
                                  testID={`env-doctor-toggle-${item().id}`}
                                  variant="ghost"
                                  label={expanded() ? t("settings.env.hideDetail") : t("settings.env.showDetail")}
                                  onPress={() => toggleDoctorDetail(item().id)}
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
                              <View
                                style={{
                                  paddingLeft: SPACE[6],
                                  paddingRight: SPACE[6],
                                  paddingTop: SPACE[2],
                                  paddingBottom: SPACE[2],
                                  borderRadius: RADIUS.xs,
                                }}
                                class="bg-muted"
                              >
                                <Text
                                  style={{
                                    fontSize: FONT_SIZE.micro,
                                    fontWeight: FONT_WEIGHT.semibold,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class={doctorStatusClass(item().status)}
                                >
                                  {doctorStatusLabel(item().status)}
                                </Text>
                              </View>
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
                                class="text-muted-foreground"
                              >
                                {item().detail}
                              </Text>
                            </If>
                            <If when={expanded() && item().install_commands.length > 0}>
                              <View style={{ gap: SPACE[6], paddingTop: SPACE[4] }}>
                                <Each of={item().install_commands} key={(cmd) => `${cmd.label}:${cmd.command}`}>
                                  {(cmd) => (
                                    <View style={{ gap: SPACE[4] }}>
                                      <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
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

      {/* Precompiled Header (PCH) Cache */}
      <View testID="env-pch-section">
        <Section title={t("settings.env.pchTitle")} description={t("settings.env.pchDesc")}>
          <If when={Boolean(pchError())}>
            <SectionRow first>
              <Text
                testID="env-pch-error"
                style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                class="text-destructive"
              >
                {t("settings.env.pchStatusFailed", { error: pchError() ?? "" })}
              </Text>
            </SectionRow>
          </If>

          <If when={!pchReport() && !pchError()}>
            <SectionRow first>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                {t("settings.env.loading")}
              </Text>
            </SectionRow>
          </If>

          <If when={pchReport() !== null}>
            {() => {
              const pch = () => pchReport()!;
              const stdText = () =>
                pch().spec.define_local
                  ? `${formatCppStdLabel(pch().spec.std)} -DLOCAL`
                  : formatCppStdLabel(pch().spec.std);
              return (
                <>
                  <SectionRow
                    first
                    trailing={
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                        <Btn
                          testID="env-pch-build-btn"
                          label={
                            pchBuilding()
                              ? t("settings.env.pchBuilding")
                              : pch().ready
                                ? t("settings.env.pchRebuild")
                                : t("settings.env.pchBuild")
                          }
                          disabled={pchBusy()}
                          onPress={() => void handlePchBuild(pch().ready)}
                        />
                        <Btn
                          testID="env-pch-clean-btn"
                          icon="trash"
                          label={pchCleaning() ? t("settings.env.pchCleaning") : t("settings.env.pchClean")}
                          disabled={pchBusy() || pch().entries.length === 0}
                          onPress={() => void handlePchClean()}
                        />
                      </View>
                    }
                  >
                    <View style={{ minWidth: 0, gap: SPACE[6] }}>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                        <Icon
                          name={pch().ready ? "circleCheck" : "circleAlert"}
                          size="sm"
                          tone={pch().ready ? "chart-2" : "muted-foreground"}
                        />
                        <Text
                          style={{
                            fontSize: FONT_SIZE.body,
                            fontWeight: FONT_WEIGHT.semibold,
                            fontFamily: MONO,
                          }}
                          class="text-foreground"
                        >
                          bits/stdc++.h.gch
                        </Text>
                        <View
                          style={{
                            paddingLeft: SPACE[6],
                            paddingRight: SPACE[6],
                            paddingTop: SPACE[2],
                            paddingBottom: SPACE[2],
                            borderRadius: RADIUS.xs,
                          }}
                          class="bg-muted"
                        >
                          <Text
                            testID="env-pch-status-label"
                            style={{
                              fontSize: FONT_SIZE.micro,
                              fontWeight: FONT_WEIGHT.semibold,
                              numberOfLines: 1,
                              textOverflow: "ellipsis",
                            }}
                            class={pch().ready ? "text-chart-2" : "text-muted-foreground"}
                          >
                            {pch().ready ? t("settings.env.pchReady") : t("settings.env.pchNotBuilt")}
                          </Text>
                        </View>
                      </View>

                      <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[16] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                          <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                            {t("settings.env.pchStdLabel")}
                          </Text>
                          <Text
                            testID="env-pch-std"
                            style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                            class="text-secondary-foreground"
                          >
                            {stdText()}
                          </Text>
                        </View>

                        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                          <Text style={{ fontSize: FONT_SIZE.caption }} class="text-muted-foreground">
                            {t("settings.env.pchSizeLabel")}
                          </Text>
                          <Text
                            testID="env-pch-size"
                            style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
                            class="text-secondary-foreground"
                          >
                            {formatByteSize(pch().total_size_bytes)}
                          </Text>
                        </View>

                        <Text
                          testID="env-pch-entries"
                          style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
                          class="text-muted-foreground"
                        >
                          {t("settings.env.pchEntries", { count: String(pch().entries.length) })}
                        </Text>
                      </View>

                      <If when={Boolean(pch().cache_dir)}>
                        <TruncText
                          tooltip={tip(pch().cache_dir)}
                          style={{
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                            fontSize: FONT_SIZE.caption,
                            lineHeight: LINE_HEIGHT.caption,
                            fontFamily: MONO,
                          }}
                          class="text-muted-foreground"
                        >
                          {abbreviateHome(pch().cache_dir)}
                        </TruncText>
                      </If>
                    </View>
                  </SectionRow>
                </>
              );
            }}
          </If>
        </Section>
      </View>

      {/* One-Click Editor Config Generation */}
      <View testID="env-editor-section">
        <Section title={t("settings.env.editorTitle")} description={t("settings.env.editorDesc")}>
          <SectionRow
            first
            trailing={
              <Btn
                testID="env-editor-pick-dir-btn"
                icon="folderOpen"
                label={t("settings.env.editorPickDir")}
                disabled={editorBusy()}
                onPress={() => void pickEditorDir()}
              />
            }
          >
            <View style={{ minWidth: 0, gap: SPACE[4] }}>
              <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.env.editorTargetLabel")}
              </Text>
              <If
                when={Boolean(effectiveTargetDir())}
                else={
                  <Text
                    testID="env-editor-no-dir"
                    style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                    class="text-muted-foreground"
                  >
                    {t("settings.env.editorNoDir")}
                  </Text>
                }
              >
                <TruncText
                  testID="env-editor-target-dir"
                  tooltip={tip(effectiveTargetDir() ?? "")}
                  style={{
                    numberOfLines: 1,
                    textOverflow: "ellipsis",
                    fontSize: FONT_SIZE.caption,
                    lineHeight: LINE_HEIGHT.caption,
                    fontFamily: MONO,
                  }}
                  class="text-secondary-foreground"
                >
                  {abbreviateHome(effectiveTargetDir() ?? "")}
                </TruncText>
              </If>
            </View>
          </SectionRow>

          <SectionRow>
            <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[8] }}>
              <Btn
                testID="env-editor-gen-vscode-btn"
                label={t("settings.env.editorVscode")}
                disabled={editorBusy() || !effectiveTargetDir()}
                onPress={() => void handleEditorSetup("vscode")}
              />
              <Btn
                testID="env-editor-gen-clangd-btn"
                label={t("settings.env.editorClangd")}
                disabled={editorBusy() || !effectiveTargetDir()}
                onPress={() => void handleEditorSetup("clangd")}
              />
              <Btn
                testID="env-editor-gen-all-btn"
                label={editorBusy() ? t("settings.env.editorGenerating") : t("settings.env.editorAll")}
                disabled={editorBusy() || !effectiveTargetDir()}
                onPress={() => void handleEditorSetup("all")}
              />
            </View>
          </SectionRow>

          <If when={editorResult() !== null}>
            {() => {
              const res = () => editorResult()!;
              return (
                <SectionRow>
                  <View testID="env-editor-result-list" style={{ gap: SPACE[6] }}>
                    <Each of={res().files} key={(f) => f.relative_path}>
                      {(file) => (
                        <View
                          style={{
                            flexDirection: "row",
                            alignItems: "center",
                            justifyContent: "space-between",
                            gap: SPACE[12],
                          }}
                        >
                          <TruncText
                            tooltip={tip(file().path)}
                            style={{
                              flex: 1,
                              minWidth: 0,
                              numberOfLines: 1,
                              textOverflow: "ellipsis",
                              fontSize: FONT_SIZE.caption,
                              lineHeight: LINE_HEIGHT.caption,
                              fontFamily: MONO,
                            }}
                            class="text-foreground"
                          >
                            {file().relative_path}
                          </TruncText>
                          <View
                            style={{
                              paddingLeft: SPACE[6],
                              paddingRight: SPACE[6],
                              paddingTop: SPACE[2],
                              paddingBottom: SPACE[2],
                              borderRadius: RADIUS.xs,
                              flexShrink: 0,
                            }}
                            class="bg-muted"
                          >
                            <Text
                              style={{
                                fontSize: FONT_SIZE.micro,
                                fontWeight: FONT_WEIGHT.semibold,
                                numberOfLines: 1,
                                textOverflow: "ellipsis",
                              }}
                              class={editorFileStatusClass(file().status)}
                            >
                              {editorFileStatusLabel(file().status)}
                            </Text>
                          </View>
                        </View>
                      )}
                    </Each>
                  </View>
                </SectionRow>
              );
            }}
          </If>
        </Section>
      </View>

      <PracticeSettingsSections pickFolder={pickFolderCall} />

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
            <Section separated title={t("settings.lc.title")} description={t("settings.lc.desc")}>
              <SectionRow first>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.lc.mirrorLabel")}
                  </Text>
                  <Input
                    testID="lc-mirror-input"
                    value={lcMirror()}
                    placeholder={t("settings.lc.mirrorPlaceholder")}
                    onChange={(e) => lcMirror.set(e.value)}
                    class="bg-muted border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                    style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                  />
                </View>
              </SectionRow>
              <SectionRow>
                <View style={{ gap: SPACE[6] }}>
                  <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                    {t("settings.lc.localRepoLabel")}
                  </Text>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                    <Input
                      testID="lc-repo-input"
                      value={lcLocalRepo()}
                      placeholder={t("settings.lc.localRepoPlaceholder")}
                      onChange={(e) => lcLocalRepo.set(e.value)}
                      class="bg-muted border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                      style={{ flex: 1, height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.caption, fontFamily: MONO }}
                    />
                    <Btn variant="outline" icon="folderOpen" label={t("settings.lc.pickDir")} onPress={() => void pickLcDir()} />
                  </View>
                </View>
              </SectionRow>
              <SectionRow>
                <View style={{ flexDirection: "row", justifyContent: "flex-end" }}>
                  <Btn
                    testID="lc-save-btn"
                    variant={lcDirty() && !lcSaved.active() ? "primary" : "outline"}
                    icon={lcSaved.active() ? "check" : undefined}
                    label={lcSaved.active() ? t("settings.toolchain.applied") : t("settings.toolchain.saveOverride")}
                    disabled={!lcDirty() && !lcSaved.active()}
                    onPress={saveLcConfig}
                    style={{ minWidth: 78 }}
                  />
                </View>
              </SectionRow>
            </Section>

            <View style={{ paddingLeft: SPACE[16], gap: SPACE[6] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
                {t("settings.toolchain.advancedPath")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
                {t("settings.toolchain.advancedEnv")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.body }} class="text-muted-foreground">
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
        showToast({ tone: "issues", text: report.error });
        return;
      }
      presentSyncReportToast(
        report.platforms ?? [],
        ojPlugins(),
        () => syncOverviewFromStore(false),
      );
    } catch (err) {
      showToast({
        tone: "issues",
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      syncing.set(false);
    }
  };

  const toggleAutoSync = (enabled: boolean) => {
    const res = preview.setAutoSyncOnStartup(enabled);
    if (res.ok) {
      syncOverviewFromStore(false);
    } else if (res.error) {
      showToast({ tone: "issues", text: res.error });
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
        text: zhEn(`已信任并启用「${plugin.name}」`, `Trusted and enabled "${plugin.name}"`),
      });
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const cancelTrustPlugin = () => {
    if (!pendingTrustPlugin()) return;
    pendingTrustPlugin.set(undefined);
    showToast({
      tone: "info",
      text: zhEn("插件已安装，待确认信任后可用", "Plugin installed; awaiting trust confirmation"),
    });
  };

  const executeUninstall = (plugin: ExtendedPluginSummary) => {
    const res = preview.uninstallPlugin(plugin.id);
    if (res.ok) {
      if (plugin.isLinked) {
        showToast({
          tone: "info",
          text: zhEn(`已取消开发链接「${plugin.name}」`, `Unlinked "${plugin.name}"`),
        });
      } else if (isOverridesBuiltin(plugin)) {
        showToast({
          tone: "success",
          text: zhEn(`已恢复内置版本「${plugin.name}」`, `Restored built-in "${plugin.name}"`),
        });
      } else {
        showToast({
          tone: "info",
          text: zhEn(`已卸载「${plugin.name}」`, `Uninstalled "${plugin.name}"`),
        });
      }
      syncOverviewFromStore(true);
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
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

  return (
    <View testID="settings-accounts-pane" style={{ gap: SPACE[32] }}>
      <Section title={t("settings.plugins.ojAccountsSection")}>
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
                  tooltip={!hasConfiguredAccount() ? tip(t("settings.plugins.fillAccountFirst")) : undefined}
                  onPress={() => void runManualSync(false)}
                />
                <AppMenu
                  align="end"
                  entries={syncMoreEntries()}
                  onSelect={(id) => {
                    if (id === "fullSync") void runManualSync(true);
                  }}
                  trigger={<MoreTrigger testID="plugins-sync-more" />}
                />
              </View>
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.plugins.syncNowLabel")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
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
                title={zhEn(`卸载「${plugin().name}」？`, `Uninstall "${plugin().name}"?`)}
                description={zhEn(
                  "将从本地扩展目录中移除此 OJ 插件。你随时可以通过「添加 OJ…」重新安装。",
                  "This removes the OJ plugin from your local directory. You can reinstall it anytime via Add OJ.",
                )}
              />
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
                <Btn
                  testID="plugin-uninstall-cancel"
                  label={zhEn("取消", "Cancel")}
                  variant="outline"
                  onPress={() => pendingUninstall.set(undefined)}
                />
                <Btn
                  testID="plugin-uninstall-confirm"
                  label={zhEn("卸载", "Uninstall")}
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
    <View style={{ gap: SPACE[16] }}>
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
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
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
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
            {t("settings.appearance.languageDesc")}
          </Text>
        </View>
      </SectionRow>
      <View style={{ gap: SPACE[12], paddingTop: SPACE[2], paddingBottom: SPACE[2] }}>
        <View style={{ gap: SPACE[2] }}>
          <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
            {t("settings.appearance.colorPreset")}
          </Text>
          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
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
                  class={`${selected() ? "bg-accent border-ring" : "bg-muted/45 border-border/70 hover:bg-muted"} ${FOCUS_RING}`}
                  style={{
                    height: ROW.list,
                    borderWidth: 1,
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
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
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
  );
}

/** Settings → 编辑器 (P-5): font size, line height ratio, ligatures, Vim mode. */
function EditorPane() {
  const isDefaultTypography = () =>
    editorFontSize() === DEFAULT_EDITOR_FONT_SIZE &&
    editorLineHeight() === DEFAULT_EDITOR_LINE_HEIGHT &&
    editorLigatures() === DEFAULT_EDITOR_LIGATURES;

  const decFontSize = () => updateEditorFontSize(Math.max(MIN_FONT_SIZE, editorFontSize() - FONT_SIZE_STEP));
  const incFontSize = () => updateEditorFontSize(Math.min(MAX_FONT_SIZE, editorFontSize() + FONT_SIZE_STEP));
  const decLineHeight = () => updateEditorLineHeight(Math.max(MIN_LINE_HEIGHT, Number((editorLineHeight() - LINE_HEIGHT_STEP).toFixed(2))));
  const incLineHeight = () => updateEditorLineHeight(Math.min(MAX_LINE_HEIGHT, Number((editorLineHeight() + LINE_HEIGHT_STEP).toFixed(2))));

  return (
    <View style={{ gap: SPACE[16] }}>
      <View style={{ gap: SPACE[16] }}>
        <SectionRow
          first
          trailing={
            <Stepper
              testIDPrefix="editor-font-size"
              valueLabel={`${editorFontSize().toFixed(1).replace(/\.0$/, "")}px`}
              canDec={editorFontSize() > MIN_FONT_SIZE}
              canInc={editorFontSize() < MAX_FONT_SIZE}
              onDec={decFontSize}
              onInc={incFontSize}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.fontSize")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.editor.fontSizeDesc")}
            </Text>
          </View>
        </SectionRow>

        <SectionRow
          trailing={
            <Stepper
              testIDPrefix="editor-line-height"
              valueLabel={editorLineHeight().toFixed(2)}
              canDec={editorLineHeight() > MIN_LINE_HEIGHT}
              canInc={editorLineHeight() < MAX_LINE_HEIGHT}
              onDec={decLineHeight}
              onInc={incLineHeight}
            />
          }
        >
          <View style={{ gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("settings.editor.lineHeight")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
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
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
              {t("settings.editor.ligaturesDesc")}
            </Text>
          </View>
        </SectionRow>
      </View>
      <If when={!isDefaultTypography()}>
        <View style={{ flexDirection: "row", justifyContent: "flex-end" }}>
          <Btn label={t("common.restoreDefault")} icon="rotateCcw" variant="ghost" onPress={resetEditorTypography} />
        </View>
      </If>
    </View>
  );
}

export function AboutPane(props?: { devShell?: boolean }) {
  const about = readAboutInfo();
  const devShell = props?.devShell ?? isDevShell();
  const copiedDiag = signal(false);
  const checkingUpdate = signal(false);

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
            class="text-muted-foreground"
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
              <Switch
                testID="preview-updates-switch"
                checked={previewUpdates()}
                onChange={(e) => setPreviewUpdates(e.checked)}
                trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
              />
            }
          >
            <View style={{ gap: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("settings.about.previewUpdates")}
              </Text>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                {t("settings.about.previewUpdatesDesc")}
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
            <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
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
  const navItems = computed(() => orderedSettingsNavItems(spaceHidden("authoring")));

  const active = () => settingsSection();
  const activeIndex = () => Math.max(0, navItems().findIndex((it) => it.id === active()));
  const activeNavItem = () => navItems()[activeIndex()] ?? navItems()[0]!;

  return (
    <View style={{ flex: 1, flexDirection: "row" }} class="bg-card">
      {/* Left section rail (no redundant "设置" header per D-6 & D-8) */}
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
        <View style={{ flex: 1, paddingTop: SPACE[12], paddingLeft: SPACE[8], paddingRight: SPACE[8], paddingBottom: SPACE[8] }}>
          <View style={{ gap: NAV_ITEM_GAP }}>
            <View
              class="bg-accent"
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                top: 0,
                height: NAV_ITEM_HEIGHT,
                borderRadius: RADIUS.sm,
                transform: `translateY(${activeIndex() * (NAV_ITEM_HEIGHT + NAV_ITEM_GAP)}px)`,
                ...indicatorTransition(),
              }}
            />
            <Each of={navItems()} key={(it) => it.id}>
              {(item) => {
                const selected = () => active() === item().id;
                const subdued = () => Boolean(item().subdued && !selected());
                return (
                  <View
                    testID={`settings-nav-${item().id}`}
                    onPress={() => settingsSection.set(item().id)}
                    class={selected() ? FOCUS_RING : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      height: NAV_ITEM_HEIGHT,
                      paddingLeft: SPACE[12],
                      paddingRight: SPACE[12],
                      borderRadius: RADIUS.sm,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[8],
                      opacity: subdued() ? 0.65 : 1,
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
                        fontSize: FONT_SIZE.body,
                        lineHeight: LINE_HEIGHT.body,
                        fontWeight: selected() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class={selected() ? "text-foreground" : subdued() ? "text-muted-foreground" : "text-secondary-foreground"}
                    >
                      {t(item().labelKey)}
                    </Text>
                  </View>
                );
              }}
            </Each>
          </View>
        </View>
      </View>

      {/* Right detail pane: full-width Scroll (scrollbar flush right) with centered 680px reading column */}
      <View style={{ flex: 1, minWidth: 0, flexDirection: "column" }} class="bg-card">
        <DetailHeader bordered title={t(activeNavItem().labelKey)} />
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
            <If when={active() === "layout"}>
              <LayoutPane active={isActive()} />
            </If>
            <If when={active() === "toolchain"}>
              <ToolchainPane />
            </If>
            <If when={active() === "accounts"}>
              <AccountsPane />
            </If>
            <If when={active() === "extensions"}>
              <ExtensionsPane />
            </If>
            <If when={active() === "appearance"}>
              <AppearancePane />
            </If>
            <If when={active() === "sidebar"}>
              <View style={{ gap: SPACE[12] }}>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-muted-foreground">
                  {t("settings.navLayout.desc")}
                </Text>
                <NavLayoutPane />
              </View>
            </If>
            <If when={active() === "editor"}>
              <EditorPane />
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
