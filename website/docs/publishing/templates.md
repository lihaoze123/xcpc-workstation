# 模板与主题定制

XCPC Workstation 的所有出版模板都是工作区、比赛或手册目录中可直接编辑的普通 `.typ` 文件，可按需搭配同名伴随目录组成多文件模板包（`<stem>.typ` 入口文件与可选的 `<stem>/` 目录，例如 `templates/<name>/`、`contests/<id>/template/` 与 `trds/<id>/template/`）。内置模板仅作为预设种子，在新建工作区或执行 `xcpc template add` 时释放到 `templates/<name>.typ`，运行期不存在不可修改的硬编码特权模板。

多文件模板包在 `templates/<name>/`、`contests/<id>/template/` 或 `trds/<id>/template/` 中存放子模块与静态资源，入口文件通过相对路径 `#import "<stem>/..."` 引用。执行模板派生（`fork`）或比赛分离为专属模板时，Core 会复制整个伴随目录并自动改写入口文件中的相对导入前缀。`templates/preamble` 为保留名称，不可用作模板包名；伴随目录内不允许存在符号链接或 Windows 重解析点，否则读取与打包会返回 `Error::PathEscape`。

## 三套内置题面模板对比

| 模板 ID | 定位与风格 | 核心版式特征 | 典型模板参数（`#let schema`） |
| :--- | :--- | :--- | :--- |
| **`olymp-classic`** | XCPC / ICPC 经典风格（默认） | 严格对齐 `lihaoze123/polygon-chinese-template`（`olymp.sty` + `ctexart` 12pt）：A4 纵向、左对齐题头与两列限值表、横线页眉与 `Page X of Y` 页脚、双栏样例表（超长样例自动跨页重复表头）、带封面与试题列表页、A4 无装饰题解册。 | `cover`、`logo`、`show-metadata`、`blank-pages`、`body-size`、`margin-x`、`margin-y`、`cjk-body-font`、`cjk-heading-font`；单题 `show-metadata`、`sample-layout`（双栏/宽版）。 |
| **`cnoi-classic`** | CCF CSP-J/S 与 NOI 官方风格 | 2.4cm 页边距、带源程序文件名表/编译选项表/注意事项的官方封面、`【章节】` 标题、中文加粗着重号、带行号蓝色描边样例框、三线表数据范围、`第 N 页 共 M 页` 页脚。 | `cover`、`logo`、`compile-opts`、`show-submit-table`、`show-compile-table`、`notices`、`sample-border-color`、`sample-line-numbers`、`dotted-emphasis`、`blank-pages`；单题 `prob-type`、`source-file`。 |
| **`minimal`** | 极简空白起点模板 | 约 90 行精简源码，保留最小页面、字体与题目循环骨架，便于从零编写学校或组织专属版式。 | `body-size`、`margin`、`show-cover`。 |

!!! note "模板解析优先级与独立题解模板"
    - **题面编译**：
      1. **比赛专属模板**：`contests/<id>/template.typ` 及可选伴随目录 `contests/<id>/template/`（若存在且未通过命令行 `--template` 临时覆盖，直接生效，命名空间为 `local`）。
      2. **配置模板**：依次读取 `contest.toml` 的 `template` → `workspace.toml` 的 `template` → 默认 `"olymp-classic"`。
    - **独立题解模板（`editorial-template`）**：编译题解（`--editorial`）时，引擎优先读取 `contest.toml` 的 `editorial-template`，缺省读取 `workspace.toml` 的 `editorial-template`；只要配置了独立题解模板，就会覆盖比赛专属 `template.typ` 与题面 `template`（例如题面用 `olymp-classic`，题解用插件提供的幻灯片模板）。若两处均未设置，则沿用该比赛生效的题面模板。
    - **目标路径解析**：模板标识符若以 `plugin:<plugin-id>/<template-id>` 开头，则从已启用的 `template` 插件中加载（挂载为 `/plugins/<plugin-id>/<entry>`）；否则解析为工作区内的 `templates/<name>.typ` 及可选伴随目录 `templates/<name>/`。若目标文件缺失或插件未启用，编译直接报错，不会静默回退到隐藏内置版本。

    如需将模板连同专属字体与静态资源打包分发，请参阅 [模板插件开发](../plugins/template-plugins.md)。

