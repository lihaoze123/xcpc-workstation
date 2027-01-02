# Publishing Studio

The Publishing Studio is the core writing and typesetting environment of XCPC Workstation, shared by both single-problem and full-contest editing: the left sidebar shows the problem outline and contest overview, the center pane hosts the statement and editorial editor (WYSIWYG by default, switchable to Markdown source at any time), and the right pane renders a native Typst live preview. When GPU support is available, the preview uses Vello GPU vector rendering with automatic CPU tiled fallback, supporting `0.1`–`24`x zoom and smooth 2D panning.

![XCPC Workstation Publishing Studio: outline sidebar, editor, and live preview](../assets/images/studio.png)

## Statement Syntax & Section Recognition

A problem statement uses a single Markdown file (`statement.md`, or bilingual `statement.zh.md` / `statement.en.md`) as its single source of truth, supporting GFM tables and lists, LaTeX math expressions, and raw Typst blocks.

### Automatic Section Recognition via Level-2 Headings

Content before the first level-2 heading (`##`) is automatically treated as the **Problem Description**. Subsequent `##` headings are matched against Chinese and English keywords (trailing colons stripped, English case-insensitive) and mapped to the template's standard section styles:

| Standard Section | Recognized `##` Heading Keywords |
| :--- | :--- |
| Description (heading hidden) | `题目描述`, `Description` (the heading itself is omitted; body text is output directly) |
| Input Format | `输入`, `输入格式`, `Input` |
| Output Format | `输出`, `输出格式`, `Output` |
| Interaction Protocol | `交互`, `交互协议`, `交互方式`, `Interaction` |
| Sample Table Anchor | `样例`, `Examples` (explicitly sets where the sample table is inserted) |
| Sample Explanation | `样例解释`, `样例说明`, `Explanation` |
| Note / Hint | `提示`, `说明`, `备注`, `Note`, `Notes`, `Hint` |
| Constraints | `约束`, `数据范围`, `Constraints` |
| Scoring | `评分`, `Scoring` |
| Background | `背景`, `题目背景`, `Background` |
| Specification | `题目要求`, `Specification` |
| Illustration | `图表说明`, `Illustration` |
| Subtasks | `子任务`, `Subtasks` |

Any `##` heading not listed above is typeset as a standard custom section; level-3 and deeper headings render as bold paragraphs.

### Math Expressions & Raw Typst Blocks

Write inline LaTeX math with `$...$` and display math with `$$...$$`; the embedded MiTeX engine converts them to Typst math in real time. In Chinese mode, `\le` and `\ge` automatically render as slanted `⩽` and `⩾`, and `\left...\right` converts to adaptive Typst delimiters.

When you need vector drawings such as the bundled offline `cetz` package, custom layouts, or `pinit` / `mannot` annotations, insert a fenced ```` ```typst ```` code block in Markdown. The conversion pipeline passes it directly to the Typst engine.

### Images & Width Control

Images must reside inside the current problem directory (storing them under `assets/` is recommended for use with the **Assets** gallery; paths escaping the problem directory, absolute paths, and external URLs are disallowed). Append `{width=NN%}` (range `10%`–`100%`, decimals supported) after standard image syntax to center the image at a percentage of the text area width:

```markdown
![](assets/graph.png){width=60%}
```

Images without a `{width=...}` attribute are typeset inline.

## Rich Text Editing & Lossless Source Round-Trip

Statements and editorials open on a block-based rich text paper by default while preserving a lossless round-trip with the underlying Markdown source.

### WYSIWYG Statement Paper

Headings, lists, tables, and code blocks display as typeset, inline `$...$` and display `$$...$$` math render instantly via native KaTeX, and clicking a formula edits its TeX in place. Hover the `+` to the left of a block to add a block below it with the `/` menu open; selecting text brings up a format bar for bold, italic, inline code, inline math, and links.

The file on disk stays the same `.md`: switching between the block editor and source mode never rewrites the file, and only real edits are saved atomically as canonical Markdown. Click **Source** at the top right of the editor to switch to the Markdown source editor and **Rich text** to switch back; this preference is shared across Notes, snippet notes, and the Publishing Studio, and both modes support `Ctrl+F` find and `Ctrl+H` replace. The source editor includes line numbers, ink-toned prose and headings, dimmed `#`, `*`, and `$` markers, and syntax-colored code blocks, with font, size, line height, and ligatures configurable in the Editor Typography section of **Settings → Appearance**.

