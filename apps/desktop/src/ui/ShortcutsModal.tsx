// Read-only keyboard shortcut reference (§9.6, §9.1).
// Exports reusable data (`SHORTCUT_GROUPS`, `filterShortcutGroups`), the embeddable
// `ShortcutsList` (for Settings → 快捷键), and `ShortcutsModal` (global Ctrl+/ overlay).

import { computed, platform, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t, type MessageKey } from "./i18n";
import { Icon } from "./Icon";
import { FOCUS_RING, IconBtn, Kbd, keyLabel, TruncText } from "./kit";
import { FilterEmpty } from "./layout";
import { shortcutForSpace, type NavOpts, type Space } from "./logic";
import { Modal } from "./Modal";
import { navOpts, spaceHidden } from "./store";

import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, ROW, SPACE } from "./tokens";
export interface ShortcutItem {
  readonly id: string;
  readonly label: string;
  /** Optional context badge to disambiguate identical shortcuts in different scopes (e.g. `Ctrl+F`). */
  readonly context?: string;
  /** Standard NSH keystroke string (formatted via `keymap.label`). */
  readonly keys?: string;
  /** Non-keystroke gesture label (e.g. Ctrl+点击 / Cmd+Click) when `keys` is not applicable. */
  readonly gesture?: { readonly mac: string; readonly other: string };
  readonly keywords?: readonly string[];
}

export interface ShortcutGroup {
  readonly id: string;
  readonly title: string;
  readonly items: readonly ShortcutItem[];
}

interface ShortcutItemDef {
  readonly id: string;
  readonly labelKey: MessageKey;
  readonly contextKey?: MessageKey;
  readonly contextLiteral?: string;
  readonly keys?: string;
  readonly gestureKeys?: { readonly mac: MessageKey; readonly other: MessageKey };
  readonly gestureLiteral?: { readonly mac: string; readonly other: string };
  readonly keywords?: readonly string[];
}

interface ShortcutGroupDef {
  readonly id: string;
  readonly titleKey: MessageKey;
  readonly items: readonly ShortcutItemDef[];
}