## 声明式 `#let schema` 与单入口契约

每个模板文件只需导出 `#let render(doc)` 函数即可完全接管整本 PDF 的封面、页眉页脚、多栏与分节排版；可选导出的 `#let schema` 字典则用于向桌面端属性面板、CLI 与 MCP 声明可配置参数：

```typst
#let schema = (
  name: (zh: "我的校赛模板", en: "My Contest Template"),
  description: "基于 olymp-classic 定制的校赛版式",
  groups: (
    (id: "cover", label: (zh: "封面设置", en: "Cover")),
  ),
  fields: (
    (
      key: "cover",
      label: (zh: "显示封面", en: "Show Cover"),
      type: "enum",
      scope: "book",           // book（整册）或 problem（单题）
      group: "cover",
      default: "auto",
      choices: (
        (value: "auto", label: "自动"),
        (value: "on", label: "开"),
        (value: "off", label: "关"),
      ),
    ),
    (
      key: "logo",
      label: "封面徽标",
      type: "image",
      scope: "book",
      group: "cover",
      default: "",
      when: (cover: "on"),     // 简单等值条件显隐
    ),
  ),
)
```

`schema` 支持 9 种参数类型：`bool`、`enum`、`string`、`lines`、`number`、`length`、`color`、`font`、`image`；面向用户展示的文本既可写纯字符串，也可写 `(zh: "...", en: "...")` 双语字典。

### 三级参数作用域与命名空间隔离

模板参数按**模板名分命名空间**存储（比赛专属 `contests/<id>/template.typ` 使用 `local` 命名空间），切换模板时原参数不会丢失：

1. **工作区默认**：`workspace.toml` 中的 `[template-options.<template>]`
2. **比赛级覆写**：`contest.toml` 中的 `[template-options.<template>]`（`scope: "book"`）
3. **单题级参数**：`problem.toml` 中的 `[template-options.<template>]`，以及 `contest.toml` 中 `[[problem]]` 下的 `[problem.options.<template>]`（`scope: "problem"`）

## `#let render(doc)` 数据结构速查

引擎在编译前自动导入 `/xcpc/defaults.typ`（提供 `section`、`samples`、`subsection`、`runin` 的默认实现，模板导出同名函数即可覆写）与 `templates/preamble.typ`，随后向模板的 `#let render(doc)` 传入结构化字典 `doc`。

### 题面与题解（`kind: "statement"` / `"editorial"`）

| 顶层字段 | Typst 类型 | 说明 |
| :--- | :--- | :--- |
| `name` | `str` | 比赛名称或文档标题。 |
| `location` / `date` / `author` | `str \| none` | 举办地点、日期、命题者信息。 |
| `language` | `str` | `"chinese"` 或 `"english"`。 |
| `book` | `str` | `"statements"`（试题册）或 `"editorial"`（题解册）。 |
| `single` | `bool` | 单题预览/导出时为 `true`，整场比赛或合并导出时为 `false`。 |
| `pdf-title` / `pdf-author` | `str \| none` | 预格式化的 PDF 元数据标题与作者。 |
| `options` | `dictionary` | 合并后的整册级模板参数（`workspace.toml` + `contest.toml`）。 |
| `problems` | `array` | 按序排列的题目字典数组，每项结构如下。 |

`doc.problems` 中每道题目的字段：

| 字段 | Typst 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `str` | 题目目录 slug ID。 |
| `label` | `str \| none` | 比赛题号（如 `"A"`）；单题题面模式下默认为 `"A"`，仅单题题解模式下为 `none`。 |
| `title` | `str` | 生效题目标题（已应用比赛级覆写）。 |
| `author` | `str \| none` | 出题人。 |
| `difficulty` | `int \| none` | 题目难度，`1` 很简单 … `5` 很难。 |
| `tags` | `array<str>` | 算法标签列表。 |
| `sources` | `array<dictionary>` | 外部 OJ 来源数组，每项为 `(platform: str, id: str, url: str \| none)`。 |
| `input` / `output` | `str \| none` | 输入输出文件名（`none` 表示标准输入输出）。 |
| `time-limit` / `memory-limit` | `str \| none` | 按语言格式化后的限值文本（如 `"1 秒"`、`"256 MB"`）。 |
| `samples` | `array<(str, str)>` | 样例 `(输入, 输出)` 二元组数组。 |
| `options` | `dictionary` | 合并后的单题级模板参数（`problem.toml` + `contest.toml` 覆写）。 |
| `meta` | `array<str>` | 预组装的元数据摘要项（作者、标签、外部来源，不含难度分），常用于题解页眉。 |
| `body` | `content` | 转换后的题面或题解正文内容。 |

