// The shared「获取更多」dialog (Phase 9D §5.2): browse and install one kind of extension right
// where it is needed — an info segment, the knowledge libraries, OJ accounts, statement layouts
// or the Tools space. Installing refreshes the current view through `notifyPluginsChanged`; the
// dialog stays open so several can be installed in a row. Managing (uninstall, repositories,
// local install) stays in Settings → Extensions, one press away in the footer.

import { computed, effect, Scroll, signal, Text, View } from "nsh";
import type { PluginSummaryJs } from "xcpc-workstation/native";
import {
  batchInstallingPack,
  buildExtensionRows,
  busyStages,
  catalogItems,
  deferTrustToast,
  enableInstalledPlugin,
  ensureCatalog,
  inGetMoreScope,
  installCatalogEntry,
  installRecommendedPack,
  installedPlugins,
  loadingCatalog,
  recommendedPackRows,
  repoErrors,
  trustInstalledPlugin,
  trustInstalledPluginsBatch,
  type ExtensionRow,
} from "./extensionCatalog";
import { t, type MessageKey } from "./i18n";
import { Icon } from "./Icon";
import { Btn, TruncText } from "./kit";
import { PageLoading } from "./layout";
import { DialogHeader, Modal } from "./Modal";
import { isPendingTrust, type ExtendedPluginSummary } from "./OjAccountsCard";
import { PluginTrustModal } from "./PluginTrustModal";
import { cachedPluginsOverview, getMoreScope, openExtensions, type GetMoreScope } from "./store";
import { cardFadeImage } from "./theme";
import { showToast } from "./Toast";
import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE, TYPE } from "./tokens";

/** The list keeps one height while loading, empty or full, so the dialog never resizes. */
const LIST_HEIGHT = 320;
const LIST_FADE = SPACE[24];
/** Every row action shares one width, so 安装 → 下载中… → 已安装 never shifts the text column. */
const ACTION_WIDTH = 88;

export function getMoreTitleKey(scope: GetMoreScope): MessageKey {
  if (scope.category === "info" && scope.provides) return `getMore.title.${scope.provides}` as MessageKey;
  return `getMore.title.${scope.category}` as MessageKey;
}

type RowAction = "install" | "update" | "trust" | "enable" | "installed";

export function getMoreRowAction(row: ExtensionRow): RowAction {
  const inst = row.installed;
  if (!inst) return "install";
  if (row.catalog && inst.sourceRepo === row.catalog.repoUrl && inst.version !== row.catalog.entry.version) {
    return "update";
  }
  if (isPendingTrust(inst)) return "trust";
  if (!inst.enabled) return "enable";
  return "installed";
}