const SHORTCUT_GROUP_DEFS: readonly ShortcutGroupDef[] = [
  {
    id: "global",
    titleKey: "shortcuts.group.global",
    items: [
      { id: "palette", labelKey: "shortcuts.item.palette", keys: "mod+k", keywords: ["command", "search", "jump", "命令", "跳转"] },
      { id: "shortcuts", labelKey: "shortcuts.item.shortcuts", keys: "mod+/", keywords: ["shortcut", "help", "key", "帮助", "快捷键"] },
      { id: "space-training", labelKey: "shortcuts.item.spaceTraining", keys: "mod+1", keywords: ["training", "dashboard", "训练", "看板"] },
      { id: "space-notes", labelKey: "shortcuts.item.spaceNotes", keys: "mod+2", keywords: ["notes", "memo", "journal", "笔记", "复盘"] },
      { id: "space-info", labelKey: "shortcuts.item.spaceInfo", keys: "mod+3", keywords: ["info", "feed", "directory", "nav", "信息", "动态", "导航"] },
      { id: "space-snippets", labelKey: "shortcuts.item.spaceSnippets", keys: "mod+4", keywords: ["snippets", "trd", "algorithms", "算法库", "模板册"] },
      { id: "space-authoring", labelKey: "shortcuts.item.spaceAuthoring", keys: "mod+5", keywords: ["authoring", "problems", "contests", "出题", "题库", "比赛"] },
      { id: "space-tools", labelKey: "shortcuts.item.spaceTools", keys: "mod+6", keywords: ["tools", "toolbox", "plugin", "工具", "扩展", "插件"] },
      { id: "space-settings", labelKey: "shortcuts.item.spaceSettings", keys: "mod+7", keywords: ["settings", "设置"] },
      { id: "open-workspace", labelKey: "shortcuts.item.openWorkspace", keys: "mod+o", keywords: ["workspace", "folder", "工作区"] },
      { id: "escape", labelKey: "shortcuts.item.escape", keys: "escape", keywords: ["esc", "close", "back", "退出", "关闭"] },
    ],
  },
  {
    id: "workspace",
    titleKey: "shortcuts.group.workspace",
    items: [
      { id: "new-problem", labelKey: "shortcuts.item.newProblem", keys: "mod+n", keywords: ["problem", "create", "新建", "题目"] },
      { id: "new-contest", labelKey: "shortcuts.item.newContest", keys: "mod+shift+n", keywords: ["contest", "create", "新建", "比赛"] },
      { id: "list-search", labelKey: "shortcuts.item.listSearch", contextKey: "shortcuts.ctx.lists", keys: "mod+f", keywords: ["find", "filter", "搜索", "筛选"] },
      { id: "list-next", labelKey: "shortcuts.item.listNext", keys: "j", keywords: ["down", "next", "下移"] },
      { id: "list-prev", labelKey: "shortcuts.item.listPrev", keys: "k", keywords: ["up", "prev", "上移"] },
    ],
  },
  {
    id: "editor",
    titleKey: "shortcuts.group.editor",
    items: [
      { id: "tab-statement", labelKey: "shortcuts.item.tabStatement", keys: "alt+1", keywords: ["statement", "题面"] },
      { id: "tab-samples", labelKey: "shortcuts.item.tabSamples", keys: "alt+2", keywords: ["samples", "样例"] },
      { id: "tab-editorial", labelKey: "shortcuts.item.tabEditorial", keys: "alt+3", keywords: ["editorial", "题解"] },
      { id: "build-verify", labelKey: "shortcuts.item.buildVerify", contextKey: "shortcuts.ctx.buildTab", keys: "mod+b", keywords: ["build", "check", "judge", "数据", "检查"] },
      { id: "inspector", labelKey: "shortcuts.item.inspector", keys: "mod+i", keywords: ["inspector", "properties", "属性"] },
      { id: "focus-mode", labelKey: "shortcuts.item.focusMode", keys: "mod+shift+f", keywords: ["focus", "zen", "专注"] },
      { id: "save", labelKey: "shortcuts.item.save", keys: "mod+s", keywords: ["save", "保存"] },
      { id: "export-pdf", labelKey: "shortcuts.item.exportPdf", keys: "mod+e", keywords: ["pdf", "export", "导出"] },
      { id: "editor-find", labelKey: "shortcuts.item.editorFind", contextKey: "shortcuts.ctx.sourceEditor", keys: "mod+f", keywords: ["find", "replace", "查找", "替换"] },
      { id: "heading-1", labelKey: "shortcuts.item.heading1", contextKey: "shortcuts.ctx.sourceEditor", keys: "mod+1", keywords: ["h1", "heading", "title", "标题"] },
      { id: "heading-2", labelKey: "shortcuts.item.heading2", contextKey: "shortcuts.ctx.sourceEditor", keys: "mod+2", keywords: ["h2", "heading", "section", "标题", "章节"] },
      { id: "heading-3", labelKey: "shortcuts.item.heading3", contextKey: "shortcuts.ctx.sourceEditor", keys: "mod+3", keywords: ["h3", "heading", "标题"] },
      { id: "heading-4", labelKey: "shortcuts.item.heading4", contextKey: "shortcuts.ctx.sourceEditor", keys: "mod+4", keywords: ["h4", "heading", "标题"] },
      { id: "bold", labelKey: "shortcuts.item.bold", keys: "mod+b", keywords: ["bold", "markdown", "粗体", "加粗"] },
      { id: "italic", labelKey: "shortcuts.item.italic", keys: "mod+shift+i", keywords: ["italic", "markdown", "斜体"] },
      { id: "inline-code", labelKey: "shortcuts.item.inlineCode", keys: "mod+`", keywords: ["code", "inline", "backtick", "代码"] },
      { id: "math-inline", labelKey: "shortcuts.item.mathInline", keys: "mod+m", keywords: ["math", "latex", "tex", "公式"] },
      { id: "math-block", labelKey: "shortcuts.item.mathBlock", keys: "mod+shift+m", keywords: ["math", "block", "latex", "公式块"] },
      { id: "list-ul", labelKey: "shortcuts.item.listUl", keys: "mod+shift+8", keywords: ["ul", "list", "bullet", "无序", "列表"] },
      { id: "list-ol", labelKey: "shortcuts.item.listOl", keys: "mod+shift+7", keywords: ["ol", "list", "ordered", "有序", "列表"] },
      { id: "blockquote", labelKey: "shortcuts.item.blockquote", keys: "mod+shift+.", keywords: ["quote", "blockquote", "引用"] },
    ],
  },
  {
    id: "preview",
    titleKey: "shortcuts.group.preview",
    items: [
      { id: "zoom-in", labelKey: "shortcuts.item.zoomIn", keys: "mod+plus", keywords: ["zoom", "scale", "放大"] },
      { id: "zoom-out", labelKey: "shortcuts.item.zoomOut", keys: "mod+minus", keywords: ["zoom", "scale", "缩小"] },
      { id: "fit-width", labelKey: "shortcuts.item.fitWidth", keys: "mod+0", keywords: ["fit", "reset", "适合宽度"] },
      { id: "locate-preview", labelKey: "shortcuts.item.locatePreview", keys: "mod+shift+l", keywords: ["sync", "locate", "定位"] },
      {
        id: "locate-source",
        labelKey: "shortcuts.item.locateSource",
        gestureKeys: { mac: "shortcuts.gesture.locateSourceMac", other: "shortcuts.gesture.locateSourceOther" },
        keywords: ["click", "source", "jump", "跳回源码"],
      },
    ],
  },
  {
    id: "vim",
    titleKey: "shortcuts.group.vim",
    items: [
      {
        id: "vim-escape",
        labelKey: "shortcuts.item.vimEscape",
        contextLiteral: "Insert / Visual",
        gestureLiteral: { mac: "Esc / Ctrl+[", other: "Esc / Ctrl+[" },
        keywords: ["vim", "normal", "escape", "ctrl+["],
      },
      {
        id: "vim-motion",
        labelKey: "shortcuts.item.vimMotion",
        contextLiteral: "Normal / Visual",
        gestureLiteral: { mac: "h j k l / w b e / 0 $ / gg G", other: "h j k l / w b e / 0 $ / gg G" },
        keywords: ["vim", "motion", "hjkl", "word", "移动"],
      },
      {
        id: "vim-insert",
        labelKey: "shortcuts.item.vimInsert",
        contextLiteral: "Normal",
        gestureLiteral: { mac: "i a I A o O", other: "i a I A o O" },
        keywords: ["vim", "insert", "插入"],
      },
      {
        id: "vim-edit",
        labelKey: "shortcuts.item.vimEdit",
        contextLiteral: "Normal",
        gestureLiteral: { mac: "x / dd / yy / p P", other: "x / dd / yy / p P" },
        keywords: ["vim", "delete", "yank", "paste", "dd", "yy"],
      },
      {
        id: "vim-undo",
        labelKey: "shortcuts.item.vimUndo",
        contextLiteral: "Normal",
        gestureLiteral: { mac: "u / Ctrl+r", other: "u / Ctrl+r" },
        keywords: ["vim", "undo", "redo", "撤销", "重做"],
      },
      {
        id: "vim-visual",
        labelKey: "shortcuts.item.vimVisual",
        contextLiteral: "Normal",
        gestureKeys: { mac: "shortcuts.gesture.vimVisual", other: "shortcuts.gesture.vimVisual" },
        keywords: ["vim", "visual", "select", "选择"],
      },
      {
        id: "vim-text-obj",
        labelKey: "shortcuts.item.vimTextObj",
        contextLiteral: "Normal / Visual",
        gestureLiteral: { mac: "vi / ci / di / yi + w $ () \"\" '' ``", other: "vi / ci / di / yi + w $ () \"\" '' ``" },
        keywords: ["vim", "text object", "viw", "ciw", "ci$", "文本对象"],
      },
    ],
  },
];

