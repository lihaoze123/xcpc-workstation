# Phase 10.6：全站原生 RichEditor 与 Block Editor 升级

> 2026-12-06 `/grill-me` 对齐定稿，排期位于 Phase 10.5（纯选手闭环修复）之后、Phase 11（做题伴侣）之前。
> 目标：将全站 Markdown 编辑从基于等宽代码网格的 `<Editor>` 升级为 NSH 0.7.1 原生 `<RichEditor>`（ProseMirror / Tiptap）所见即所得写作体验，按场景区分「流式 RichEditor」与「带 `+` 块插入的 Block Editor」，保留一键「富文本 ⇄ 源码」兜底，同时严格保证磁盘 `.md` 单一事实源与无损往返。
> **实现基线（不造轮子）**：直接基于 NSH 官方 Gallery 的 **Block editor** 示例（`https://nsh.dev/play/gallery/index.html` → `Apps > Block editor`，已原生实现 `+` 块插入、`/` 块菜单、标题/列表/任务清单/引用/原生表格与选区浮动格式条）进行复用与改造，**去掉左侧 `⋮⋮` 拖拽手柄、仅保留 `+` 按钮**，严禁从零手搓交互壳，只在其之上增量叠加 XCPC 专用节点与流式裁剪。

---

## 1. 场景边界：流式 RichEditor vs Block Editor

基于 NSH 0.7.1 `<RichEditor>` 同一套文档引擎，按写作场景分为两种形态：

| 形态 | 适用场景 | 交互特征 |
| :--- | :--- | :--- |
| **流式 RichEditor**（Typora / Bear 风） | 笔记顶部短输入框、算法库说明（`SnippetStudio` `notes.md`） | 零左侧边缘控件噪音，聚焦连续打字、Markdown 输入规则、`bubbleMenu`、`/` 与 `@`、行内公式/图片所见即所得 |
| **Block Editor**（精简版，仅留 `+`） | 全屏笔记长复盘、出题工作室题面与题解（`StudioView`） | 在 `<RichEditor contentLayer>` 中悬停左侧仅保留 `+` 块插入按钮（**去掉 `⋮⋮` 拖拽手柄**），点击快捷插入公式块、代码块、图片、表格、章节与提示块 |

- **全屏笔记联动**：切入 `<RichEditor>` 后，笔记全屏页**取消「阅读 / 编辑」两态割裂**，直接以居中单栏专注纸面（约 `760–820px`）的所见即所得可编辑 Block Editor 打开并自动保存（只读工作区自动锁定不可编辑）；全屏按钮图标统一为 `maximize2`，左上角返回按钮文案为「返回笔记」（不出现「时间流」等内部术语）；仅当用户在全屏页切换到「源码模式」时提供左右分栏实时预览。
- **笔记编辑框左下角 `+` 菜单**：改为 5 项实用菜单（插入图片、添加附件、关联题目 / VP / 模板触发 `@`、插入公式块、插入代码块），不做音频/位置/常驻格式栏。

---

## 2. 一键「富文本 ⇄ 源码」兜底与 Vim 定位

- **默认态**：所有 Markdown 编辑场景默认以 `<RichEditor>` 打开。
- **源码兜底**：仅长文档场景（全屏笔记、算法库说明 `notes.md`、出题工作室 `StudioView`）在工具栏提供一键切换按钮（及快捷键）「富文本 ⇄ 源码」；笔记顶部短输入框保持干净不放源码按钮，切入全屏后可随时切源码。切到源码态复用现有 `<Editor>` 源码编辑器，承接：
  - 出题场景精确行列号编译/Lint 诊断定位与极端排版微调；
  - 现有 Vim 子集键位模式（`<RichEditor>` 富文本态不强塞 Vim 键位）；
  - 罕见 Markdown / LaTeX / Typst 边缘语法的直接编辑。
- **状态同步**：切换模式时按当前 Markdown 文本原子同步，保留未保存状态与撤销边界，零闪白。

---

## 3. 数学公式与 XCPC 专用节点

### 3.1 数学公式（行内 vs 块级区别处理）
- **编辑期渲染**：行内 `$…$` 与块级 `$$…$$` 在编辑期均采用 NSH 原生 KaTeX 零延迟渲染（字体与正文基线自然对齐；出题工作室右侧 PDF 仍由 `xcpc-engine` 实时编译）。
- **行内公式 `$…$`**：支持输入规则 `$...$` 自动转为行内公式并始终保持渲染态；点击或键盘进入时，就近浮出紧凑的 TeX 输入气泡（带实时渲染预览、Enter 确认、Esc 取消，暂不做重型 LaTeX 命令补全下拉），避免展开时导致整段文字横向剧烈跳动。
- **块级公式 `$$…$$`**：支持行首 `$$` + 空格/回车自动转块级公式；选中或点击进入时，原地展开为「上方 TeX 源码输入 + 下方实时预览」双层块（方便编写矩阵、分段函数 `cases` 与多行推导），失焦或 `mod+Enter` 收起为纯渲染公式块。

