---
title: 排版模板插件指南
---

# 排版模板插件指南

排版模板（`template`）插件通过纯声明式 Typst 模块与配套资源（徽标、矢量图、字体等）扩展 XCPC Workstation 的 PDF 出版能力，无需编写任何 JavaScript，也无需构建工具链。

由于纯 `template` 插件不申请网络、凭据或工作区读写权限，安装或链接后**免除信任确认弹窗**（`pending_trust = false`）。引擎会在编译期以只读虚拟路径 `/plugins/<plugin_id>/...` 挂载该插件目录，并严格限制文件访问不越出插件根目录。

一个模板插件可以同时包含三种类型的模板：

- `statement`：单题题面与比赛试题册
- `editorial`：单题题解与比赛题解册
- `trd`：团队参考手册（TRD）与单条算法模板预览

---

## 1. 目录结构与脚手架初始化

使用 `xcpc plugin init` 生成可立即校验并编译的模板插件脚手架：

```bash
xcpc plugin init ./my-template --kind template
```

生成的目录结构如下：

```text
my-template/
├── manifest.toml            # 插件清单，声明 capabilities = ["template"]
├── templates/
│   └── sample.typ           # 导出 #let schema 与 #let render(doc)
├── assets/
│   └── badge.svg            # 模板内通过相对路径或 /plugins/<id>/assets/... 引用
└── fonts/                   # 可选：放入 .ttf / .otf / .ttc 字体并在 manifest.toml 启用 font_dirs
```

> 纯 `template` 插件无需 `index.js`、`package.json` 或 Node.js 环境。

---

## 2. 完整可运行示例

以下两份文件与 `assets/badge.svg` 组合即可直接通过 `xcpc plugin check` 与 `xcpc build`。

### `manifest.toml`

```toml
id = "my-template"
name = "My Template Pack"
version = "0.1.0"
description = "面向校赛与区域赛的声明式 Typst 排版模板插件。"
author = "Your Name"
capabilities = ["template"]
# 如需随插件分发自定义字体，放入 .ttf / .otf / .ttc 后取消注释：
# font_dirs = ["fonts"]

[[templates]]
id = "sample"
entry = "templates/sample.typ"
kind = "statement"
name = "My Template"
description = "支持声明式参数与配套徽标资源的试题册模板。"
```

### `templates/sample.typ`

```typst
// 声明式 Typst 排版模板插件示例
// 引擎提供只读内置模块：/xcpc/defaults.typ、/xcpc/fonts.typ、/xcpc/markdown.typ、/xcpc/mono.tmTheme
#import "/xcpc/defaults.typ": section, samples, subsection, runin
#import "/xcpc/fonts.typ": cjk-song, lm-roman-10

#let schema = (
  kind: "statement",
  name: (zh: "示例试题册模板", en: "Sample Statement Template"),
  description: (
    zh: "支持自定义强调色、页眉徽标与单题限时的声明式排版模板",
    en: "Declarative statement template with accent color and header badge",
  ),
  groups: (
    (id: "layout", label: (zh: "版式", en: "Layout")),
  ),
  fields: (
    (
      key: "accent",
      label: (zh: "强调色", en: "Accent Color"),
      type: "color",
      scope: "book",
      group: "layout",
      default: "#0B6989",
    ),
    (
      key: "show-badge",
      label: (zh: "显示页眉徽标", en: "Show Header Badge"),
      type: "bool",
      scope: "book",
      group: "layout",
      default: true,
    ),
    (
      key: "badge-height",
      label: (zh: "徽标高度", en: "Badge Height"),
      type: "length",
      scope: "book",
      group: "layout",
      default: "12pt",
      when: (show-badge: true),
    ),
  ),
)

#let render(doc) = {
  let opts = doc.at("options", default: (:))
  let accent-hex = opts.at("accent", default: "#0B6989")
  let accent = if type(accent-hex) == str and accent-hex.starts-with("#") {
    rgb(accent-hex)
  } else {
    rgb("#0B6989")
  }
  let show-badge = opts.at("show-badge", default: true)

  set document(
    title: doc.at("pdf-title", default: doc.at("name", default: "")),
    author: if doc.at("pdf-author", default: none) != none { doc.pdf-author } else { () },
  )
  set page(
    paper: "a4",
    margin: (x: 20mm, y: 20mm),
    header: context {
      set text(size: 9pt, fill: luma(110))
      grid(
        columns: (auto, 1fr, auto),
        align: horizon,
        column-gutter: 6pt,
        // 也可写作 image("../assets/badge.svg", height: 12pt)
        if show-badge { image("/plugins/my-template/assets/badge.svg", height: 12pt) } else { none },
        doc.at("name", default: ""),
        counter(page).display(),
      )
      line(length: 100%, stroke: 0.5pt + accent)
    },
  )
  set text(font: (lm-roman-10, cjk-song), size: 10.5pt)
  show math.equation: set text(font: "Latin Modern Math")

  for (idx, prob) in doc.at("problems", default: ()).enumerate() {
    if idx > 0 { pagebreak(weak: true) }
    // 供桌面端预览与 CLI 定位每道题的起始页码
    [#metadata((label: prob.at("label", default: ""))) <xcpc-problem>]
    block(below: 8pt)[
      #text(size: 15pt, weight: "bold", fill: accent)[
        #prob.at("label", default: ""). #prob.at("title", default: "")
      ]
    ]
    prob.at("body", default: [])
  }
}
```

