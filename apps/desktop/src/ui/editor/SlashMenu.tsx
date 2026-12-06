// `/` block menu for `<RichMarkdownEditor>` (the native slash suggestion, shown in `bubbleMenu`).
// Strictly separates `"general"` commands (notes & snippets) from `"authoring"` commands (StudioView).

import {
  cleanup,
  colorScheme,
  effect,
  Scroll,
  signal,
  Text,
  untracked,
  View,
  windowSize,
  type ScrollRef,
} from "nsh";
import {
  deleteRange,
  insertContent,
  liftListItem,
  insertTable,
  setNode,
  toggleList,
  toggleWrap,
  type RichEditorSession,
  type RichNodeJSON,
  type RichRange,
} from "nsh/base";
import { Icon, type IconName } from "../Icon";
import { FOCUS_RING, TruncText } from "../kit";
import {
  resolveSnippetLanguage,
  tintPalette,
  type PublishLanguage,
  type SlashTint,
} from "./slashTint";
import { popoverShadow } from "../theme";
import {
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  inner,
  LINE_HEIGHT,
  overlayTransform,
  overlayTransition,
  RADIUS,
  ROW,
  SPACE,
} from "../tokens";
import { edText, type SlashScope } from "./types";

export interface RichSlashItem {
  readonly id: string;
  readonly scope: SlashScope;
  readonly labelZh: string;
  readonly labelEn: string;
  readonly descZh: string;
  readonly descEn: string;
  readonly keywords: readonly string[];
  readonly icon?: IconName;
  readonly badge?: string;
  readonly tint: SlashTint;
}