const SPACE_SHORTCUT_MAP: Record<string, Space> = {
  "space-authoring": "authoring",
  "space-snippets": "snippets",
  "space-training": "training",
  "space-notes": "notes",
  "space-info": "info",
  "space-tools": "tools",
  "space-settings": "settings",
};

/** Resolves all shortcut groups in the active `locale()` and workspace visibility. */
export function getShortcutGroups(): ShortcutGroup[] {
  let opts: NavOpts = { hasWorkspace: true };
  try {
    // The list describes the app, so workspace-bound spaces keep their keys even with none open.
    opts = { ...navOpts(), hasWorkspace: true };
  } catch {
    // Headless unit test fallback where store/native bridge is not initialized.
  }

  // Space items follow the user's rail order (their `mod+N` slot), keeping the others in place.
  const slot = (it: ShortcutItemDef) => {
    const sp = SPACE_SHORTCUT_MAP[it.id];
    return sp ? (shortcutForSpace(sp, opts) ?? "") : "";
  };
  const ordered = (items: readonly ShortcutItemDef[]) => {
    const spaceItems = items.filter((it) => SPACE_SHORTCUT_MAP[it.id]).sort((a, b) => slot(a).localeCompare(slot(b), undefined, { numeric: true }));
    let k = 0;
    return items.map((it) => (SPACE_SHORTCUT_MAP[it.id] ? spaceItems[k++]! : it));
  };
  return SHORTCUT_GROUP_DEFS.map((g) => ({
    id: g.id,
    title: t(g.titleKey),
    items: ordered(g.items).flatMap((it): ShortcutItem[] => {
      const targetSpace = SPACE_SHORTCUT_MAP[it.id];
      let resolvedKeys = it.keys;
      if (targetSpace) {
        const dyn = shortcutForSpace(targetSpace, opts);
        if (!dyn) return [];
        resolvedKeys = dyn;
      }
      return [
        {
          id: it.id,
          label: t(it.labelKey),
          context: it.contextKey ? t(it.contextKey) : it.contextLiteral,
          keys: resolvedKeys,
          gesture: it.gestureKeys
            ? { mac: t(it.gestureKeys.mac), other: t(it.gestureKeys.other) }
            : it.gestureLiteral,
          keywords: it.keywords,
        },
      ];
    }),
  }));
}