> 模板内引用插件自身资源时，既可以使用绝对虚拟路径 `"/plugins/<plugin_id>/assets/..."`，也可以使用相对当前 `.typ` 文件的路径 `"../assets/..."`；相对路径在比赛或 TRD 冻结归档至 `snapshot/` 后仍可保持免修改兼容。

---

## 3. 完整字段参考

本节列出 `manifest.toml` 清单字段、`#let schema` 参数契约以及 `#let render(doc)` 接收的文档字典结构。

### 3.1 `manifest.toml` 字段与大小上限

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :---: | :--- |
| `id` | `string` | 是 | 插件唯一标识，1–64 字符，须以小写 ASCII 字母或数字开头，仅允许 `a-z`、`0-9`、`-`、`_`。 |
| `name` | `string` | 是 | 插件显示名称，不可为空。 |
| `version` | `string` | 是 | 版本号（如 `"0.1.0"`），不可为空。 |
| `description` | `string` | 否 | 插件简介。 |
| `capabilities` | `string[]` | 是 | 须包含 `"template"`；纯模板插件无需 `entry` 或 `permissions`。 |
| `font_dirs` | `string[]` | 否 | 插件内相对目录列表（如 `["fonts"]`），引擎会按需扫描其中的 `.ttf` / `.otf` / `.ttc` 字体，仅在使用该插件模板时激活并按 `(plugin_id, version, mtime)` 缓存。 |
| `[[templates]]` | `table[]` | 是 | 至少声明 1 个模板项。 |
| `templates[].id` | `string` | 是 | 模板标识（同插件内唯一，遵循与插件 `id` 相同的字符规范）；最终引用名为 `plugin:<plugin_id>/<template_id>`。 |
| `templates[].entry` | `string` | 是 | 插件内相对路径，须以 `.typ` 结尾，不得包含 `..` 或符号链接。 |
| `templates[].kind` | `string` | 否 | `"statement"`（默认）、`"editorial"` 或 `"trd"`；建议与 `.typ` 内 `schema.kind` 保持一致。 |
| `templates[].name` | `string` | 否 | 模板显示名称。 |
| `templates[].description` | `string` | 否 | 模板简介。 |

**体积与安全上限**：

- 单个字体文件（`.ttf` / `.otf` / `.ttc`）：**≤ 25 MiB**
- 整个插件解压后总大小：**≤ 64 MiB**
- 插件目录与 `font_dirs` 内禁止包含任何符号链接或路径穿越（`..`、绝对路径、反斜杠 `\`）

### 3.2 `#let schema` 声明式参数契约