const GENERAL_ITEMS: readonly RichSlashItem[] = [
  {
    id: "h1",
    scope: "general",
    labelZh: "一级标题",
    labelEn: "Heading 1",
    descZh: "大节标题",
    descEn: "Top-level heading",
    keywords: ["h1", "heading1", "title", "一级标题", "标题", "biaoti", "bt"],
    badge: "H1",
    tint: "neutral",
  },
  {
    id: "h2",
    scope: "general",
    labelZh: "二级标题",
    labelEn: "Heading 2",
    descZh: "章节标题",
    descEn: "Section heading",
    keywords: ["h2", "heading2", "section", "二级标题", "章节", "zhangjie", "zj"],
    badge: "H2",
    tint: "neutral",
  },
  {
    id: "h3",
    scope: "general",
    labelZh: "三级标题",
    labelEn: "Heading 3",
    descZh: "小节子标题",
    descEn: "Subsection heading",
    keywords: ["h3", "heading3", "subheading", "三级标题", "子标题", "zibiaoti", "zbt"],
    badge: "H3",
    tint: "neutral",
  },
  {
    id: "ul",
    scope: "general",
    labelZh: "无序列表",
    labelEn: "Bullet list",
    descZh: "项目符号列表",
    descEn: "Bulleted list",
    keywords: ["ul", "bullet", "list", "无序列表", "列表", "liebiao", "lb"],
    icon: "list",
    tint: "neutral",
  },
  {
    id: "ol",
    scope: "general",
    labelZh: "有序列表",
    labelEn: "Ordered list",
    descZh: "数字编号列表",
    descEn: "Numbered list",
    keywords: ["ol", "ordered", "numbered", "list", "有序列表", "有序", "youxu", "yx"],
    icon: "listOrdered",
    tint: "neutral",
  },
  {
    id: "taskList",
    scope: "general",
    labelZh: "任务清单",
    labelEn: "Task list",
    descZh: "可勾选待办事项",
    descEn: "Checkable to-do list",
    keywords: ["task", "todo", "checkbox", "checklist", "任务清单", "待办", "renwu", "daiban"],
    icon: "checkCheck",
    tint: "emerald",
  },
  {
    id: "quote",
    scope: "general",
    labelZh: "引用",
    labelEn: "Blockquote",
    descZh: "引用或摘要段落",
    descEn: "Quoted text block",
    keywords: ["quote", "blockquote", "引用", "yinyong", "yy"],
    badge: "❝",
    tint: "neutral",
  },
  {
    id: "cpp",
    scope: "general",
    labelZh: "代码块",
    labelEn: "Code block",
    descZh: "C++ 语法代码围栏",
    descEn: "Fenced C++ code block",
    keywords: ["cpp", "c++", "code", "codeblock", "代码块", "代码", "daima", "dm"],
    icon: "squareCode",
    tint: "indigo",
  },
  {
    id: "blockMath",
    scope: "general",
    labelZh: "块级公式",
    labelEn: "Block math",
    descZh: "独立行间 LaTeX 公式",
    descEn: "Centered display LaTeX formula",
    keywords: ["math", "formula", "equation", "latex", "$$", "块级公式", "公式", "gongshi", "gs"],
    icon: "sigma",
    tint: "ochre",
  },
  {
    id: "cases",
    scope: "general",
    labelZh: "分段函数",
    labelEn: "Piecewise (cases)",
    descZh: "LaTeX cases 分段公式",
    descEn: "LaTeX cases environment",
    keywords: ["cases", "piecewise", "分段函数", "分段", "fenduan", "fd", "math"],
    badge: "{",
    tint: "ochre",
  },
  {
    id: "matrix",
    scope: "general",
    labelZh: "矩阵",
    labelEn: "Matrix (bmatrix)",
    descZh: "LaTeX bmatrix 矩阵",
    descEn: "LaTeX bmatrix environment",
    keywords: ["matrix", "bmatrix", "矩阵", "juzhen", "jz", "math"],
    badge: "[ ]",
    tint: "ochre",
  },
  {
    id: "table",
    scope: "general",
    labelZh: "表格",
    labelEn: "Table",
    descZh: "可编辑原生表格",
    descEn: "Editable native table",
    keywords: ["table", "grid", "表格", "biaoge", "bg"],
    icon: "table",
    tint: "emerald",
  },
  {
    id: "image",
    scope: "general",
    labelZh: "图片",
    labelEn: "Image",
    descZh: "从本地选择并插入图片",
    descEn: "Pick and insert an image",
    keywords: ["image", "img", "pic", "picture", "figure", "图片", "插入图片", "tupian", "tp"],
    icon: "image",
    tint: "amber",
  },
  {
    id: "hr",
    scope: "general",
    labelZh: "分割线",
    labelEn: "Divider",
    descZh: "水平分隔线",
    descEn: "Horizontal rule",
    keywords: ["hr", "divider", "rule", "line", "---", "分割线", "分隔线", "fengexian", "fgx"],
    icon: "minus",
    tint: "neutral",
  },
];

const AUTHORING_ITEMS: readonly RichSlashItem[] = [
  {
    id: "subtasks",
    scope: "authoring",
    labelZh: "子任务评分表",
    labelEn: "Subtasks table",
    descZh: "带分值与限制的子任务表",
    descEn: "Subtask scoring & constraints table",
    keywords: ["subtask", "subtasks", "score", "子任务评分表", "子任务", "zirenwu", "zrw"],
    icon: "listPlus",
    tint: "teal",
  },
  {
    id: "hint",
    scope: "authoring",
    labelZh: "提示章节",
    labelEn: "Note section",
    descZh: "插入提示二级标题与正文",
    descEn: "Insert Note heading and body",
    keywords: ["hint", "note", "提示章节", "提示", "tishi", "ts"],
    icon: "info",
    tint: "teal",
  },
  {
    id: "interaction",
    scope: "authoring",
    labelZh: "交互章节",
    labelEn: "Interaction section",
    descZh: "插入交互协议二级标题",
    descEn: "Insert Interaction heading",
    keywords: ["interaction", "interactive", "protocol", "交互章节", "交互", "jiaohu", "jh"],
    icon: "bot",
    tint: "violet",
  },
  {
    id: "typst",
    scope: "authoring",
    labelZh: "原始 Typst 块",
    labelEn: "Raw Typst block",
    descZh: "嵌入原始 Typst 排版或矢量图",
    descEn: "Fenced raw Typst code block",
    keywords: ["typst", "raw", "vector", "diagram", "原始", "yst"],
    icon: "code",
    tint: "sky",
  },
];

