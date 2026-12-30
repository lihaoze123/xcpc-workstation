// The wiki's library manager (docs/specs/info/9c-polish.md P-7, P-10): one row per mounted /
// imported pack (pages, license, last sync, or a missing folder to locate again), with sync and
// removal (confirmed in place); mounting a folder and importing a pack at the bottom.

import { signal, Text, View } from "nsh";
import { locale, t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, DelayedSpinner, IconBtn, tip, TruncText } from "../kit";
import { DialogHeader, Modal } from "../Modal";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, SPACE, TYPE } from "../tokens";
import type { WikiPackJs } from "xcpc-workstation/native";
import { formatRelativeTime } from "./infoLogic";

export interface WikiPackManagerProps {
  open: boolean;
  onClose: () => void;
  packs: WikiPackJs[];
  /** The pack being synced or relocated now (its row shows progress). */
  busyPackId: string | null;
  /** Packs synced moments ago (their row says so briefly). */
  justSynced: ReadonlySet<string>;
  /** 「获取知识包」: the shared in-place install dialog. */
  onGetMore: () => void;
  /** A plugin pack's wrench: Settings → Extensions. */
  onManageInExtensions: () => void;
  onMount: () => void;
  onImport: () => void;
  onSync: (pack: WikiPackJs) => void;
  onRelocate: (pack: WikiPackJs) => void;
  onRemove: (pack: WikiPackJs) => void;
}

function PackRow(props: {
  pack: () => WikiPackJs;
  busy: boolean;
  justSynced: boolean;
  onSync: () => void;
  onRelocate: () => void;
  onRemove: () => void;
  onManageInExtensions: () => void;
}) {
  const confirming = signal(false);
  const pack = props.pack;
  const isPlugin = () => pack().kind === "plugin_pack";
  const status = () => {
    const p = pack();
    if (p.rootMissing) return { text: t("info.wiki.manager.missing"), error: true };
    if (props.justSynced) return { text: t("info.wiki.manager.justSynced"), error: false };
    if (p.lastSyncedAt) {
      return { text: t("info.wiki.manager.lastSynced", { time: formatRelativeTime(p.lastSyncedAt, locale()) }), error: false };
    }
    return { text: "", error: false };
  };
  return (
    <View testID={`wiki-pack-row-${pack().packId}`} style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12], height: 52, paddingHorizontal: SPACE[4] }}>
      <Icon
        name={pack().kind === "local_dir" ? "folder" : isPlugin() ? "wrench" : "package"}
        size="md"
        tone="secondary-foreground"
      />
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[8] }}>
          <TruncText
            style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold, flexShrink: 1, numberOfLines: 1, textOverflow: "ellipsis" }}
            class="text-foreground"
          >
            {pack().name}
          </TruncText>
          <If when={isPlugin()}>
            <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
              {t("info.wiki.manager.extensionBadge")}
            </Text>
          </If>
          <Text style={{ ...TYPE.caption, flexShrink: 0, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
            {t("info.wiki.docCount", { count: pack().docCount })}
          </Text>
          <If when={Boolean(pack().license)}>
            <Text style={{ ...TYPE.caption, flexShrink: 0, numberOfLines: 1 }} class="text-muted-foreground">
              {pack().license ?? ""}
            </Text>
          </If>
        </View>
        {/* Fixed-height status line: a sync never moves the row. */}
        <TruncText
          style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis", height: LINE_HEIGHT.caption }}
          class={status().error ? "text-destructive" : "text-muted-foreground"}
        >
          {status().text}
        </TruncText>
      </View>
      <If
        when={!confirming()}
        else={
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 0 }}>
            <Text style={TYPE.caption} class="text-secondary-foreground">
              {t("info.wiki.manager.removeConfirm")}
            </Text>
            <Btn size="sm" variant="ghost" label={t("common.cancel")} onPress={() => confirming.set(false)} />
            <Btn
              testID={`wiki-pack-remove-confirm-${pack().packId}`}
              size="sm"
              variant="danger"
              label={t("info.wiki.manager.remove")}
              onPress={() => {
                confirming.set(false);
                props.onRemove();
              }}
            />
          </View>
        }
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], flexShrink: 0 }}>
          <If
            when={pack().rootMissing}
            else={
              <View style={{ width: CONTROL.sm, height: CONTROL.sm, alignItems: "center", justifyContent: "center" }}>
                <If when={!props.busy} else={<DelayedSpinner active size={14} />}>
                  <IconBtn
                    testID={`wiki-pack-sync-${pack().packId}`}
                    size="sm"
                    icon="refreshCw"
                    tone="muted-foreground"
                    tooltip={tip(t("info.wiki.manager.sync"))}
                    onPress={props.onSync}
                  />
                </If>
              </View>
            }
          >
            <Btn
              testID={`wiki-pack-relocate-${pack().packId}`}
              size="sm"
              variant="outline"
              label={t("info.wiki.manager.relocate")}
              disabled={props.busy}
              onPress={props.onRelocate}
            />
          </If>
          <If
            when={!isPlugin()}
            else={
              <IconBtn
                testID={`wiki-pack-manage-ext-${pack().packId}`}
                size="sm"
                icon="wrench"
                tone="muted-foreground"
                tooltip={tip(t("info.wiki.manager.manageInExtensions"))}
                onPress={props.onManageInExtensions}
              />
            }
          >
            <IconBtn
              testID={`wiki-pack-remove-${pack().packId}`}
              size="sm"
              icon="trash"
              tone="muted-foreground"
              tooltip={tip(t("info.wiki.manager.remove"))}
              onPress={() => confirming.set(true)}
            />
          </If>
        </View>
      </If>
    </View>
  );
}

export function WikiPackManager(props: WikiPackManagerProps) {
  return (
    <Modal open={props.open} onClose={props.onClose} width={600} testID="wiki-pack-manager">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
          <View style={{ flex: 1 }}>
            <DialogHeader icon="bookOpen" title={t("info.wiki.manager.title")} />
          </View>
          <IconBtn icon="x" tone="muted-foreground" tooltip={tip(t("common.close"))} onPress={props.onClose} />
        </View>
        <View class="border-border" style={{ borderTopWidth: 1, borderBottomWidth: 1 }}>
          <Each of={props.packs} key={(p) => p.packId}>
            {(p) => (
              <PackRow
                pack={p}
                busy={props.busyPackId === p().packId}
                justSynced={props.justSynced.has(p().packId)}
                onSync={() => props.onSync(p())}
                onRelocate={() => props.onRelocate(p())}
                onRemove={() => props.onRemove(p())}
                onManageInExtensions={() => {
                  props.onClose();
                  props.onManageInExtensions();
                }}
              />
            )}
          </Each>
        </View>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <Btn
            testID="wiki-manager-browse-extensions"
            variant="primary"
            icon="download"
            label={t("info.wiki.empty.browse")}
            onPress={() => {
              props.onClose();
              props.onGetMore();
            }}
          />
          <Btn testID="wiki-manager-mount" variant="outline" icon="folderPlus" label={t("info.wiki.mountLocal")} onPress={props.onMount} />
          <Btn testID="wiki-manager-import" variant="ghost" icon="upload" label={t("info.wiki.importKpack")} onPress={props.onImport} />
        </View>
      </View>
    </Modal>
  );
}