### Slash Command Menu (`/`)

Type `/` at the start of a line or after whitespace to open the block menu, filtered by Chinese or English keywords and pinyin prefixes: headings, lists, task list, quote, C++ code block, display math, piecewise function (`\begin{cases}`), matrix (`\begin{bmatrix}`), table, image (opens **Assets**), and divider. The Publishing Studio adds the subtask scoring table, the **Note** and **Interaction** sections, and the raw ```` ```typst ```` block. Prose templates (subtasks, notes, interaction) follow the problem's publishing language.

## Samples & Assets

Samples are stored **only in the problem's `samples/` directory** (`01.in` / `01.ans`, `02.in` / `02.ans`, …) rather than embedded in statement Markdown, and are automatically rendered as sample tables during typesetting:

- Switch to the **Samples** tab in the studio to edit each sample's input and output side by side, add or delete pairs, and drag to reorder them.
- By default, the sample table is inserted after the Input / Output / Interaction sections and before the next section. To place it elsewhere, add a `## Examples` (or `## 样例`) heading as an anchor; any text beneath that heading appears immediately after the sample table.
- When using [Problem Authoring & Export](../problem-build/index.md), files in `samples/` are automatically included as the leading test cases during validation and verification.

Open **Assets** from the image item of the `/` menu or the Properties panel to manage images under `problems/<slug>/assets/`: import local images, inspect thumbnails or full-size lightbox previews with pixel dimensions and file sizes, open the statement or editorial that references an image, safely rename files (automatically updating Markdown references), batch-clean unused files, insert Markdown references at the caret, or apply width presets (`50%` / `75%` / `100%`) to referenced images.

## Focus Mode, Split Export & Bilingual Writing

Enabling **Focus Mode** collapses both the left outline and right preview to leave a centered editing paper, and outside Focus Mode you can still toggle the right preview pane independently. In a draft (unlocked) contest outline, right-click any problem and choose **Remove from Contest** to drop it from the contest—prompting first if contest overrides exist, clearing overrides, re-lettering remaining problems `A`–`Z`, and keeping the problem in the library.

The studio top bar provides a split export button: click the primary action to export the current view as PDF (`Ctrl+Shift+E`), or open the dropdown arrow to export statement PDF, editorial PDF, per-page PNGs, or inspect the generated Typst source.

A single problem directory can hold both `statement.zh.md` and `statement.en.md` (or a single `statement.md`) while sharing one set of `samples/`, limits, and `assets/`. Switch contest language in **Properties → Info** (or the `language` field in `contest.toml`), or pass `--language` when building a single problem via CLI; the engine selects the corresponding statement file and adapts template headings and limit labels automatically.

## Live Diagnostics & Preflight Checks

As you edit, the studio continuously runs `xcpc-lint` preflight checks and Typst compilation in the background. Results are summarized in the floating HUD capsule at the bottom of the preview pane, staying silent when clean and showing a badge only when issues are detected.

`xcpc-lint` structural and asset preflight checks detect missing referenced problems or images (including external URLs or escaping paths), missing template files, unpaired or non-sequential sample numbering (not starting from `01`), missing Input/Output sections (or missing Interaction section for interactive problems, or missing Subtasks section when `[[subtask]]` is declared), and missing `editorial.md` when exporting editorials or finalizing a contest.

Compilation and layout overflow checks detect LaTeX math conversion errors, Typst template or raw-block errors and warnings, and overflow warnings when prose, formulas, graphics, or images exceed page margins. Click a diagnostic with a page number to turn the preview directly to that page.