/** Returns the command catalog for `scope` (`"general"` or `"authoring"`). */
export function slashItemsForScope(scope: SlashScope): readonly RichSlashItem[] {
  return scope === "authoring" ? [...GENERAL_ITEMS, ...AUTHORING_ITEMS] : GENERAL_ITEMS;
}

/** Filters slash items by prefix / substring against id, localized labels, and keywords. */
export function filterSlashItems(items: readonly RichSlashItem[], query: string): RichSlashItem[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...items];
  return items.filter((item) => {
    if (item.id.toLowerCase().startsWith(q)) return true;
    if (item.labelZh.toLowerCase().includes(q) || item.labelEn.toLowerCase().includes(q)) return true;
    return item.keywords.some((kw) => kw.toLowerCase().startsWith(q));
  });
}

function makeSubtaskTableNode(lang: PublishLanguage): RichNodeJSON {
  const isEn = lang === "english";
  const headerCell = (label: string): RichNodeJSON => ({
    type: "tableHeader",
    content: [{ type: "paragraph", content: [{ type: "text", text: label }] }],
  });
  const textCell = (text: string): RichNodeJSON => ({
    type: "tableCell",
    content: [{ type: "paragraph", content: [{ type: "text", text }] }],
  });
  const mathCell = (latex: string): RichNodeJSON => ({
    type: "tableCell",
    content: [{ type: "paragraph", content: [{ type: "inlineMath", attrs: { latex } }] }],
  });

  return {
    type: "table",
    content: [
      {
        type: "tableRow",
        content: [
          headerCell(isEn ? "Subtask" : "子任务"),
          headerCell(isEn ? "Score" : "分值"),
          headerCell(isEn ? "Constraints" : "特殊性质"),
        ],
      },
      {
        type: "tableRow",
        content: [textCell("1"), textCell("20"), mathCell("n \\le 10")],
      },
      {
        type: "tableRow",
        content: [textCell("2"), textCell("30"), mathCell("n \\le 1000")],
      },
      {
        type: "tableRow",
        content: [
          textCell("3"),
          textCell("50"),
          textCell(isEn ? "No additional constraints" : "无特殊限制"),
        ],
      },
    ],
  };
}

/** Items that turn the caret's block into another kind of block (the rest insert or change the list). */
const TURN_INTO = new Set(["h1", "h2", "h3", "quote", "cpp", "typst"]);