export function GetMoreModal() {
  const lastScope = signal<GetMoreScope>({ category: "tool" });
  const pendingTrust = signal<ExtendedPluginSummary | undefined>(undefined);
  const pendingBatchTrust = signal<readonly ExtendedPluginSummary[] | undefined>(undefined);

  const open = computed(() => getMoreScope() !== undefined);
  effect(() => {
    const s = getMoreScope();
    if (!s) return;
    lastScope.set(s);
    ensureCatalog();
  });
  // Keep the last scope while the dialog animates out, so its content does not blank.
  const scope = () => getMoreScope() ?? lastScope();
  const close = () => getMoreScope.set(undefined);

  const rows = computed(() =>
    buildExtensionRows(catalogItems(), installedPlugins()).filter((r) => inGetMoreScope(r, scope())),
  );

  const packRows = computed(() => recommendedPackRows(catalogItems(), installedPlugins()));
  const packActionableCount = computed(
    () => packRows().filter((r) => getMoreRowAction(r) !== "installed").length,
  );

  const runRecommendedPack = async () => {
    const targets = packRows();
    if (targets.length === 0) return;
    const res = await installRecommendedPack(targets);
    if (res.pendingTrust.length > 0) {
      pendingBatchTrust.set(res.pendingTrust);
    }
  };

  const emptyMessage = () =>
    repoErrors().length > 0
      ? t("ext.failedToLoadExtensionCatalogWithMessage", { message: repoErrors()[0]!.message })
      : (cachedPluginsOverview()?.repos ?? []).length === 0
        ? t("ext.noExtensionRepositoriesSubscribedRestore")
        : t("getMore.empty");

  const runAction = async (row: ExtensionRow) => {
    const action = getMoreRowAction(row);
    if (action === "install" || action === "update") {
      const pending = await installCatalogEntry(row.catalog!);
      if (pending) pendingTrust.set(pending);
    } else if (action === "trust") {
      pendingTrust.set(row.installed);
    } else if (action === "enable") {
      if (enableInstalledPlugin(row.installed!)) {
        showToast({ tone: "success", text: t("getMore.enabledToast", { name: row.name }) });
      }
    }
  };

  const actionLabel = (action: RowAction): string =>
    action === "install"
      ? t("tools.install")
      : action === "update"
        ? t("ext.update")
        : action === "trust"
          ? t("ext.trust")
          : action === "enable"
            ? t("getMore.enable")
            : t("getMore.installed");

  return (
    <>
      <Modal open={open()} onClose={close} width={520} testID="get-more-modal">
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader icon="download" title={t(getMoreTitleKey(scope()))} />

          <If when={packRows().length > 0}>
            <View
              testID="get-more-recommended-pack"
              class="bg-muted/50 border border-border"
              style={{ borderRadius: RADIUS.md, padding: SPACE[12], gap: SPACE[8] }}
            >
              <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
                <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                    <Icon name="sparkles" size="sm" tone="primary" />
                    <Text
                      style={{
                        fontSize: FONT_SIZE.body,
                        lineHeight: LINE_HEIGHT.body,
                        fontWeight: FONT_WEIGHT.semibold,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-foreground"
                    >
                      {t("getMore.packTitle")}
                    </Text>
                  </View>
                  <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                    {t("getMore.packDesc")}
                  </Text>
                </View>
                <If
                  when={packActionableCount() > 0}
                  else={
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
                      <Icon name="check" size="sm" tone="muted-foreground" />
                      <Text style={{ ...TYPE.caption, numberOfLines: 1 }} class="text-muted-foreground">
                        {t("getMore.packAllInstalled")}
                      </Text>
                    </View>
                  }
                >
                  <Btn
                    testID="get-more-install-pack"
                    variant="primary"
                    size="sm"
                    disabled={batchInstallingPack()}
                    label={batchInstallingPack() ? t("getMore.packInstalling") : t("getMore.packInstallBtn")}
                    onPress={() => void runRecommendedPack()}
                    style={{ flexShrink: 0 }}
                  />
                </If>
              </View>
              <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                <Each of={packRows()} key={(r) => r.id}>
                  {(r) => {
                    const done = () => getMoreRowAction(r()) === "installed";
                    return (
                      <View
                        class="bg-card border border-border"
                        style={{
                          height: 22, // token-exempt: compact inline pill badge
                          paddingLeft: SPACE[8],
                          paddingRight: SPACE[8],
                          borderRadius: RADIUS.xs,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[4],
                        }}
                      >
                        <If when={done()}>
                          <Icon name="check" size="sm" tone="muted-foreground" />
                        </If>
                        <Text
                          style={{ fontSize: FONT_SIZE.micro, numberOfLines: 1, textOverflow: "ellipsis" }}
                          class={done() ? "text-muted-foreground" : "text-foreground"}
                        >
                          {r().name}
                        </Text>
                      </View>
                    );
                  }}
                </Each>
              </View>
            </View>
          </If>

          <View
            testID="get-more-list"
            class="border-border"
            style={{ height: LIST_HEIGHT, borderTopWidth: 1, borderBottomWidth: 1, position: "relative" }}
          >
            <If
              when={rows().length > 0}
              else={
                <If when={!loadingCatalog()} else={<PageLoading active={true} />}>
                  <View style={{ flex: 1, alignItems: "center", justifyContent: "center", paddingHorizontal: SPACE[24] }}>
                    <Text testID="get-more-empty" style={{ ...TYPE.caption, textAlign: "center" }} class="text-muted-foreground">
                      {emptyMessage()}
                    </Text>
                  </View>
                </If>
              }
            >
              <Scroll style={{ flex: 1 }}>
                <Each of={rows()} key={(r) => r.id}>
                  {(row, idx) => {
                    const action = () => getMoreRowAction(row());
                    const stage = () => busyStages()[row().id];
                    return (
                      <View
                        testID={`get-more-row-${row().id}`}
                        class="border-border"
                        style={{
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[12],
                          paddingTop: SPACE[12],
                          paddingBottom: SPACE[12],
                          borderTopWidth: idx() === 0 ? 0 : 1,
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
                            {row().name}
                          </TruncText>
                          <If when={Boolean(row().description)}>
                            <TruncText
                              style={{
                                fontSize: FONT_SIZE.caption,
                                lineHeight: LINE_HEIGHT.caption,
                                numberOfLines: 2,
                                textOverflow: "ellipsis",
                              }}
                              class="text-secondary-foreground"
                            >
                              {row().description}
                            </TruncText>
                          </If>
                        </View>
                        <View style={{ width: ACTION_WIDTH, flexShrink: 0, alignItems: "flex-end" }}>
                          <If
                            when={action() !== "installed"}
                            else={
                              <View
                                testID={`get-more-installed-${row().id}`}
                                style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}
                              >
                                <Icon name="check" size="sm" tone="muted-foreground" />
                                <Text style={TYPE.caption} class="text-muted-foreground">
                                  {actionLabel("installed")}
                                </Text>
                              </View>
                            }
                          >
                            <Btn
                              testID={`get-more-${action()}-${row().id}`}
                              variant="outline"
                              size="sm"
                              disabled={Boolean(stage())}
                              label={stage() ?? actionLabel(action())}
                              onPress={() => void runAction(row())}
                              style={{ width: ACTION_WIDTH }}
                            />
                          </If>
                        </View>
                      </View>
                    );
                  }}
                </Each>
                <View style={{ height: LIST_FADE }} />
              </Scroll>
              <View
                style={{
                  position: "absolute",
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: LIST_FADE,
                  pointerEvents: "none",
                  backgroundImage: cardFadeImage(),
                }}
              />
            </If>
          </View>

          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
            <Btn
              testID="get-more-manage"
              variant="ghost"
              icon="settings"
              label={t("getMore.manage")}
              onPress={() => {
                const category = scope().category;
                close();
                openExtensions(category);
              }}
            />
            <Btn variant="outline" label={t("common.close")} onPress={close} />
          </View>
        </View>
      </Modal>

      <PluginTrustModal
        plugin={pendingTrust()}
        plugins={pendingBatchTrust()}
        onConfirm={(plugin: PluginSummaryJs) => {
          pendingTrust.set(undefined);
          trustInstalledPlugin(plugin);
        }}
        onConfirmBatch={(plugins: readonly PluginSummaryJs[]) => {
          pendingBatchTrust.set(undefined);
          trustInstalledPluginsBatch(plugins);
        }}
        onCancel={() => {
          if (!pendingTrust() && !pendingBatchTrust()) return;
          pendingTrust.set(undefined);
          pendingBatchTrust.set(undefined);
          deferTrustToast();
        }}
      />
    </>
  );
}