导出 `#let schema = (...)` 后，桌面端出版配置面板会自动生成对应的图形化控件并把用户配置写入 `workspace.toml` / `contest.toml` / `trd.toml` 的 `[template-options.<tpl>]` 中。

#### 顶层字段

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `kind` | `str` | `"statement"`（默认）、`"editorial"` 或 `"trd"`。 |
| `name` | `str` 或 `(zh: ..., en: ...)` | 模板名称。 |
| `description` | `str` 或 `(zh: ..., en: ...)` | 模板说明。 |
| `groups` | `array` | 分组列表，每项为 `(id: "...", label: ...)`。 |
| `fields` | `array` | 参数字段列表（属性见下表）。 |

#### 单个字段属性

| 属性 | 类型 | 说明 |
| :--- | :--- | :--- |
| `key` | `str` | 必填。参数键名，对应 `doc.options.<key>` 或 `prob.options.<key>`。 |
| `label` | `str` 或双语字典 | 控件标题（省略时回退为 `key`）。 |
| `description` | `str` 或双语字典 | 控件辅助说明。 |
| `type` | `str` | 字段类型，支持下表全部 9 种类型（省略时默认为 `"string"`）。 |
| `scope` | `str` | `"book"`（默认，整册级配置）或 `"problem"`（单题覆写配置）。 |
| `group` | `str` | 关联的 `groups[].id`。 |
| `default` | 对应类型值 | 默认值。 |
| `choices` | `array` | 供 `enum` 使用：可为 `((value: "auto", label: (zh: "自动", en: "Auto")),)` 或纯字符串数组 `("a", "b")`。 |
| `presets` | `str[]` | 快捷预设候选项列表。 |
| `min` / `max` / `step` | `number` | 供 `number` 类型控件使用的数值范围与步长。 |
| `placeholder` | `str` 或双语字典 | 输入框占位提示。 |
| `when` | `dict` | 条件显隐规则（如 `when: (show-badge: true)`），当所有指定键的值均匹配时显示该字段。 |

#### 全部 9 种字段 `type`

| `type` | 传递给 Typst 的值类型 | 默认回退值 | 典型用途 |
| :--- | :--- | :--- | :--- |
| `"string"` | `str` | `""` | 单行文本（页眉副标题、主办方名称等） |
| `"bool"` | `bool` | `false` | 开关项（是否显示封面、空白页、徽标等） |
| `"enum"` | `str` | `""` | 离散枚举选择（配合 `choices`） |
| `"lines"` | `array<str>` | `()` | 多行文本（封面致谢、注意事项条目等） |
| `"number"` | `int` 或 `float` | `0.0` | 数值输入（栏数、哈希行间隔，配合 `min`/`max`/`step`） |
| `"length"` | `str` | `""` | Typst 长度字符串（如 `"10.5pt"`、`"20mm"`） |
| `"color"` | `str` | `""` | 十六进制颜色字符串（如 `"#0B6989"`） |
| `"font"` | `str` | `""` | 字体家族名选择 |
| `"image"` | `str` | `""` | 工作区或资源图片路径选择 |

### 3.3 `#let render(doc)` 传入的 `doc` 字典契约

每个模板模块**必须**导出 `#let render(doc) = { ... }`。不同模式下 `doc` 的精确字段如下：

#### 试题册 / 题解册模式（`kind = "statement"` / `"editorial"`）

| `doc` 顶层字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `name` | `str` | 比赛名称（单题模式下为空字符串 `""`）。 |
| `location` | `str` 或 `none` | 比赛地点。 |
| `date` | `str` 或 `none` | 比赛日期。 |
| `author` | `str` 或 `none` | 比赛作者 / 出题组。 |
| `language` | `str` | `"chinese"` 或 `"english"`。 |
| `book` | `str` | `"statements"`（试题册）或 `"editorial"`（题解册）。 |
| `single` | `bool` | 是否为单题独立预览 / 导出。 |
| `pdf-title` | `str` 或 `none` | 建议写入 PDF 元数据的文档标题。 |
| `pdf-author` | `str` 或 `none` | 建议写入 PDF 元数据的作者。 |
| `options` | `dict` | 合并后的整册级模板参数（工作区默认 + 比赛覆写 + 兼容开关如 `cover`、`blank-pages`、`show-metadata`）。 |
| `problems` | `array<dict>` | 题目条目列表，每项字段见下表。 |