/** Executes a slash / block-insert item on `session`, optionally deleting `replaceRange` first. */
export function executeSlashItem(
  session: RichEditorSession,
  item: RichSlashItem,
  options: {
    replaceRange?: RichRange | null;
    publishLanguage?: PublishLanguage;
    onInsertImage?: () => void | Promise<void>;
  },
): void {
  if (options.replaceRange && options.replaceRange.to > options.replaceRange.from) {
    session.run(deleteRange(options.replaceRange));
  }
  // A block turned into another kind leaves its list first (Notion turns a to-do into a heading,
  // not a heading inside a to-do), as upstream `BlockEditorDemo`'s `convert`.
  if (TURN_INTO.has(item.id)) {
    for (let i = 0; i < 4; i++) {
      const listItem = session.isActive("taskItem") ? "taskItem" : session.isActive("listItem") ? "listItem" : null;
      if (!listItem || !session.run(liftListItem(listItem))) break;
    }
  }

  const lang = resolveSnippetLanguage(options.publishLanguage);

  switch (item.id) {
    case "h1":
      session.run(setNode("heading", { level: 1 }));
      break;
    case "h2":
      session.run(setNode("heading", { level: 2 }));
      break;
    case "h3":
      session.run(setNode("heading", { level: 3 }));
      break;
    case "ul":
      session.run(toggleList("bulletList", "listItem"));
      break;
    case "ol":
      session.run(toggleList("orderedList", "listItem"));
      break;
    case "taskList":
      session.run(toggleList("taskList", "taskItem"));
      break;
    case "quote":
      session.run(toggleWrap("blockquote"));
      break;
    case "cpp":
      session.run(setNode("codeBlock", { language: "cpp" }));
      break;
    case "blockMath":
      session.run(insertContent({ type: "blockMath", attrs: { latex: "" } }));
      break;
    case "cases":
      session.run(
        insertContent({
          type: "blockMath",
          attrs: {
            latex: "f(x) = \\begin{cases}\n  , & x \\le 0 \\\\\n  , & x > 0\n\\end{cases}",
          },
        }),
      );
      break;
    case "matrix":
      session.run(
        insertContent({
          type: "blockMath",
          attrs: {
            latex: "\\begin{bmatrix}\n  a & b \\\\\n  c & d\n\\end{bmatrix}",
          },
        }),
      );
      break;
    case "table":
      session.run(insertTable({ rows: 3, cols: 3, withHeaderRow: true }));
      break;
    case "image":
      void options.onInsertImage?.();
      return;
    case "hr":
      session.run(insertContent({ type: "horizontalRule" }));
      break;
    case "subtasks":
      session.run(insertContent(makeSubtaskTableNode(lang)));
      break;
    case "hint":
      session.run(
        insertContent([
          {
            type: "heading",
            attrs: { level: 2 },
            content: [{ type: "text", text: lang === "english" ? "Note" : "提示" }],
          },
          { type: "paragraph" },
        ]),
      );
      break;
    case "interaction":
      session.run(
        insertContent([
          {
            type: "heading",
            attrs: { level: 2 },
            content: [{ type: "text", text: lang === "english" ? "Interaction" : "交互方式" }],
          },
          { type: "paragraph" },
        ]),
      );
      break;
    case "typst":
      session.run(setNode("codeBlock", { language: "typst" }));
      break;
    default:
      break;
  }

  session.focus();
}

const ROW_HEIGHT = ROW.list;
const ROW_GAP = SPACE[2];
const MAX_LIST_HEIGHT = 8 * ROW.list;
const MENU_WIDTH = 276;
/** Gap kept between the menu and the window's right edge when it is moved to start at the `/`. */
const EDGE_MARGIN = SPACE[12];

/**
 * The `/` menu, the content of the editor's `bubbleMenu` (upstream `BlockEditorDemo`'s `SlashMenu`):
 * the editor floats it under the caret and keeps it with the text as it scrolls. One row is lit,
 * moved by the arrows or by a real pointer move, never by hover alone.
 */
