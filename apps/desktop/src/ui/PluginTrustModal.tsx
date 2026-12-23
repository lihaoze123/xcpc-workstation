// Shared trust-confirmation modal for third-party plugins requesting network domains,
// workspace read access, or credential storage. Used by Settings → Extensions, Settings → Accounts,
// and PluginRepoBrowserModal so installing a permissioned plugin never looks silently stuck.

import { Text, View } from "nsh";
import type { PluginSummaryJs } from "xcpc-workstation/native";
import { t } from "./i18n";
import { Btn } from "./kit";
import { DialogHeader, Modal } from "./Modal";
import { MONO } from "./theme";
import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";

export function PluginTrustModal(props: {
  plugin?: PluginSummaryJs | undefined;
  plugins?: readonly PluginSummaryJs[] | undefined;
  onConfirm?: (plugin: PluginSummaryJs) => void;
  onConfirmBatch?: (plugins: readonly PluginSummaryJs[]) => void;
  onCancel: () => void;
}) {
  const targetList = (): readonly PluginSummaryJs[] => {
    if (props.plugins && props.plugins.length > 0) return props.plugins;
    return props.plugin ? [props.plugin] : [];
  };
  const isBatch = () => targetList().length > 1;
  const mergedDomains = () => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const p of targetList()) {
      for (const d of p.domains) {
        if (!seen.has(d)) {
          seen.add(d);
          out.push(d);
        }
      }
    }
    return out;
  };
  const anyWorkspaceRead = () => targetList().some((p) => p.workspaceRead);
  const anyWorkspaceWrite = () => targetList().some((p) => Boolean(p.workspaceWrite));
  const mergedCredentials = () => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const p of targetList()) {
      for (const c of p.credentials) {
        const label = c.label || c.name;
        if (label && !seen.has(label)) {
          seen.add(label);
          out.push(label);
        }
      }
    }
    return out;
  };

  const handleConfirm = () => {
    const list = targetList();
    if (list.length === 0) return;
    if (props.plugins && props.plugins.length > 0 && props.onConfirmBatch) {
      props.onConfirmBatch(list);
    } else if (props.onConfirm) {
      props.onConfirm(list[0]!);
    } else if (props.onConfirmBatch) {
      props.onConfirmBatch(list);
    }
  };

  return (
    <Modal
      open={targetList().length > 0}
      onClose={props.onCancel}
      width={480}
      testID="plugin-trust-modal"
    >
      <If when={targetList().length > 0}>
        <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
          <DialogHeader
            icon="triangleAlert"
            tone="foreground"
            title={
              isBatch()
                ? t("plugin.trust.batchTitle", { count: targetList().length })
                : t("plugin.trust.singleTitle", { name: targetList()[0]!.name })
            }
            description={
              isBatch()
                ? t("plugin.trust.batchDesc")
                : t("plugin.trust.singleDesc")
            }
          />

          <View style={{ gap: SPACE[12] }}>
            <If when={isBatch()}>
              <View testID="plugin-trust-batch-list" style={{ gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                  {t("plugin.trust.includedExtensions")}
                </Text>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                  <Each of={targetList()} key={(p) => p.id}>
                    {(p) => (
                      <View
                        class="bg-muted"
                        style={{ borderRadius: RADIUS.xs, paddingLeft: SPACE[8], paddingRight: SPACE[8], height: 22, justifyContent: "center" }} // token-exempt: compact status badge height
                      >
                        <Text
                          style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                          class="text-foreground"
                        >
                          {p().name}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </View>
            </If>

            <If when={mergedDomains().length > 0}>
              <View testID="plugin-trust-domains" style={{ gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                  {t("ext.missing.networkDomains")}
                </Text>
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                  <Each of={mergedDomains()} key={(d) => d}>
                    {(domain) => (
                      <View
                        class="bg-muted"
                        style={{ borderRadius: RADIUS.xs, paddingLeft: SPACE[8], paddingRight: SPACE[8], height: 22, justifyContent: "center" }} // token-exempt: compact status badge height
                      >
                        <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO }} class="text-foreground">
                          {domain()}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </View>
            </If>

            <If when={anyWorkspaceRead()}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {t("ext.missing.workspaceRead")}
              </Text>
            </If>

            <If when={anyWorkspaceWrite()}>
              <View
                testID="plugin-trust-workspace-write"
                class="bg-destructive/10"
                style={{ borderRadius: RADIUS.md, padding: SPACE[12] }}
              >
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
                  {t("ext.missing.workspaceWrite")}
                </Text>
              </View>
            </If>

            <If when={mergedCredentials().length > 0}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {t("plugin.trust.credentials", { list: mergedCredentials().join(t("plugin.trust.listSep")) })}
              </Text>
            </If>
          </View>

          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn
              testID="plugin-trust-cancel"
              label={t("common.cancel")}
              variant="outline"
              onPress={props.onCancel}
            />
            <Btn
              testID="plugin-trust-confirm"
              label={isBatch() ? t("plugin.trust.confirmAll") : t("plugin.trust.confirmSingle")}
              variant="primary"
              onPress={handleConfirm}
            />
          </View>
        </View>
      </If>
    </Modal>
  );
}
