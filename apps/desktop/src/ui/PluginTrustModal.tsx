// Shared trust-confirmation modal for third-party plugins requesting network domains,
// workspace read access, or credential storage. Used by Settings → Extensions, Settings → Accounts,
// and PluginRepoBrowserModal so installing a permissioned plugin never looks silently stuck.

import { Text, View } from "nsh";
import type { PluginSummaryJs } from "xcpc-workstation/native";
import { Btn } from "./kit";
import { DialogHeader, Modal } from "./Modal";
import { MONO } from "./theme";
import { zhEn } from "./training/locale";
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
                ? zhEn(
                    `信任并启用这 ${targetList().length} 个扩展？`,
                    `Trust and enable these ${targetList().length} extensions?`,
                  )
                : zhEn(
                    `信任并启用「${targetList()[0]!.name}」？`,
                    `Trust and enable "${targetList()[0]!.name}"?`,
                  )
            }
            description={
              isBatch()
                ? zhEn(
                    "已合并以下扩展请求的全部权限，确认后将一次性信任并启用：",
                    "Combined permissions requested by these extensions. Confirm once to trust and enable all:",
                  )
                : zhEn(
                    "该插件在启用前需要你的明确确认，请核对以下权限：",
                    "Review the permissions requested by this plugin before enabling it:",
                  )
            }
          />

          <View style={{ gap: SPACE[12] }}>
            <If when={isBatch()}>
              <View testID="plugin-trust-batch-list" style={{ gap: SPACE[6] }}>
                <Text style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-secondary-foreground">
                  {zhEn("包含的扩展", "Included extensions")}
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
                  {zhEn("请求访问的网络域名", "Requested network domains")}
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
                {zhEn("请求只读访问当前工作区文件。", "Requests read-only access to the current workspace.")}
              </Text>
            </If>

            <If when={anyWorkspaceWrite()}>
              <View
                testID="plugin-trust-workspace-write"
                class="bg-destructive/10"
                style={{ borderRadius: RADIUS.md, padding: SPACE[12] }}
              >
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-destructive">
                  {zhEn(
                    "请求向当前工作区写入题目、样例与算法模板（不可删除现有文件或修改冻结比赛）。",
                    "Requests write access to create or update problems, samples, and snippets in the current workspace (cannot delete files or modify frozen contests).",
                  )}
                </Text>
              </View>
            </If>

            <If when={mergedCredentials().length > 0}>
              <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }} class="text-secondary-foreground">
                {zhEn(
                  `请求读写凭据：${mergedCredentials().join("、")}`,
                  `Requests credential access: ${mergedCredentials().join(", ")}`,
                )}
              </Text>
            </If>
          </View>

          <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
            <Btn
              testID="plugin-trust-cancel"
              label={zhEn("取消", "Cancel")}
              variant="outline"
              onPress={props.onCancel}
            />
            <Btn
              testID="plugin-trust-confirm"
              label={isBatch() ? zhEn("全部信任并启用", "Trust & Enable All") : zhEn("信任并启用", "Trust & Enable")}
              variant="primary"
              onPress={handleConfirm}
            />
          </View>
        </View>
      </If>
    </Modal>
  );
}