`doc.problems` 单项字段：

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `str` | 题目目录 slug ID。 |
| `label` | `str` 或 `none` | 比赛题号（如 `"A"`；单题题解模式下为 `none`）。 |
| `title` | `str` | 题目标题（已应用比赛覆写）。 |
| `author` | `str` 或 `none` | 题目作者。 |
| `difficulty` | `int` 或 `none` | 题目难度，`1` 很简单 … `5` 很难。 |
| `tags` | `array<str>` | 题目标签列表。 |
| `sources` | `array<dict>` | 外部来源列表，每项为 `(platform: ..., id: ..., url: ...)`。 |
| `input` / `output` | `str` 或 `none` | 输入 / 输出文件名（标准 I/O 时为 `none`）。 |
| `time-limit` / `memory-limit` | `str` 或 `none` | 按 `language` 格式化后的时间与内存限制（如 `"1 秒"`、`"256 MB"`）。 |
| `samples` | `array<(str, str)>` | 样例 `(输入, 输出)` 二元组列表。 |
| `options` | `dict` | 单题级模板参数（`problem.toml` 对应模板参数及 `show-metadata`）。 |
| `meta` | `array<str>` | 供题解头展示的摘要项（作者、标签、外部来源，不含难度）。 |
| `body` | `content` | 已由 Markdown + 数学公式管线转换好的 Typst 正文内容。 |

#### 团队参考手册（TRD）模式（`kind = "trd"`）

| `doc` 顶层字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `name` | `str` | TRD 名称（单条模板预览时为该算法模板标题）。 |
| `author` | `str` 或 `none` | 队伍或作者名称。 |
| `date` | `str` 或 `none` | 日期。 |
| `language` | `str` | `"chinese"` 或 `"english"`。 |
| `single` | `bool` | 是否为单条算法模板预览。 |
| `pdf-title` / `pdf-author` | `str` 或 `none` | 建议写入 PDF 元数据的标题与作者。 |
| `verify-cmd` | `str` | 赛场哈希校验一行命令（用于封面提示）。 |
| `options` | `dict` | 合并后的整册级模板参数（含 `hash-interval`、`strip-comments` 等）。 |
| `snippet-titles` | `dict<str, str>` | 算法模板 `slug -> title` 映射表，便于渲染依赖标题。 |
| `chapters` | `array<dict>` | 章节列表，每项为 `(title: str, items: array<dict>)`。 |

`chapter.items` 单条算法模板字段：

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `slug` | `str` | 算法模板目录 slug。 |
| `title` | `str` | 算法模板标题。 |
| `tags` | `array<str>` | 标签列表。 |
| `time-complexity` / `space-complexity` | `str` 或 `none` | 时间 / 空间复杂度说明。 |
| `description` | `str` 或 `none` | 简介。 |
| `deps` | `array<str>` | 依赖的其他算法模板 slug 列表。 |
| `has-code` | `bool` | 是否包含源码。 |
| `code-lang` | `str` | 源码语言标识（当前固定为 `"cpp"`）。 |
| `code` | `str` | 已按 `strip-comments` 预处理后的打印源码。 |
| `hash-blocks` | `array<dict>` | 累计哈希块列表，每项为 `(line: int, hash: str, is-final: bool)`。 |
| `total-hash` | `str` | 整段源码的最终校验哈希。 |
| `notes` | `content` 或 `none` | 由 `notes.md` 转换的 Typst 说明内容。 |

---

## 4. 活引用、弹出定制与冻结快照

已启用插件中的模板均通过 `plugin:<plugin_id>/<template_id>` 活引用使用：

### 4.1 在工作区配置文件中引用

- **`workspace.toml`**（工作区默认模板）：