/** Reactive open state for the global `Ctrl+/` shortcuts overlay. */
export const shortcutsOpen = signal(false);

function formatGesture(gesture: { readonly mac: string; readonly other: string }): string {
  return platform.os === "macos" ? gesture.mac : gesture.other;
}

function itemKeyText(item: ShortcutItem): string {
  if (item.keys) return keyLabel(item.keys);
  if (item.gesture) return formatGesture(item.gesture);
  return "";
}

/** Filters shortcut groups by label, group title, formatted shortcut, or keywords. */
export function filterShortcutGroups(query: string): ShortcutGroup[] {
  const all = getShortcutGroups();
  const q = query.trim().toLowerCase();
  if (!q) return all;
  const out: ShortcutGroup[] = [];
  for (const group of all) {
    const groupMatch = group.title.toLowerCase().includes(q);
    const items = groupMatch
      ? group.items
      : group.items.filter((item) => {
          if (item.label.toLowerCase().includes(q)) return true;
          if (item.context && item.context.toLowerCase().includes(q)) return true;
          if (item.keys && item.keys.toLowerCase().includes(q)) return true;
          if (itemKeyText(item).toLowerCase().includes(q)) return true;
          return (item.keywords ?? []).some((k) => k.toLowerCase().includes(q));
        });
    if (items.length > 0) out.push({ ...group, items });
  }
  return out;
}