### 团队参考手册（`kind: "trd"`）

| 顶层字段 | Typst 类型 | 说明 |
| :--- | :--- | :--- |
| `name` | `str` | 手册名称。 |
| `author` / `date` | `str \| none` | 队伍/作者与日期文本。 |
| `language` | `str` | `"chinese"` 或 `"english"`。 |
| `single` | `bool` | 单条算法模板预览时为 `true`，整本手册为 `false`。 |
| `pdf-title` / `pdf-author` | `str \| none` | PDF 元数据标题与作者。 |
| `verify-cmd` | `str` | 赛场命令行哈希校验脚本片段。 |
| `options` | `dictionary` | 合并后的手册级模板参数（`[template-options.<tpl>]`）。 |
| `snippet-titles` | `dictionary` | `slug -> 标题` 映射表，用于渲染依赖关系交叉引用。 |
| `chapters` | `array` | 有序章节数组，每项为 `(title: str, items: array)`。 |

`chapter.items` 中每条算法模板的字段：`slug`（`str`）、`title`（`str`）、`tags`（`array<str>`）、`time-complexity`（`str | none`）、`space-complexity`（`str | none`）、`description`（`str | none`）、`deps`（`array<str>`）、`has-code`（`bool`）、`code-lang`（`str`，`"cpp"`）、`code`（`str`，经注释裁剪与预处理后的源码）、`hash-blocks`（`array<(line: int, hash: str, is-final: bool)>`）、`total-hash`（`str`）、`notes`（`content | none`）。

### 最小自定义模板骨架

将以下约 25 行代码保存为 `templates/my-simple.typ`，即可在工作区中直接选用：

```typst
#import "/xcpc/fonts.typ": cjk-hei, cjk-song
#let with-cjk(latin, cjk) = ((name: latin, covers: "latin-in-cjk"), cjk)

#let render(doc) = {
  let editorial = doc.at("book", default: "statements") == "editorial"
  set document(title: if doc.pdf-title != none { doc.pdf-title } else { doc.name })
  set page(paper: "a4", margin: 2cm, numbering: "1 / 1")
  set text(
    font: with-cjk("Latin Modern Roman 12", cjk-song),
    size: 11pt,
    lang: if doc.language == "english" { "en" } else { "zh" },
  )
  show strong: set text(font: with-cjk("Latin Modern Roman 12", cjk-hei))
  show math.equation: set text(font: "Latin Modern Math")

  for (idx, p) in doc.problems.enumerate() {
    if idx > 0 { pagebreak(weak: true) }
    let lbl = if doc.single { none } else { p.label }
    let heading = if lbl == none { p.title } else { [#lbl. #p.title] }
    if editorial { [#metadata((label: lbl, title: p.title)) <xcpc-tutorial>] }
    else { [#metadata((label: lbl, title: p.title)) <xcpc-problem>] }
    block(sticky: true, below: 0.6em, text(size: 16pt, weight: "bold", heading))
    p.body
  }
}
```

## `templates/preamble.typ` 与离线内置 Typst 包

### 自定义公共宏（`templates/preamble.typ`）

在工作区中创建 `templates/preamble.typ`（保留文件名，不会作为独立比赛模板列出），其中的定义会在所有模板与正文编译前自动注入作用域。适合存放全工作区共享的数学宏、配色常量或常用包导入：

```typst
// templates/preamble.typ
#import "@preview/cetz:0.5.3"
#let mod(m) = $space (op("mod") m)$
```

