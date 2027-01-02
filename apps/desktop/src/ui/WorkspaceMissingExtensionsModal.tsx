// Confirmation & batch install modal for missing extensions declared in `.xcpc/profile.toml`
// (Phase 13 Batch 2, spec §2.4). Never installs silently: fetches index metadata & previews
// combined permissions first, then hands any permissioned plugins to the shared `PluginTrustModal`
// for a single human trust confirmation before applying each plugin's declared `enabled` state.

import { computed, effect, Scroll, signal, Text, View } from "nsh";
import type { PluginSummaryJs } from "xcpc-workstation/native";
import {
  catalogItems,
  deferTrustToast,
  installedPlugins,
  loadCatalog,
  trustInstalledPluginsBatch,
  type CatalogEntryItem,
} from "./extensionCatalog";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { Btn, IconBtn, tip, TruncText } from "./kit";
import { PageLoading } from "./layout";
import { DialogHeader, Modal } from "./Modal";
import { isPendingTrust, type ExtendedPluginSummary } from "./OjAccountsCard";
import { PluginTrustModal } from "./PluginTrustModal";
import { preview } from "./store/bridge";
import { cachedPluginsOverview, notifyPluginsChanged, refreshPluginsOverview } from "./store/plugins";
import { refreshMissingExtensions } from "./store/workspace";
import { MONO } from "./theme";
import { showToast } from "./Toast";
import { formatPluginError } from "./tools/pluginErrors";
import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "./tokens";
import {
  closeMissingExtensionsModal,
  hasMissingExtensions,
  mergeCatalogPermissions,
  missingExtensionsModalOpen,
  workspaceMissingExtensions,
  type MissingExtensionPlugin,
} from "./workspaceProfile";

export interface ResolvedMissingPluginPlan {
  id: string;
  enabled: boolean;
  catalog?: CatalogEntryItem;
}

export function resolveMissingPluginPlans(
  missingPlugins: readonly MissingExtensionPlugin[],
  catalog: readonly CatalogEntryItem[],
): ResolvedMissingPluginPlan[] {
  const byId = new Map<string, CatalogEntryItem>();
  for (const item of catalog) {
    if (!byId.has(item.entry.id)) {
      byId.set(item.entry.id, item);
    }
  }
  return missingPlugins.map((p) => ({
    id: p.id,
    enabled: p.enabled,
    catalog: byId.get(p.id),
  }));
}

export function applyDesiredEnabledStates(
  desiredEnabled: ReadonlyMap<string, boolean>,
  setEnabled: (id: string, enabled: boolean) => { ok: boolean },
): string[] {
  const updated: string[] = [];
  for (const [id, enabled] of desiredEnabled.entries()) {
    if (!enabled) {
      const res = setEnabled(id, false);
      if (res.ok) updated.push(id);
    }
  }
  return updated;
}