function GestureKbd(props: { label: string }) {
  return (
    <View
      style={{ height: 20, paddingLeft: SPACE[6], paddingRight: SPACE[6], borderRadius: RADIUS.xs, borderWidth: 1, justifyContent: "center" }} // token-exempt: compact inline keycap height
      class="border-border bg-muted"
    >
      <Text style={{ fontSize: FONT_SIZE.micro, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
        {props.label}
      </Text>
    </View>
  );
}

/**
 * Reusable shortcut reference list with top search filter and
 * grouped rounded cards. Embeds cleanly in Settings → 快捷键 or inside `ShortcutsModal`.
 */
const AUTHORING_SHORTCUT_GROUPS: ReadonlySet<string> = new Set(["workspace", "editor", "preview"]);

function isAuthoringHiddenSafe(): boolean {
  try {
    return spaceHidden("authoring");
  } catch {
    return false;
  }
}

export function ShortcutsList(props: {
  query?: string;
  onQueryChange?: (q: string) => void;
  autoFocus?: boolean;
  maxHeight?: number;
}) {
  const internalQuery = signal("");
  const query = () => props.query ?? internalQuery();
  const setQuery = (next: string) => {
    internalQuery.set(next);
    props.onQueryChange?.(next);
  };
  const expandedAuthoring = signal<Record<string, boolean>>({});

  const groups = computed(() => filterShortcutGroups(query()));

  const isGroupCollapsible = (groupId: string) =>
    AUTHORING_SHORTCUT_GROUPS.has(groupId) && isAuthoringHiddenSafe();

  const isGroupExpanded = (groupId: string) => {
    if (query().trim().length > 0) return true;
    if (!isGroupCollapsible(groupId)) return true;
    return Boolean(expandedAuthoring()[groupId]);
  };

  const toggleGroup = (groupId: string) => {
    const cur = expandedAuthoring();
    expandedAuthoring.set({ ...cur, [groupId]: !cur[groupId] });
  };

  const listContent = (
    <View style={{ gap: SPACE[24] }}>
      <If
        when={groups().length > 0}
        else={
          <FilterEmpty
            message={t("common.searchNotFound", { query: query().trim() })}
            onClear={() => setQuery("")}
            clearLabel={t("common.clear")}
          />
        }
      >
        <Each of={groups()} key={(g) => g.id}>
          {(group) => {
            const collapsible = () => isGroupCollapsible(group().id);
            const expanded = () => isGroupExpanded(group().id);
            return (
              <View style={{ gap: SPACE[8] }}>
                <If
                  when={collapsible()}
                  else={
                    <Text
                      style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }}
                      class="text-foreground"
                    >
                      {group().title}
                    </Text>
                  }
                >
                  <View
                    testID={`shortcuts-group-toggle-${group().id}`}
                    onPress={() => toggleGroup(group().id)}
                    class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      flexDirection: "row",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: SPACE[8],
                      height: CONTROL.md,
                      paddingLeft: SPACE[6],
                      paddingRight: SPACE[8],
                      marginLeft: -SPACE[6],
                      borderRadius: RADIUS.sm,
                      ...colorTransition(),
                    }}
                  >
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], flexShrink: 1, minWidth: 0 }}>
                      <Icon name={expanded() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
                      <Text
                        style={{
                          fontSize: FONT_SIZE.strong,
                          lineHeight: LINE_HEIGHT.strong,
                          fontWeight: FONT_WEIGHT.semibold,
                          numberOfLines: 1,
                          textOverflow: "ellipsis",
                        }}
                        class="text-secondary-foreground"
                      >
                        {group().title}
                      </Text>
                    </View>
                    <Text
                      style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }}
                      class="text-muted-foreground"
                    >
                      {group().items.length}
                    </Text>
                  </View>
                </If>
                <If when={expanded()}>
                  <View style={{ gap: SPACE[4] }}>
                    <Each of={group().items} key={(it) => it.id}>
                      {(item) => (
                        <View
                          style={{
                            height: ROW.menu,
                            flexDirection: "row",
                            alignItems: "center",
                            justifyContent: "space-between",
                            gap: SPACE[12],
                          }}
                        >
                          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 1, minWidth: 0 }}>
                            <TruncText style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, flexShrink: 1, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
                              {item().label}
                            </TruncText>
                            {item().context && (
                              <View
                                style={{ height: 18, paddingLeft: SPACE[6], paddingRight: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center", flexShrink: 0 }} // token-exempt: compact inline keycap height
                                class="bg-muted"
                              >
                                <Text style={{ fontSize: FONT_SIZE.micro, lineHeight: LINE_HEIGHT.micro }} class="text-muted-foreground">
                                  {item().context}
                                </Text>
                              </View>
                            )}
                          </View>
                          <View style={{ flexShrink: 0 }}>
                            {item().keys ? (
                              <Kbd keys={item().keys!} />
                            ) : item().gesture ? (
                              <GestureKbd label={formatGesture(item().gesture!)} />
                            ) : null}
                          </View>
                        </View>
                      )}
                    </Each>
                  </View>
                </If>
              </View>
            );
          }}
        </Each>
      </If>
    </View>
  );

  return (
    <View style={{ gap: SPACE[12] }}>
      <View
        class="bg-muted border border-border focus-within:border-input"
        style={{
          height: CONTROL.lg,
          borderRadius: RADIUS.md,
          paddingLeft: SPACE[12],
          paddingRight: SPACE[8],
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[8],
        }}
      >
        <Icon name="search" size="sm" tone="muted-foreground" />
        <Input
          testID="shortcuts-search"
          class="bg-transparent text-foreground placeholder:text-muted-foreground"
          style={{ flex: 1, height: CONTROL.md, fontSize: FONT_SIZE.body }}
          value={query()}
          placeholder={t("shortcuts.searchPlaceholder")}
          autoCapitalize="none"
          autoCorrect={false}
          autoFocus={props.autoFocus}
          onChange={(e) => setQuery(e.value)}
        />
        <If when={query().length > 0}>
          <IconBtn icon="x" size="sm" tone="muted-foreground" onPress={() => setQuery("")} />
        </If>
      </View>

      {props.maxHeight ? (
        <Scroll style={{ maxHeight: props.maxHeight }} contentStyle={{ paddingBottom: SPACE[4] }}>
          {listContent}
        </Scroll>
      ) : (
        listContent
      )}
    </View>
  );
}

/** Global `Ctrl+/` keyboard shortcuts overlay (`Esc` closes). */
export function ShortcutsModal(props?: { open?: boolean; onClose?: () => void }) {
  const isOpen = () => props?.open ?? shortcutsOpen();
  const close = () => {
    if (props?.onClose) props.onClose();
    else shortcutsOpen.set(false);
  };

  return (
    <Modal open={isOpen()} onClose={close} width={560} testID="shortcuts-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[12] }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Text style={{ fontSize: FONT_SIZE.strong, lineHeight: LINE_HEIGHT.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("shortcuts.title")}
            </Text>
            <Kbd keys="mod+/" faint />
          </View>
          <IconBtn icon="x" size="sm" tone="muted-foreground" onPress={close} />
        </View>
        <ShortcutsList autoFocus maxHeight={460} />
      </View>
    </Modal>
  );
}