### 3.2 XCPC 专用块与属性保真
- **```` ```typst ```` 原始块**：作为独立的代码围栏节点（标注 `Typst` 语言徽章 + 等宽编辑 + 右侧 PDF 实时编译），序列化时原样输出 ```` ```typst ... ``` ````。
- **图片与 `{width=NN%}` 宽度属性**：
  - 支持粘贴图片（`onPasteFiles`）、拖拽本地图片与左下角 `+` 按钮插图，自动落盘当前上下文的资源目录（题目 `assets/` 或笔记 `notes/assets/`）；
  - 选中图片节点时浮出轻量宽度预设条（`50% / 75% / 100%` / 默认行内），序列化回 `![](./assets/a.png){width=NN%}`（默认行内时不写属性）。
- **代码块与原生表格**：
  - 代码块支持语言切换、一键复制与语法高亮；
  - 复用 `<RichEditor>` 原生表格能力（增删行列、`Tab` 跳转单元格、对齐），序列化为标准 GFM 表格。
- **标配写作交互件**：
  - 选中文字弹出 `bubbleMenu`（粗体、斜体、行内代码、行内公式、链接、清除格式；粘贴 URL 到选区自动包装为链接）；
  - 接入原生 `suggestion` 插件统一驱动 `/` 斜杠菜单与笔记中的 `@` 关联选择器（修复全屏下 `@` 触发异常）；`/` 菜单**按场景严格隔离**：
    - **通用写作集**（笔记顶部短输入、全屏笔记、算法库 `notes.md`）：标题、无序/有序列表、任务清单、引用、代码块、公式块、分段函数 `cases` / 矩阵 `bmatrix`、表格、图片、分割线；
    - **出题扩展集**（仅 `StudioView` 追加）：子任务评分表、提示章节、交互章节、原始 Typst 块。

---

## 4. Markdown 单一事实源与无损往返护栏

- **磁盘格式零变更**：磁盘上仍是纯 `.md`（`statement*.md`、`editorial.md`、`notes/*.md`、`snippets/*/notes.md`），不写入 ProseMirror JSON，完全兼容 Git、外部编辑器与 MCP Agent。
- **外部修改无损同步**：外部（如 MCP Agent 或外部编辑器）修改 `.md` 经 `notify` 触发时，无未保存改动原地刷新 `<RichEditor>` 文档，有未保存改动走现有冲突二选一提示。
- **编解码在 Rust Core**：Markdown ⇄ 编辑器文档（ProseMirror JSON）由 `crates/xcpc-convert/src/rich_doc.rs` 完成：读取复用题面管线的 `pulldown-cmark` 方言（GFM + 数学，去掉编辑器 schema 没有的上下标），只在方言留作文本的地方做薄胶水（`==高亮==`、笔记 `#tag`、图片尾随 `{width=…}`、独占行的 `$$…$$` 提升为块级公式）；写出为规范 Markdown 并按方言转义。前端 `markdownCodec.ts` 只经 `Preview.richDocFromMarkdown` / `Preview.richDocToMarkdown` 桥接，不在 TypeScript 中解析 Markdown。
- **往返保真回归测试**：在迁移前建立专门的 Markdown 往返测试集，覆盖全部 `tests/fixtures/olymp-ref/` 基准题面、含 ```` ```typst ```` 原始块、复杂行内/块级公式、GFM 表格、`{width=NN%}` 图片、列表嵌套与中文混排，确保「解析 → 编辑无关段落 → 序列化」不破坏既有语法与 Typst 编译结果。

---

## 5. 不做（Phase 10.6 边界）
- 不将 ProseMirror JSON 落盘替代 `.md`；
- 不在 `<RichEditor>` 富文本态强行实现 Vim 键位（Vim 用户一键切源码态即可）；
- 不做协同编辑、评论批注、多栏排版画布等 Notion 重型文档特性。

---

## 6. 实施分批建议
1. **Batch 1（共用 `<RichMarkdownEditor>` 底座 + 往返保真测试）**：基于 NSH `<RichEditor>` 封装统一组件，落地 `stream` / `block` 双模式、行内气泡公式 + 块级双层公式、图片 `{width=NN%}`、```` ```typst ```` 块、原生表格、`bubbleMenu`、`/` 与 `@` `suggestion`、「富文本 ⇄ 源码」切换，并跑通全量 Markdown 往返回归测试。
2. **Batch 2（笔记与算法库说明接入）**：替换 `NotesView`（顶部流式 + 全屏 Block Editor）与 `SnippetStudio` `notes.md`（流式），完成实机中文 IME / 长文档 / 粘贴图片 / 撤销重做验收。
3. **Batch 3（出题工作室接入与收口）**：替换 `StudioView` 题面与题解编辑器（Block Editor + 一键切源码 + 与右侧 Typst 预览的诊断和 `Ctrl+点击` 定位衔接），同步更新双语 `website/` 文档与快捷键说明。