export function SlashMenu(props: {
  /** The `/`'s page x: the bubble centers on the caret, the menu is moved right to start there. */
  caretX: number;
  items: readonly RichSlashItem[];
  activeIndex: number;
  /** Incremented only on keyboard navigation (ArrowUp/ArrowDown) so the pointer never scrolls the list. */
  navSeq: number;
  onHover: (index: number, at: { x: number; y: number }) => void;
  onSelect: (item: RichSlashItem) => void;
  testID?: string;
}) {
  const shown = signal(false);
  let scrollRef: ScrollRef | undefined;
  let scrollY = 0;
  let raf: number | undefined = requestAnimationFrame(() => {
    raf = undefined;
    shown.set(true);
  });

  cleanup(() => {
    if (raf !== undefined) cancelAnimationFrame(raf);
  });

  // Keep the lit row in view on keyboard navigation only.
  effect(() => {
    const seq = props.navSeq;
    if (seq <= 0) return;
    untracked(() => {
      if (!scrollRef) return;
      const idx = props.activeIndex;
      const rowTop = idx * (ROW_HEIGHT + ROW_GAP);
      const rowBottom = rowTop + ROW_HEIGHT;
      if (idx === 0) {
        scrollRef.scrollTo({ x: 0, y: 0, animated: false });
      } else if (rowTop < scrollY) {
        scrollRef.scrollTo({ x: 0, y: rowTop, animated: false });
      } else if (rowBottom > scrollY + MAX_LIST_HEIGHT) {
        scrollRef.scrollTo({ x: 0, y: rowBottom - MAX_LIST_HEIGHT, animated: false });
      }
    });
  });

  // Half its width, less where that would pass the window's right edge.
  const shift = () =>
    Math.max(0, Math.min(MENU_WIDTH / 2, windowSize().width - EDGE_MARGIN - props.caretX - MENU_WIDTH / 2));
  const scale = () => overlayTransform(shown());
  const dark = () => colorScheme() === "dark";

  return (
    <View
      testID={props.testID ?? "rich-slash-menu"}
      role="listbox"
      class="bg-popover border border-border"
      style={{
        width: MENU_WIDTH,
        borderRadius: RADIUS.lg,
        padding: SPACE[6],
        overflow: "hidden",
        boxShadow: popoverShadow(),
        transformOrigin: "top left",
        opacity: shown() ? 1 : 0,
        transform: `translateX(${shift()}px)${scale() ? ` ${scale()}` : ""}`,
        ...overlayTransition(shown()),
      }}
    >
      <Scroll
        ref={(r) => {
          scrollRef = r;
        }}
        onScroll={(e) => {
          scrollY = e.offset.y;
        }}
        style={{ maxHeight: MAX_LIST_HEIGHT }}
      >
        <View style={{ gap: ROW_GAP }}>
          <Each of={props.items} key={(it) => it.id}>
            {(item, idx) => {
              const active = () => props.activeIndex === idx();
              const palette = () => tintPalette(item().tint, dark());
              return (
                <View
                  testID={`rich-slash-item-${item().id}`}
                  role="option"
                  onPress={() => props.onSelect(item())}
                  onMouseMove={(e) => {
                    if (!active()) props.onHover(idx(), e.pagePosition);
                  }}
                  class={active() ? `bg-accent ${FOCUS_RING}` : FOCUS_RING}
                  style={{
                    height: ROW_HEIGHT,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[12],
                    borderRadius: inner(RADIUS.lg, SPACE[6]),
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[8],
                    ...colorTransition(),
                  }}
                >
                  <View
                    style={{
                      width: CONTROL.sm,
                      height: CONTROL.sm,
                      borderRadius: RADIUS.sm,
                      backgroundColor: palette().bg,
                      alignItems: "center",
                      justifyContent: "center",
                      flexShrink: 0,
                    }}
                  >
                    <If
                      when={Boolean(item().icon)}
                      else={
                        <Text
                          style={{
                            fontSize: (item().badge?.length ?? 0) >= 3 ? FONT_SIZE.micro : FONT_SIZE.caption,
                            fontWeight: FONT_WEIGHT.semibold,
                            color: palette().fg,
                            lineHeight: LINE_HEIGHT.caption,
                            numberOfLines: 1,
                          }}
                        >
                          {item().badge ?? ""}
                        </Text>
                      }
                    >
                      <Icon name={item().icon!} size="sm" color={palette().fg} />
                    </If>
                  </View>
                  <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                    <TruncText
                      style={{
                        fontSize: FONT_SIZE.caption,
                        fontWeight: FONT_WEIGHT.semibold,
                        lineHeight: LINE_HEIGHT.caption,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-foreground"
                    >
                      {edText(item().labelZh, item().labelEn)}
                    </TruncText>
                    <TruncText
                      style={{
                        fontSize: FONT_SIZE.micro,
                        lineHeight: LINE_HEIGHT.micro,
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class="text-muted-foreground"
                    >
                      {edText(item().descZh, item().descEn)}
                    </TruncText>
                  </View>
                </View>
              );
            }}
          </Each>
        </View>
      </Scroll>
    </View>
  );
}