桌面端会监听 `templates/preamble.typ` 的变更，保存后即时热刷新预览；比赛定稿冻结时也会将其一并固化进 `snapshot/`。

### 离线内置包与 Typst Universe

引擎内置了以下 8 个高频 `@preview` 绘图、标注与演示包的离线镜像，即使在完全断网的赛场或内网环境也能零延迟编译：

- `@preview/cetz:0.5.3`（矢量绘图）
- `@preview/oxifmt:1.0.0`（字符串格式化，`cetz` 依赖）
- `@preview/pinit:0.2.2`（相对定位标注）
- `@preview/mannot:0.4.0`（数学公式高亮与标注）
- `@preview/tiptoe:0.4.0`（箭头样式）
- `@preview/touying:0.8.0`（幻灯片排版，常用于插件化题解模板）
- `@preview/uniwarn:0.1.1`（诊断提示，`touying` 依赖）
- `@preview/meander:0.4.4`（图文绕排，`touying` 依赖）

其他 `@preview` 包会按标准 Typst 路径（`TYPST_PACKAGE_PATH`、`TYPST_PACKAGE_CACHE_PATH`）查找并在联网时按需下载缓存；设置环境变量 `XCPC_OFFLINE=1` 可完全禁止网络下载。

## 使用 `xcpc template` 管理模板

```bash
# 列出工作区已有模板及可安装的预设种子
xcpc template list

# 查看指定模板解析后的 #let schema 字段与默认值
xcpc template schema olymp-classic

# 将内置预设种子释放到 templates/<name>.typ
xcpc template add cnoi-classic
xcpc template add minimal my-school

# 复制现有工作区模板（含同名伴随目录）作为自定义起点，并自动改写相对导入前缀
xcpc template fork olymp-classic icpc-regional-2026

# 将插件模板弹射为工作区可编辑副本（多文件插件写入 templates/<target>/ 与入口包装文件 templates/<target>.typ）
xcpc template eject <plugin-id>/<template-id> [target-name]
```

## 应用外观主题定制（`theme.toml`）

出版模板控制的是 **PDF 版式**，桌面客户端的配色预设、圆角与编辑器字体则由 `<dataDir>/theme.toml` 作为全局基线配置，并支持在工作区 `.xcpc/theme.toml` 中叠加工作区级覆写（随 Git 同步）。

在桌面端 **「设置 → 外观」** 中可一键切换 **9 套内置浅/深双模式配色预设**；切换时会自动原子更新 `<dataDir>/theme.toml` 的顶层 `preset` 字段，并完整保留已有的 `[editor]`、`[radius]`、`[colors.*]` 手动微调项与文件注释。点击下方的 **「自定义配色…」** 可打开并编辑该文件，保存后无需重启即自动生效：

```toml
# <dataDir>/theme.toml（所有字段均可选）
preset = "default"

[colors.light]
primary = "#0B6989"
background = "#FAFAFA"
card = "#FFFFFF"
sidebar = "#E4E4E7"

[colors.dark]
primary = "#0E7FA6"
background = "#09090B"
card = "#111113"
sidebar = "#141417"

[editor]
font_family = "JetBrains Mono"
font_size = 14
line_height = 22

[radius]
base = 8
```

- `preset`：内置配色预设 ID（缺省或未知值回退为 `"default"`），支持 `default`（默认）、`sage-green`（鼠尾草绿）、`baby-blue`（晴空蓝）、`lavender-mist`（薰衣草雾）、`mint-breeze`（薄荷微风）、`rose-blush`（玫瑰绯红）、`sage-meadow`（草甸浅绿）、`indigo-dusk`（靛蓝暮色）、`amber-glow`（琥珀暖光）。
- `[colors.light]` / `[colors.dark]`：在所选 `preset` 之上叠加覆写 22 个语义色彩 Token（十六进制颜色值），包括 `background`、`foreground`、`card`、`muted`、`border`、`primary`、`accent`、`secondary`、`sidebar`、`ring`、`destructive` 等。
- `[editor]`：自定义 `font_family`、`font_size`（11–22）与 `line_height`（16–36）。
- `[radius]`：`base` 控制全局基础圆角半径（0–20）。