export function WorkspaceMissingExtensionsModal() {
  const loadingIndex = signal(false);
  const installing = signal(false);
  const previewExtraCatalog = signal<CatalogEntryItem[]>([]);
  const fetchErrors = signal<string[]>([]);
  const pendingBatchTrust = signal<readonly ExtendedPluginSummary[] | undefined>(undefined);
  const pendingDesiredEnabled = signal<Map<string, boolean>>(new Map());

  const open = computed(() => missingExtensionsModalOpen());
  const diff = computed(() => workspaceMissingExtensions());

  const combinedCatalog = computed<CatalogEntryItem[]>(() => {
    const out: CatalogEntryItem[] = [];
    const seen = new Set<string>();
    for (const item of [...catalogItems(), ...previewExtraCatalog()]) {
      if (seen.has(item.entry.id)) continue;
      seen.add(item.entry.id);
      out.push(item);
    }
    return out;
  });

  const pluginPlans = computed<ResolvedMissingPluginPlan[]>(() =>
    resolveMissingPluginPlans(diff().missingPlugins, combinedCatalog()),
  );

  const mergedPermissions = computed(() =>
    mergeCatalogPermissions(
      pluginPlans()
        .map((p) => p.catalog?.entry)
        .filter((e): e is NonNullable<typeof e> => Boolean(e)),
    ),
  );

  const hasPermissionPreview = computed(
    () =>
      mergedPermissions().domains.length > 0 ||
      mergedPermissions().workspaceRead ||
      mergedPermissions().workspaceWrite,
  );

  const canInstall = computed(() => {
    const d = diff();
    if (!hasMissingExtensions(d)) return false;
    if (d.missingRepos.length > 0) return true;
    return pluginPlans().some((p) => Boolean(p.catalog));
  });

  const loadPreviewIndexes = async () => {
    loadingIndex.set(true);
    fetchErrors.set([]);
    previewExtraCatalog.set([]);
    try {
      const latestDiff = refreshMissingExtensions({ notify: false });
      if (catalogItems().length === 0) {
        await loadCatalog();
      }
      const extra: CatalogEntryItem[] = [];
      const errors: string[] = [];
      if (typeof preview.fetchPluginRepoCatalog === "function") {
        for (const repo of latestDiff.missingRepos) {
          try {
            const res = await preview.fetchPluginRepoCatalog(repo.url);
            if (!res?.ok) {
              errors.push(`${repo.name || repo.url} ${formatPluginError(res?.error, t("ext.unableToReachRepository"))}`);
              continue;
            }
            for (const entry of res.plugins ?? []) {
              extra.push({
                repoUrl: repo.url,
                repoName: res.name || repo.name || repo.url,
                entry,
              });
            }
          } catch (err) {
            errors.push(
              `${repo.name || repo.url} ${formatPluginError(err instanceof Error ? err.message : String(err))}`,
            );
          }
        }
      }
      previewExtraCatalog.set(extra);
      fetchErrors.set(errors);
    } finally {
      loadingIndex.set(false);
    }
  };

  effect(() => {
    if (!open()) return;
    void loadPreviewIndexes();
  });

  const close = () => {
    if (installing()) return;
    closeMissingExtensionsModal();
  };

  const runInstall = async () => {
    if (installing() || loadingIndex()) return;
    installing.set(true);
    const currentDiff = diff();
    const desiredMap = new Map<string, boolean>(currentDiff.missingPlugins.map((p) => [p.id, p.enabled]));
    let addedRepos = 0;
    let installedCount = 0;
    let failedCount = 0;
    const changedIds: string[] = [];

    try {
      for (const repo of currentDiff.missingRepos) {
        const res = preview.addPluginRepo(repo.url);
        if (res.ok) {
          addedRepos += 1;
        } else {
          failedCount += 1;
        }
      }

      if (addedRepos > 0) {
        await loadCatalog();
      }

      const plans = resolveMissingPluginPlans(currentDiff.missingPlugins, combinedCatalog());
      for (const plan of plans) {
        if (!plan.catalog) {
          failedCount += 1;
          continue;
        }
        try {
          const res = await preview.installPluginFromRepo(plan.catalog.repoUrl, plan.id);
          if (res.ok) {
            if (res.overview) cachedPluginsOverview.set(res.overview);
            installedCount += 1;
            changedIds.push(plan.id);
          } else {
            failedCount += 1;
          }
        } catch {
          failedCount += 1;
        }
      }

      refreshPluginsOverview(true);
      const installedById = new Map(installedPlugins().map((p) => [p.id, p]));
      const awaitingTrust: ExtendedPluginSummary[] = [];
      for (const id of changedIds) {
        const inst = installedById.get(id);
        if (inst && isPendingTrust(inst)) {
          awaitingTrust.push(inst);
        }
      }

      closeMissingExtensionsModal();

      if (awaitingTrust.length > 0) {
        // Apply desired `enabled: false` immediately for plugins that did not need trust.
        const untrustedSet = new Set(awaitingTrust.map((p) => p.id));
        const immediateDisabled = new Map<string, boolean>();
        for (const id of changedIds) {
          if (!untrustedSet.has(id) && desiredMap.get(id) === false) {
            immediateDisabled.set(id, false);
          }
        }
        if (immediateDisabled.size > 0) {
          applyDesiredEnabledStates(immediateDisabled, (id, en) => preview.setPluginEnabled(id, en));
          refreshPluginsOverview(true);
        }
        if (changedIds.length > 0) notifyPluginsChanged(changedIds);
        pendingDesiredEnabled.set(desiredMap);
        pendingBatchTrust.set(awaitingTrust);
        return;
      }

      if (changedIds.length > 0) {
        const disabledMap = new Map<string, boolean>();
        for (const id of changedIds) {
          if (desiredMap.get(id) === false) disabledMap.set(id, false);
        }
        if (disabledMap.size > 0) {
          applyDesiredEnabledStates(disabledMap, (id, en) => preview.setPluginEnabled(id, en));
        }
        refreshPluginsOverview(true);
        notifyPluginsChanged(changedIds);
      } else {
        refreshMissingExtensions({ notify: false });
      }

      const okTotal = installedCount + (installedCount === 0 ? addedRepos : 0);
      if (installedCount > 0) {
        showToast({
          tone: failedCount > 0 ? "info" : "success",
          text:
            failedCount > 0
              ? t("ext.missing.partialToast", { ok: installedCount, failed: failedCount })
              : t("ext.missing.doneToast", { count: installedCount }),
        });
      } else if (addedRepos > 0) {
        showToast({
          tone: failedCount > 0 ? "info" : "success",
          text:
            failedCount > 0
              ? t("ext.missing.partialToast", { ok: okTotal, failed: failedCount })
              : t("ext.missing.reposAddedToast", { count: addedRepos }),
        });
      } else if (failedCount > 0) {
        showToast({ tone: "issues", text: t("ext.missing.failedToast") });
      }
    } finally {
      installing.set(false);
    }
  };

  return (
    <>
      <Modal open={open()} onClose={close} width={520} testID="workspace-missing-extensions-modal">
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[12] }}>
            <View style={{ flex: 1 }}>
              <DialogHeader
                icon="download"
                title={t("ext.missing.modalTitle")}
                description={t("ext.missing.modalDesc")}
              />
            </View>
            <IconBtn
              testID="workspace-missing-extensions-close"
              icon="x"
              tone="muted-foreground"
              tooltip={tip(t("common.close"))}
              onPress={close}
            />
          </View>

          <If
            when={!loadingIndex()}
            else={
              <View
                testID="workspace-missing-extensions-loading"
                style={{ minHeight: 160, alignItems: "center", justifyContent: "center", gap: SPACE[8] }}
              >
                <PageLoading active={true} />
                <Text style={TYPE.caption} class="text-secondary-foreground">
                  {t("ext.missing.loadingIndex")}
                </Text>
              </View>
            }
          >
            <If
              when={hasMissingExtensions(diff())}
              else={
                <View style={{ paddingVertical: SPACE[20], alignItems: "center" }}>
                  <Text style={TYPE.caption} class="text-secondary-foreground">
                    {t("ext.missing.nothingMissing")}
                  </Text>
                </View>
              }
            >
              <Scroll style={{ maxHeight: 340 }}>
                <View style={{ gap: SPACE[16] }}>
                  <If when={diff().missingRepos.length > 0}>
                    <View testID="workspace-missing-repos-section" style={{ gap: SPACE[8] }}>
                      <Text
                        style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                        class="text-secondary-foreground"
                      >
                        {t("ext.missing.reposHeading")}
                      </Text>
                      <View style={{ gap: SPACE[6] }}>
                        <Each of={diff().missingRepos} key={(r) => r.url}>
                          {(repo) => (
                            <View
                              class="bg-muted/50"
                              style={{ borderRadius: RADIUS.sm, padding: SPACE[8], gap: SPACE[2] }}
                            >
                              <If when={Boolean(repo().name.trim())}>
                                <TruncText
                                  style={{
                                    fontSize: FONT_SIZE.body,
                                    lineHeight: LINE_HEIGHT.body,
                                    fontWeight: FONT_WEIGHT.semibold,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class="text-foreground"
                                >
                                  {repo().name}
                                </TruncText>
                              </If>
                              <TruncText
                                style={{
                                  fontSize: FONT_SIZE.caption,
                                  lineHeight: LINE_HEIGHT.caption,
                                  fontFamily: MONO,
                                  numberOfLines: 1,
                                  textOverflow: "ellipsis",
                                }}
                                class="text-secondary-foreground"
                              >
                                {repo().url}
                              </TruncText>
                            </View>
                          )}
                        </Each>
                      </View>
                    </View>
                  </If>

                  <If when={pluginPlans().length > 0}>
                    <View testID="workspace-missing-plugins-section" style={{ gap: SPACE[8] }}>
                      <Text
                        style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                        class="text-secondary-foreground"
                      >
                        {t("ext.missing.pluginsHeading")}
                      </Text>
                      <View style={{ gap: SPACE[6] }}>
                        <Each of={pluginPlans()} key={(p) => p.id}>
                          {(plan) => (
                            <View
                              testID={`workspace-missing-plugin-${plan().id}`}
                              class="bg-muted/50"
                              style={{
                                borderRadius: RADIUS.sm,
                                padding: SPACE[8],
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[8],
                              }}
                            >
                              <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                                <TruncText
                                  style={{
                                    fontSize: FONT_SIZE.body,
                                    lineHeight: LINE_HEIGHT.body,
                                    fontWeight: FONT_WEIGHT.semibold,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                  }}
                                  class="text-foreground"
                                >
                                  {plan().catalog?.entry.name || plan().id}
                                </TruncText>
                                <If when={Boolean(plan().catalog?.entry.description)}>
                                  <TruncText
                                    style={{
                                      fontSize: FONT_SIZE.caption,
                                      lineHeight: LINE_HEIGHT.caption,
                                      numberOfLines: 2,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-secondary-foreground"
                                  >
                                    {plan().catalog?.entry.description ?? ""}
                                  </TruncText>
                                </If>
                                <If when={!plan().catalog}>
                                  <Text style={TYPE.caption} class="text-secondary-foreground">
                                    {t("ext.missing.notFoundInCatalog")}
                                  </Text>
                                </If>
                              </View>
                              <If when={!plan().enabled}>
                                <Text
                                  style={{
                                    fontSize: FONT_SIZE.caption,
                                    lineHeight: LINE_HEIGHT.caption,
                                    numberOfLines: 1,
                                    textOverflow: "ellipsis",
                                    flexShrink: 0,
                                  }}
                                  class="text-secondary-foreground"
                                >
                                  {t("ext.missing.disabledAfterInstall")}
                                </Text>
                              </If>
                            </View>
                          )}
                        </Each>
                      </View>
                    </View>
                  </If>

                  <If when={hasPermissionPreview()}>
                    <View testID="workspace-missing-permissions-section" style={{ gap: SPACE[8] }}>
                      <Text
                        style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                        class="text-secondary-foreground"
                      >
                        {t("ext.missing.permissionsHeading")}
                      </Text>

                      <If when={mergedPermissions().domains.length > 0}>
                        <View style={{ gap: SPACE[6] }}>
                          <Text style={TYPE.caption} class="text-secondary-foreground">
                            {t("ext.missing.networkDomains")}
                          </Text>
                          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                            <Each of={mergedPermissions().domains} key={(d) => d}>
                              {(domain) => (
                                <View
                                  class="bg-muted"
                                  style={{
                                    borderRadius: RADIUS.xs,
                                    paddingLeft: SPACE[8],
                                    paddingRight: SPACE[8],
                                    height: 22, // token-exempt: compact permission chip height matching PluginTrustModal
                                    justifyContent: "center",
                                  }}
                                >
                                  <Text
                                    style={{
                                      fontSize: FONT_SIZE.caption,
                                      fontFamily: MONO,
                                      numberOfLines: 1,
                                      textOverflow: "ellipsis",
                                    }}
                                    class="text-foreground"
                                  >
                                    {domain()}
                                  </Text>
                                </View>
                              )}
                            </Each>
                          </View>
                        </View>
                      </If>

                      <If when={mergedPermissions().workspaceRead}>
                        <Text style={TYPE.caption} class="text-secondary-foreground">
                          {t("ext.missing.workspaceRead")}
                        </Text>
                      </If>

                      <If when={mergedPermissions().workspaceWrite}>
                        <View class="bg-destructive/10" style={{ borderRadius: RADIUS.sm, padding: SPACE[8] }}>
                          <Text
                            style={{
                              fontSize: FONT_SIZE.caption,
                              lineHeight: LINE_HEIGHT.caption,
                              fontWeight: FONT_WEIGHT.semibold,
                            }}
                            class="text-destructive"
                          >
                            {t("ext.missing.workspaceWrite")}
                          </Text>
                        </View>
                      </If>
                    </View>
                  </If>

                  <If when={fetchErrors().length > 0}>
                    <View class="bg-muted/50" style={{ borderRadius: RADIUS.sm, padding: SPACE[8], gap: SPACE[4] }}>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                        <Icon name="triangleAlert" size="sm" tone="destructive" />
                        <Text
                          style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                          class="text-foreground"
                        >
                          {t("ext.repositorySourceSFailedTo", { count: fetchErrors().length })}
                        </Text>
                      </View>
                      <Each of={fetchErrors()} key={(msg) => msg}>
                        {(msg) => (
                          <Text style={TYPE.caption} class="text-secondary-foreground">
                            {msg()}
                          </Text>
                        )}
                      </Each>
                    </View>
                  </If>
                </View>
              </Scroll>
            </If>
          </If>

          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn
              testID="workspace-missing-extensions-cancel"
              label={t("common.cancel")}
              variant="outline"
              disabled={installing()}
              onPress={close}
            />
            <Btn
              testID="workspace-missing-extensions-confirm"
              label={installing() ? t("ext.missing.installing") : t("ext.missing.confirmInstall")}
              variant="primary"
              disabled={loadingIndex() || installing() || !canInstall()}
              onPress={() => void runInstall()}
            />
          </View>
        </View>
      </Modal>

      <PluginTrustModal
        plugins={pendingBatchTrust()}
        onConfirmBatch={(plugins: readonly PluginSummaryJs[]) => {
          const desired = pendingDesiredEnabled();
          pendingBatchTrust.set(undefined);
          trustInstalledPluginsBatch(plugins);
          const disabledIds = applyDesiredEnabledStates(desired, (id, en) => preview.setPluginEnabled(id, en));
          if (disabledIds.length > 0) {
            refreshPluginsOverview(true);
            notifyPluginsChanged(disabledIds);
          }
          refreshMissingExtensions({ notify: false });
        }}
        onCancel={() => {
          if (!pendingBatchTrust()) return;
          pendingBatchTrust.set(undefined);
          deferTrustToast();
          refreshMissingExtensions({ notify: false });
        }}
      />
    </>
  );
}
