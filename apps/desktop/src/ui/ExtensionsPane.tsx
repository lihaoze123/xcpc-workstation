// Settings → Extensions (Phase 9D §5.1): the single place to manage every plugin — installed
// and installable entries from the subscribed repositories, updates, uninstall, trust,
// plugin credentials and the repository sources — filtered by six user-facing categories.

import { computed, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import type { PluginRepoConfigJs, PluginSummaryJs } from "xcpc-workstation/native";
import { EXT_CATEGORIES, type ExtCategory, type ExtFilter } from "./extensionCategories";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { Btn, Chevron, createTransientFlag, FOCUS_RING, IconBtn, tip, TruncText } from "./kit";
import { FilterEmpty, PageLoading, Section, SectionRow, Spacer } from "./layout";
import { AppMenu, MoreTrigger, type MenuEntry } from "./Menu";
import { DialogHeader, Modal } from "./Modal";
import {
  CredentialRows,
  isOverridesBuiltin,
  isPendingTrust,
  PluginBadges,
  type ExtendedPluginSummary,
} from "./OjAccountsCard";
import { PluginTrustModal } from "./PluginTrustModal";
import {
  busyStages,
  catalogItems,
  deferTrustToast,
  ensureCatalog,
  fetchedRepoNames,
  finishInstall,
  buildExtensionRows,
  hasDistinctRepoName,
  installCatalogEntry,
  installedPlugins,
  loadCatalog,
  loadingCatalog,
  recommendedPackRows,
  repoErrors,
  trustInstalledPlugin,
  type CatalogEntryItem,
} from "./extensionCatalog";
export { buildExtensionRows } from "./extensionCatalog";
import {
  cachedPluginsOverview,
  extensionsFilter,
  goInfoWiki,
  notifyPluginsChanged,
  openToolPlugin,
  pluginsRevision,
  preview,
  refreshPluginsOverview,
  syncPrefsCache,
} from "./store";
import { MONO } from "./theme";
import { showToast } from "./Toast";
import { formatPluginError } from "./tools/pluginErrors";
import { parseJsonReport, type PluginToolGroup } from "./tools/types";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "./tokens";
import {
  formatMissingExtensionsSummary,
  hasMissingExtensions,
  openMissingExtensionsModal,
  workspaceMissingExtensions,
} from "./workspaceProfile";

const DEFAULT_OFFICIAL_REPO_URL =
  "https://github.com/lihaoze123/xcpc-plugins/releases/download/official-latest/index.json";

function isOfficialRepo(repo: PluginRepoConfigJs): boolean {
  const url = repo.url.trim();
  if (url === DEFAULT_OFFICIAL_REPO_URL) return true;
  if (url.includes("lihaoze123/xcpc-plugins")) return true;
  if ((repo.name ?? "").trim() === "XCPC Official Plugins") return true;
  return false;
}

function CategoryTag(props: { category: ExtCategory }) {
  const labelKey = () => EXT_CATEGORIES.find((c) => c.id === props.category)!.labelKey;
  return (
    <View
      class="bg-muted"
      style={{
        paddingLeft: SPACE[4],
        paddingRight: SPACE[4],
        paddingTop: SPACE[2],
        paddingBottom: SPACE[2],
        borderRadius: RADIUS.xs,
      }}
    >
      <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
        {t(labelKey())}
      </Text>
    </View>
  );
}

const repos = (): PluginRepoConfigJs[] => cachedPluginsOverview()?.repos ?? [];

interface OfficialRepoMirrorConfig {
  mirror_url?: string | null;
  default_mirror_url: string;
  effective_mirror_url?: string | null;
  prefer_mirror: boolean;
}

function readOfficialMirrorConfig(): OfficialRepoMirrorConfig {
  const fallback: OfficialRepoMirrorConfig = {
    mirror_url: null,
    default_mirror_url: "https://ghfast.top/",
    effective_mirror_url: "https://ghfast.top/",
    prefer_mirror: false,
  };
  try {
    if (typeof preview.getOfficialPluginRepoMirror !== "function") return fallback;
    const res = preview.getOfficialPluginRepoMirror();
    if (!res?.ok || !res.reportJson) return fallback;
    const parsed = JSON.parse(res.reportJson) as Partial<OfficialRepoMirrorConfig>;
    return {
      mirror_url: parsed.mirror_url ?? null,
      default_mirror_url: parsed.default_mirror_url || fallback.default_mirror_url,
      effective_mirror_url: parsed.effective_mirror_url ?? null,
      prefer_mirror: Boolean(parsed.prefer_mirror),
    };
  } catch {
    return fallback;
  }
}

export function ExtensionsPane() {
  ensureCatalog();

  const newRepoUrl = signal("");
  const initialMirror = readOfficialMirrorConfig();
  const mirrorPrefer = signal(initialMirror.prefer_mirror);
  const mirrorUrlInput = signal(initialMirror.mirror_url ?? "");
  const defaultMirrorUrl = signal(initialMirror.default_mirror_url);
  const pendingRemoveRepo = signal<PluginRepoConfigJs | undefined>(undefined);
  const pendingTrustPlugin = signal<ExtendedPluginSummary | undefined>(undefined);
  const pendingUninstall = signal<ExtendedPluginSummary | undefined>(undefined);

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
    const picked = await preview.pickFolder({
      title: t("settings.lc.localRepoLabel"),
    });
    if (!picked.cancelled && picked.path) {
      lcLocalRepo.set(picked.path);
    }
  };

  const saveMirrorConfig = async (nextUrl: string | null, nextPrefer: boolean, toastText?: string) => {
    if (typeof preview.setOfficialPluginRepoMirror !== "function") return;
    const res = preview.setOfficialPluginRepoMirror(nextUrl, nextPrefer);
    if (!res.ok) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
      return;
    }
    if (res.reportJson) {
      try {
        const parsed = JSON.parse(res.reportJson) as Partial<OfficialRepoMirrorConfig>;
        mirrorPrefer.set(Boolean(parsed.prefer_mirror));
        mirrorUrlInput.set(parsed.mirror_url ?? "");
        if (parsed.default_mirror_url) defaultMirrorUrl.set(parsed.default_mirror_url);
      } catch {
        // Keep optimistic UI state on parse error.
      }
    }
    if (toastText) showToast({ tone: "success", text: toastText });
    await loadCatalog();
  };

  const hasOfficialRepo = computed(() => repos().some(isOfficialRepo));
  const resolvedRepoName = (repo: PluginRepoConfigJs): string | undefined => {
    if (hasDistinctRepoName(repo)) return repo.name!.trim();
    const fetched = fetchedRepoNames()[repo.url.trim()];
    if (fetched && fetched !== repo.url.trim()) return fetched;
    return undefined;
  };

  const rows = computed(() => buildExtensionRows(catalogItems(), installedPlugins()));
  const visibleRows = computed(() => {
    const filter = extensionsFilter();
    return filter === "all" ? rows() : rows().filter((r) => r.categories.includes(filter));
  });

  const filterMenuEntries = computed<MenuEntry[]>(() => [
    { id: "all", label: t("ext.cat.all"), checked: extensionsFilter() === "all" },
    ...EXT_CATEGORIES.map((c) => ({ id: c.id, label: t(c.labelKey), checked: extensionsFilter() === c.id })),
  ]);
  const currentFilterLabel = () => {
    const f = extensionsFilter();
    if (f === "all") return t("ext.cat.all");
    const cat = EXT_CATEGORIES.find((c) => c.id === f);
    return cat ? t(cat.labelKey) : t("ext.cat.all");
  };

  // S16: Lightweight "装常用推荐" entry at the top of Extensions for uninstalled recommended catalog items
  const recommendedUninstalled = computed(() =>
    recommendedPackRows(catalogItems(), installedPlugins()).filter((r) => !r.installed && Boolean(r.catalog)),
  );
  const installingRecommended = signal(false);
  const installRecommended = async () => {
    const list = recommendedUninstalled();
    if (list.length === 0 || installingRecommended()) return;
    installingRecommended.set(true);
    try {
      for (const r of list) {
        if (r.catalog) await installFromRepo(r.catalog);
      }
    } finally {
      installingRecommended.set(false);
    }
  };

  const toolPluginIds = computed<Set<string>>(() => {
    void pluginsRevision();
    return new Set(parseJsonReport<PluginToolGroup[]>(preview.pluginListTools(), []).map((g) => g.plugin_id));
  });

  const reloadInstalled = () => {
    refreshPluginsOverview(true);
    notifyPluginsChanged();
  };

  const installFromRepo = async (item: CatalogEntryItem) => {
    const pending = await installCatalogEntry(item);
    if (pending) pendingTrustPlugin.set(pending);
  };

  const installFromDialog = async (kind: "dir" | "zip") => {
    try {
      const res = await preview.installPluginFromDialog(kind, {
        title: kind === "zip" ? t("settings.plugins.installZipTitle") : t("settings.plugins.installDirTitle"),
        buttonLabel: t("settings.plugins.install"),
        filterLabel: kind === "zip" ? t("settings.plugins.zipFilter") : null,
      });
      if (res.cancelled) return;
      if (res.ok) {
        cachedPluginsOverview.set(res.overview ?? refreshPluginsOverview(true));
        const pending = finishInstall(res.pluginId ?? undefined, t("settings.plugins.installSuccess", { id: res.pluginId ?? "" }));
        if (pending) pendingTrustPlugin.set(pending);
      } else if (res.error) {
        showToast({ tone: "issues", text: formatPluginError(res.error) });
      }
    } catch (err) {
      showToast({ tone: "issues", text: formatPluginError(err instanceof Error ? err.message : String(err)) });
    }
  };

  const togglePluginEnabled = (plugin: ExtendedPluginSummary, next: boolean) => {
    const res = preview.setPluginEnabled(plugin.id, next);
    if (res.ok) reloadInstalled();
    else if (res.error) showToast({ tone: "issues", text: formatPluginError(res.error) });
  };

  const exportBuiltin = (plugin: ExtendedPluginSummary) => {
    const res = preview.exportBuiltinPlugin(plugin.id);
    if (res.ok) {
      showToast({ tone: "success", text: t("settings.plugins.exported") });
      reloadInstalled();
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const executeUninstall = (plugin: ExtendedPluginSummary) => {
    const res = preview.uninstallPlugin(plugin.id);
    if (res.ok) {
      if (plugin.isLinked) {
        showToast({ tone: "info", text: t("ext.unlinked", { name: plugin.name }) });
      } else if (isOverridesBuiltin(plugin)) {
        showToast({ tone: "success", text: t("ext.restoredBuiltIn", { name: plugin.name }) });
      } else {
        showToast({ tone: "info", text: t("ext.uninstalled", { name: plugin.name }) });
      }
      reloadInstalled();
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const confirmTrustPlugin = (plugin: PluginSummaryJs) => {
    pendingTrustPlugin.set(undefined);
    trustInstalledPlugin(plugin);
  };

  const cancelTrustPlugin = () => {
    if (!pendingTrustPlugin()) return;
    pendingTrustPlugin.set(undefined);
    deferTrustToast();
  };

  const addRepo = async () => {
    const url = newRepoUrl().trim();
    if (!url) return;
    const res = preview.addPluginRepo(url);
    if (res.ok) {
      newRepoUrl.set("");
      showToast({ tone: "success", text: t("ext.repositoryAdded") });
      await loadCatalog();
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const restoreOfficialRepo = async () => {
    const res =
      typeof preview.restoreOfficialPluginRepo === "function"
        ? preview.restoreOfficialPluginRepo()
        : preview.addPluginRepo(DEFAULT_OFFICIAL_REPO_URL);
    if (res.ok) {
      showToast({ tone: "success", text: t("ext.officialRepositoryRestored") });
      await loadCatalog();
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const removeRepo = async (repo: PluginRepoConfigJs) => {
    const res = preview.removePluginRepo(repo.url);
    if (res.ok) {
      showToast({ tone: "info", text: t("ext.repositoryRemoved") });
      await loadCatalog();
    } else if (res.error) {
      showToast({ tone: "issues", text: formatPluginError(res.error) });
    }
  };

  const rowMoreEntries = (inst: ExtendedPluginSummary): MenuEntry[] => {
    const items: MenuEntry[] = [];
    if (inst.origin === "builtin") {
      items.push({ id: "export", label: t("settings.plugins.exportLocalCopy"), icon: "copy" });
    }
    if (inst.isLinked) {
      items.push({ id: "unlink", label: t("ext.unlinkDevPlugin"), icon: "x" });
    } else if (isOverridesBuiltin(inst)) {
      items.push({ id: "revert", label: t("ext.restoreBuiltIn"), icon: "rotateCcw" });
    } else if (inst.origin === "local") {
      items.push({ id: "uninstall", label: t("ext.uninstall"), icon: "trash", destructive: true });
    }
    return items;
  };

  const localInstallMenuEntries = (): MenuEntry[] => [
    { id: "dir", label: t("settings.plugins.installDir"), icon: "folderPlus" },
    { id: "zip", label: t("settings.plugins.installZip"), icon: "fileDown" },
    { separator: true, id: "sep-reload" },
    { id: "reload", label: t("settings.plugins.reloadLocal"), icon: "refreshCw" },
  ];

  const emptyMessage = () =>
    repoErrors().length > 0
      ? t("ext.failedToLoadExtensionCatalogWithMessage", { message: repoErrors()[0]!.message })
      : repos().length === 0
        ? t("ext.noExtensionRepositoriesSubscribedRestore")
        : t("ext.noInstallableExtensionsFoundIn");

  return (
    <View testID="settings-extensions-pane" style={{ gap: SPACE[32] }}>
      <View style={{ gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <AppMenu
            align="start"
            minWidth={160}
            entries={filterMenuEntries()}
            onSelect={(id) => extensionsFilter.set(id as ExtFilter)}
            trigger={
              <View
                testID="ext-filter-dropdown"
                class={`border border-border bg-card hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                style={{
                  height: CONTROL.md,
                  paddingLeft: SPACE[12],
                  paddingRight: SPACE[8],
                  borderRadius: RADIUS.sm,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[6],
                  ...colorTransition(),
                }}
              >
                <Text style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-foreground">
                  {currentFilterLabel()}
                </Text>
                <Chevron size="sm" tone="muted-foreground" />
              </View>
            }
          />
          <If when={recommendedUninstalled().length > 0}>
            <Btn
              testID="ext-install-recommended"
              variant="outline"
              size="sm"
              icon="download"
              disabled={installingRecommended()}
              label={t("ext.installRecommended")}
              onPress={() => void installRecommended()}
            />
          </If>
          <Spacer />
          <IconBtn
            testID="ext-refresh"
            icon="refreshCw"
            size="sm"
            disabled={loadingCatalog()}
            tooltip={tip(t("ext.refreshCatalog"))}
            onPress={() => void loadCatalog()}
          />
          <AppMenu
            align="end"
            entries={localInstallMenuEntries()}
            onSelect={(id) => {
              if (id === "dir" || id === "zip") void installFromDialog(id);
              else if (id === "reload") {
                reloadInstalled();
                void loadCatalog();
              }
            }}
            trigger={<MoreTrigger testID="ext-install-local-menu" />}
          />
        </View>

        <If when={hasMissingExtensions(workspaceMissingExtensions())}>
          <View
            testID="workspace-missing-extensions-banner"
            class="bg-muted/50"
            style={{
              borderRadius: RADIUS.sm,
              padding: SPACE[12],
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[12],
            }}
          >
            <Icon name="package" size="sm" tone="secondary-foreground" />
            <Text
              testID="workspace-missing-extensions-text"
              style={{ flex: 1, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontVariant: ["tabular-nums"] }}
              class="text-foreground"
            >
              {formatMissingExtensionsSummary(workspaceMissingExtensions())}
            </Text>
            <Btn
              testID="workspace-missing-extensions-install"
              variant="primary"
              size="sm"
              label={t("ext.missing.installAction")}
              onPress={() => openMissingExtensionsModal()}
            />
          </View>
        </If>

        <If when={!loadingCatalog() && repoErrors().length > 0 && rows().length > 0}>
          <View
            testID="repo-errors-banner"
            class="bg-muted/50"
            style={{ borderRadius: RADIUS.sm, padding: SPACE[12], gap: SPACE[4] }}
          >
            <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
              <Icon name="triangleAlert" size="sm" tone="destructive" />
              <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                {t("ext.repositorySourceSFailedTo", { count: repoErrors().length })}
              </Text>
            </View>
            <Each of={repoErrors()} key={(e) => `${e.repoUrl}:${e.message}`}>
              {(err) => (
                <TruncText
                  style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, numberOfLines: 2, textOverflow: "ellipsis" }}
                  class="text-secondary-foreground"
                >
                  {err().repoLabel}：{err().message}
                </TruncText>
              )}
            </Each>
          </View>
        </If>

        <If when={loadingCatalog() && rows().length === 0}>
          <View style={{ minHeight: 160, alignItems: "center", justifyContent: "center" }}>
            <PageLoading active={true} />
          </View>
        </If>

        <If when={!loadingCatalog() && rows().length === 0}>
          <FilterEmpty message={emptyMessage()} />
        </If>

        <If when={rows().length > 0 && visibleRows().length === 0}>
          <FilterEmpty
            message={t("ext.filterEmpty")}
            clearLabel={t("ext.showAll")}
            onClear={() => extensionsFilter.set("all")}
          />
        </If>

        <If when={visibleRows().length > 0}>
          <View testID="ext-list">
            <Each of={visibleRows()} key={(r) => r.id}>
              {(row, idx) => {
                const inst = () => row().installed;
                const cat = () => row().catalog;
                const isUpdate = () =>
                  Boolean(inst() && cat() && inst()!.sourceRepo === cat()!.repoUrl && inst()!.version !== cat()!.entry.version);
                const stage = () => busyStages()[row().id];
                const entries = () => (inst() ? rowMoreEntries(inst()!) : []);
                const canOpenTool = () => toolPluginIds().has(row().id);
                const canOpenWiki = () =>
                  Boolean(!canOpenTool() && inst()?.enabled && inst()!.capabilities.includes("knowledge_pack"));
                // OJ credentials are entered next to the account in Settings → Accounts.
                const showCredentials = () =>
                  Boolean(inst() && inst()!.credentials.length > 0 && !inst()!.capabilities.includes("oj_source"));

                return (
                  <View
                    testID={`ext-row-${row().id}`}
                    class="border-border"
                    style={{
                      paddingTop: SPACE[12],
                      paddingBottom: SPACE[12],
                      gap: SPACE[8],
                      borderTopWidth: idx() === 0 ? 0 : 1,
                    }}
                  >
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                      <View style={{ flex: 1, minWidth: 0, gap: SPACE[4] }}>
                        <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[6] }}>
                          <Text
                            style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }}
                            class="text-foreground"
                          >
                            {row().name}
                          </Text>
                          <View
                            testID={`ext-row-tags-${row().id}`}
                            style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}
                          >
                            <Each of={row().categories} key={(c) => c}>
                              {(c) => <CategoryTag category={c()} />}
                            </Each>
                          </View>
                          <If when={Boolean(inst())}>
                            <PluginBadges plugin={inst()!} />
                          </If>
                        </View>
                        <If when={Boolean(row().description)}>
                          <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                            {row().description}
                          </Text>
                        </If>
                      </View>

                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 0 }}>
                        <If when={Boolean(inst()?.lastError)}>
                          <View tooltip={tip(inst()!.lastError!)}>
                            <Icon name="triangleAlert" size="sm" tone="destructive" />
                          </View>
                        </If>

                        <If
                          when={Boolean(inst())}
                          else={
                            <If when={Boolean(cat())}>
                              <Btn
                                testID={`ext-install-${row().id}`}
                                variant="outline"
                                size="sm"
                                disabled={Boolean(stage())}
                                label={stage() ?? t("tools.install")}
                                onPress={() => void installFromRepo(cat()!)}
                                style={{ minWidth: 72 }}
                              />
                            </If>
                          }
                        >
                          <If when={isUpdate()}>
                            <Btn
                              testID={`ext-update-${row().id}`}
                              variant="outline"
                              size="sm"
                              disabled={Boolean(stage())}
                              label={stage() ?? t("ext.update")}
                              onPress={() => void installFromRepo(cat()!)}
                            />
                          </If>
                          <If
                            when={isPendingTrust(inst()!)}
                            else={
                              <>
                                <If when={canOpenTool()}>
                                  <Btn
                                    testID={`ext-open-${row().id}`}
                                    variant="outline"
                                    size="sm"
                                    label={t("ext.open")}
                                    onPress={() => openToolPlugin(row().id)}
                                  />
                                </If>
                                <If when={canOpenWiki()}>
                                  <Btn
                                    testID={`ext-open-wiki-${row().id}`}
                                    variant="outline"
                                    size="sm"
                                    label={t("ext.openWiki")}
                                    onPress={() => goInfoWiki({ pluginId: row().id })}
                                  />
                                </If>
                                <Switch
                                  checked={inst()!.enabled}
                                  onChange={(e) => togglePluginEnabled(inst()!, e.checked)}
                                  trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                                  thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
                                />
                              </>
                            }
                          >
                            <Btn
                              testID={`ext-trust-${row().id}`}
                              variant="outline"
                              size="sm"
                              label={t("ext.trust")}
                              onPress={() => pendingTrustPlugin.set(inst()!)}
                            />
                          </If>
                          <If when={entries().length > 0}>
                            <AppMenu
                              align="end"
                              entries={entries()}
                              onSelect={(id) => {
                                const target = inst()!;
                                if (id === "export") exportBuiltin(target);
                                else if (id === "unlink" || id === "revert") executeUninstall(target);
                                else if (id === "uninstall") pendingUninstall.set(target);
                              }}
                              trigger={<MoreTrigger testID={`ext-more-${row().id}`} />}
                            />
                          </If>
                        </If>
                      </View>
                    </View>

                    <If when={showCredentials()}>
                      <CredentialRows plugin={inst()!} onReload={() => refreshPluginsOverview(false)} />
                    </If>
                  </View>
                );
              }}
            </Each>
          </View>
        </If>
      </View>

      <Section separated title={t("ext.reposTitle")} description={t("ext.reposDesc")}>
        <View testID="repo-manager-panel" style={{ gap: SPACE[12] }}>
          <View
            testID="official-repo-mirror-card"
            style={{ gap: SPACE[8], paddingTop: SPACE[4], paddingBottom: SPACE[4] }}
          >
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
              <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                <Text style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
                  {t("ext.mirror.title")}
                </Text>
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                  {t("ext.mirror.desc")}
                </Text>
              </View>
              <Switch
                testID="official-repo-mirror-switch"
                checked={mirrorPrefer()}
                onChange={(e) => {
                  const val = mirrorUrlInput().trim();
                  void saveMirrorConfig(val === "" ? null : val, e.checked, t("ext.mirror.saved"));
                }}
                trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                thumbClass="size-[14px] m-[2px] rounded-full bg-white shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
              />
            </View>
            <View style={{ flexDirection: "row", gap: SPACE[8], alignItems: "center" }}>
              <Input
                testID="official-repo-mirror-input"
                value={mirrorUrlInput()}
                placeholder={defaultMirrorUrl()}
                autoCapitalize="none"
                autoCorrect={false}
                onChange={(e) => mirrorUrlInput.set(e.value)}
                onSubmit={() => {
                  const val = mirrorUrlInput().trim();
                  void saveMirrorConfig(val === "" ? null : val, mirrorPrefer(), t("ext.mirror.saved"));
                }}
                class="h-8 px-2.5 rounded-md border border-border bg-card text-[12px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors"
                style={{ flex: 1, fontFamily: MONO }}
              />
              <Btn
                testID="official-repo-mirror-save"
                variant="outline"
                size="sm"
                label={t("common.save")}
                onPress={() => {
                  const val = mirrorUrlInput().trim();
                  void saveMirrorConfig(val === "" ? null : val, mirrorPrefer(), t("ext.mirror.saved"));
                }}
              />
              <Btn
                testID="official-repo-mirror-reset"
                variant="ghost"
                size="sm"
                label={t("ext.mirror.reset")}
                onPress={() => void saveMirrorConfig(null, mirrorPrefer(), t("ext.mirror.resetDone"))}
              />
            </View>
          </View>

          <View style={{ flexDirection: "row", gap: SPACE[8], alignItems: "center" }}>
            <Input
              testID="repo-url-input"
              value={newRepoUrl()}
              placeholder="https://.../index.json"
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => newRepoUrl.set(e.value)}
              onSubmit={() => void addRepo()}
              class="h-8 px-2.5 rounded-md border border-border bg-card text-[12px] text-foreground placeholder:text-muted-foreground focus:border-primary focus:ring-1 focus:ring-inset focus:ring-ring transition-colors"
              style={{ flex: 1, fontFamily: MONO }}
            />
            <Btn
              testID="repo-add-btn"
              variant="outline"
              size="sm"
              label={t("ext.add")}
              disabled={!newRepoUrl().trim()}
              onPress={() => void addRepo()}
            />
          </View>

          <If when={!hasOfficialRepo()}>
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
              <Text style={TYPE.caption} class="text-secondary-foreground">
                {t("ext.officialExtensionRepositoryIsNot")}
              </Text>
              <Btn
                testID="repo-restore-official-btn"
                variant="outline"
                size="sm"
                icon="rotateCcw"
                label={t("ext.restoreOfficialRepo")}
                onPress={() => void restoreOfficialRepo()}
              />
            </View>
          </If>

          <If when={repos().length > 0}>
            <View>
              <Each of={repos()} key={(r) => r.url}>
                {(repo, idx) => {
                  const displayName = () => resolvedRepoName(repo());
                  const error = () => repoErrors().find((e) => e.repoUrl.trim() === repo().url.trim())?.message;
                  return (
                    <View
                      class="border-border"
                      style={{
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: SPACE[8],
                        paddingTop: SPACE[8],
                        paddingBottom: SPACE[8],
                        borderTopWidth: idx() === 0 ? 0 : 1,
                      }}
                    >
                      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                        <If when={Boolean(displayName())}>
                          <TruncText
                            style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
                            class="text-foreground"
                          >
                            {displayName()}
                          </TruncText>
                        </If>
                        <TruncText
                          style={{
                            fontSize: displayName() ? FONT_SIZE.micro : FONT_SIZE.caption,
                            fontFamily: MONO,
                            numberOfLines: 1,
                            textOverflow: "ellipsis",
                          }}
                          class={displayName() ? "text-muted-foreground" : "text-foreground"}
                        >
                          {repo().url}
                        </TruncText>
                        <If when={error()}>
                          {(msg) => (
                            <TruncText
                              style={{ fontSize: FONT_SIZE.micro, numberOfLines: 2, textOverflow: "ellipsis" }}
                              class="text-destructive"
                            >
                              {msg()}
                            </TruncText>
                          )}
                        </If>
                      </View>
                      <Btn
                        testID={`repo-remove-${repo().url}`}
                        variant="ghost"
                        size="sm"
                        label={t("ext.remove")}
                        onPress={() => pendingRemoveRepo.set(repo())}
                      />
                    </View>
                  );
                }}
              </Each>
            </View>
          </If>
        </View>
      </Section>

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
              class="bg-card border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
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
                class="bg-card border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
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

      <Modal
        open={pendingRemoveRepo() !== undefined}
        onClose={() => pendingRemoveRepo.set(undefined)}
        width={420}
        testID="repo-remove-confirm-modal"
      >
        <If when={pendingRemoveRepo()}>
          {(repo) => (
            <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
              <DialogHeader
                icon="trash"
                tone="destructive"
                title={t("ext.removeExtensionRepository")}
                description={
                  isOfficialRepo(repo())
                    ? t("ext.removingTheOfficialRepositoryHides")
                    : t("ext.extensionsWillNoLongerBe", { url: repo().url })
                }
              />
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
                <Btn
                  testID="repo-remove-cancel"
                  variant="outline"
                  size="sm"
                  label={t("common.cancel")}
                  onPress={() => pendingRemoveRepo.set(undefined)}
                />
                <Btn
                  testID="repo-remove-confirm"
                  variant="danger"
                  size="sm"
                  label={t("ext.remove")}
                  onPress={() => {
                    const target = repo();
                    pendingRemoveRepo.set(undefined);
                    void removeRepo(target);
                  }}
                />
              </View>
            </View>
          )}
        </If>
      </Modal>

      <Modal
        open={pendingUninstall() !== undefined}
        onClose={() => pendingUninstall.set(undefined)}
        width={420}
        testID="ext-uninstall-modal"
      >
        <If when={pendingUninstall()}>
          {(plugin) => (
            <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
              <DialogHeader
                icon="trash"
                tone="destructive"
                title={t("ext.uninstallConfirmTitle", { name: plugin().name })}
                description={t("ext.thisRemovesTheExtensionFrom")}
              />
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
                <Btn
                  testID="ext-uninstall-cancel"
                  label={t("common.cancel")}
                  variant="outline"
                  onPress={() => pendingUninstall.set(undefined)}
                />
                <Btn
                  testID="ext-uninstall-confirm"
                  label={t("ext.uninstall")}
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

      <PluginTrustModal plugin={pendingTrustPlugin()} onConfirm={confirmTrustPlugin} onCancel={cancelTrustPlugin} />
    </View>
  );
}