```toml
template = "plugin:my-template/sample"
editorial-template = "plugin:my-template/my-editorial"

[template-options."plugin:my-template/sample"]
accent = "#0B6989"
show-badge = true
```

- **`contests/<id>/contest.toml`**（单场比赛覆写试题册或题解册模板）：

```toml
template = "plugin:my-template/sample"
editorial-template = "plugin:my-template/my-editorial"
```

- **`trds/<id>/trd.toml`**（团队参考手册模板）：

```toml
template = "plugin:my-template/my-trd"
```

- **CLI 临时覆写**：

```bash
xcpc -w /path/to/workspace build contest regional-2026 --template plugin:my-template/sample
xcpc -w /path/to/workspace build contest regional-2026 --editorial --template plugin:my-template/my-editorial
```

### 4.2 弹出到工作区本地修改（`xcpc template eject`）

若用户希望在某个工作区内基于插件模板做二次修改，可将其弹出到工作区 `templates/`：单文件插件写入 `templates/<target>.typ`，包含子模块或静态资源的多文件插件会将完整插件包复制到 `templates/<target>/` 并生成入口包装文件 `templates/<target>.typ`（通过 `#import "<target>/<entry>": *` 转发）。

```bash
xcpc -w /path/to/workspace template eject plugin:my-template/sample custom-sample
```

### 4.3 冻结快照自包含归档

当用户冻结比赛或 TRD 时，Rust Core 会自动将所用插件模板及其资源、字体完整归档至快照目录：

- 比赛试题册模板：`contests/<id>/snapshot/template/` 与 `contests/<id>/snapshot/template.toml`
- 比赛题解册模板：`contests/<id>/snapshot/editorial-template/` 与 `contests/<id>/snapshot/editorial-template.toml`
- TRD 模板：`trds/<id>/snapshot/template/` 与 `trds/<id>/snapshot/template.toml`

因此即便后续卸载、升级或禁用原模板插件，已冻结的比赛与 TRD 依然可以离线、确定性地复现完全一致的 PDF。

---

## 5. 本地联调、校验打包与常见错误

在打包分发前，可通过 CLI 完成本地校验、符号链接联调与构建验证，并对照下表排查常见编译和体积错误。

### 5.1 本地校验、链接与构建验证

```bash
# 1. 静态校验清单、大小上限、字体目录，并实际编译检查每个 .typ 导出 #let render(doc)
xcpc plugin check ./my-template

# 2. 注册开发符号链接（纯 template 插件无需 trust；修改 .typ 后重编译即时生效）
xcpc plugin link ./my-template

# 3. 针对真实工作区构建预览或 PDF
xcpc -w /path/to/workspace build problem a-plus-b --template plugin:my-template/sample

# 4. 打包为可分发的 .zip（自动收录模板、配套资源与 font_dirs，忽略隐藏目录与构建产物）
xcpc plugin pack ./my-template
```

### 5.2 常见错误排查

| 错误码 / 现象 | 原因与解决方法 |
| :--- | :--- |
| `TEMPLATE_COMPILE_ERROR`：`must export #let render(doc) = ...` | 入口 `.typ` 未导出可调用的 `render` 函数，或存在 Typst 语法/导入错误。 |
| `templates[].entry must end with '.typ'` | `[[templates]]` 的 `entry` 路径必须以 `.typ` 结尾且为插件内相对路径。 |
| `font file ... exceeds 25 MiB limit` | 单个 `.ttf` / `.otf` / `.ttc` 字体文件超过 25 MiB；请做字体子集化或拆分为独立单字重文件。 |
| `unpacked size ... exceeds 64 MiB limit` | 插件目录解压后总大小超过 64 MiB；请精简大图或冗余字体文件。 |
| `symlink not permitted` / `AccessDenied` | 插件目录或 `font_dirs` 内存在符号链接，或模板尝试访问 `/plugins/<id>/` 之外的文件。 |
| 字体未生效 | 检查 `manifest.toml` 是否已声明 `font_dirs = ["fonts"]`，且字体文件扩展名为 `.ttf` / `.otf` / `.ttc`。 |
