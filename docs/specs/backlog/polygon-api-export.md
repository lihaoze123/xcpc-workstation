# 通过 Polygon API 导出与推送至 Codeforces Polygon

> **状态**：设计已对齐（暂不排期）
> **范围**：通过 Codeforces Polygon API 将本地题目包单向推送至 Polygon（支持首次建题与绑定后反复更新），而非导出离线 Polygon ZIP 包。

---

## 1. 背景与定位

XCPC Workstation 已有两类 Polygon / OJ 互通能力：

- **Polygon ZIP 导入**：将 Polygon Standard Package 导入本地工作区（`xcpc-packages`）。
- **DOMjudge / Hydro 导出**：将已验证的本地题目包导出为离线评测 ZIP 包。

当出题人需要在本地完成题目编写与验证后，再推送到 Codeforces Polygon 进行在线托管、团队审题或生成 Polygon 包时，手动在网页端逐项上传题面、生成器、标程和测试点非常繁琐。本规格定义基于 **Polygon API** 的原生单向推送能力（对标 `polyman` 的远端推送体验，但严格遵循本项目的本地优先原则）。

### 核心定位与非目标

- **单向推送 + 绑定复推**：本地工作区始终是**单一事实源（SSOT）**。首次推送在 Polygon 创建新题并记录绑定关系；后续可反复将本地修改增量/覆盖推送到同一道 Polygon 题目。
- **不导出离线 Polygon ZIP**：本能力直接调用 Polygon HTTP API，不生成 Polygon 导入用压缩包。
- **不做双向同步与远端合并**：不从 Polygon API 拉取变更并与本地 `.md` 合并（避免 Polygon LaTeX ↔ Markdown 有损往返与三方冲突；从 Polygon 获取题目已有 ZIP 导入路径）。
- **不自动创建或关联 Polygon 比赛**：Polygon API 仅提供比赛只读接口，不支持建赛或向比赛加题；整场推送按比赛题序逐题推送，并在结果中汇总各题 Polygon 链接与 ID，由用户在网页端完成组赛。
- **不删除远端多余资产**：Polygon API 缺乏部分资产的删除接口；复推采用覆盖/增量更新策略，若远端存在本地已删除的旧文件或标程，仅在结果中给出提示，不自动清理。

---

## 2. 架构落点与模块划分

能力**内置进 Core（`crates/xcpc-packages`）**，不作为外部插件实现，原因如下：

1. **直接访问完整题目包模型**：需读取 `xcpc-domain`、`xcpc-storage` 与 `xcpc-judge` 的全部内部资产（`generators/`、`solutions/`、`checker`/`validator`/`interactor`、`tests/`、`assets/`、`[[test]]`/`[[subtask]]` 与验题状态），避免向 `xcpc-plugin` 暴露庞大的专用宿主 ABI。
2. **复用题面解析管线**：基于 `pulldown-cmark` 与 `xcpc-convert` 既有的章节识别规则实现受限的 Markdown → Polygon TeX 映射，保证与本地排版语义一致，不手写解析器。
3. **原生网络与进度反馈**：直接复用 workspace 已引入的 `ureq`、`keyring` 与流式进度回调，支持 SHA-512 签名、multipart 二进制上传、限流重试与实时进度展示。

建议模块布局（`crates/xcpc-packages/src/`）：

- `polygon_api/client.rs`：Polygon API HTTP 客户端、SHA-512 `apiSig` 签名（`<rand6> + sha512(...)`）、multipart 上传、限流节流（约 5 req/s）与指数退避重试。
- `polygon_api/auth.rs`：凭证读取与保存（系统 `keyring` + 环境变量 `POLYGON_API_KEY` / `POLYGON_API_SECRET` 覆盖）。
- `polygon_api/tex.rs`：基于 `pulldown-cmark` AST 的受限 Markdown → Polygon TeX 转换器。
- `polygon_api/push.rs`：本地题目包 → 远端变更计划（`PushPlan`，供 `--dry-run` 与实际执行共用）、远端比对跳过未变更项、单题/整场逐题编排与结果汇总。

---

## 3. 绑定信息与凭证管理

### 3.1 题目绑定（`problem.toml`）

在 `problem.toml` 中新增独立可选段 `[polygon]`（不混入用于训练看板与外部 OJ 同步的 `[[source]]`），随 Git 仓库在命题组内共享：

```toml
[polygon]
id = 123456                # Polygon problemId（首次建题后自动原子写回，或由用户手动填写以绑定已有题目）
name = "two-sum"           # 可选：Polygon 短名（首次 create 时默认取题目 slug，必要时自动规范化）
```

- 保持 `problem.toml` 未知字段透传约定；写回 `[polygon]` 走 Core 原子写入，受 `--read-only` 限制。
- 若命令行显式指定 `--problem-id <id>`，优先推送至指定 ID（可选确认后写回 `[polygon].id`）。

### 3.2 凭证存储

- **默认存储**：系统原生钥匙串（`keyring`，服务名沿用应用标识 `dev.xcpc.workstation`，独立 key 存储 `polygon_api_key` 与 `polygon_api_secret`）。
- **无头/CI 覆盖**：当环境变量 `POLYGON_API_KEY` 与 `POLYGON_API_SECRET` 同时非空时，优先使用环境变量，不读取钥匙串。
- **严禁落盘明文**：凭证绝不写入工作区目录、`problem.toml` 或日志/诊断输出。

---

## 4. 本地资产 → Polygon API 映射规范

### 4.1 建题与基础元数据

| 本地字段 | Polygon API | 映射规则 |
| :--- | :--- | :--- |
| 无 `[polygon].id` | `problem.create` | 使用 `name`（默认 slug 规范化）创建空题，获取 `problemId` 并写回 `[polygon].id` |
| `limits.time` / `limits.memory` / `limits.input` / `limits.output` / `interactor.cpp` | `problem.updateInfo` | `timeLimit`（ms）、`memoryLimit`（MB）、`inputFile`（空 → `stdin`）、`outputFile`（空 → `stdout`）、`interactive`（存在 `interactor.cpp` 时为 `true`） |
| `[package].runs >= 2` | — | 实现前核实 Polygon API 是否支持设置 `runCount`；若 API 不支持则输出明确 warning 提示在网页端手动设置 |

### 4.2 题面、配图与题解

- **默认推送题面**，同时提供 `--no-statement` 选项完全跳过题面与题解推送。
- **双语映射**：
  - `statement.zh.md` → `lang = "chinese"`
  - `statement.en.md` → `lang = "english"`
  - 仅存在单语 `statement.md` 时，按工作区/比赛语言或正文语种映射为对应 `lang`（支持命令行 `--lang` 显式覆盖）。
- **章节映射**（复用 `xcpc-convert` 章节识别，提交至 `problem.saveStatement`）：
  - 题名 `problem.toml` `title`（单行校验，拒绝换行符）→ `name`
  - 正文描述 → `legend`
  - 输入 / Input → `input`
  - 输出 / Output → `output`
  - 交互 / Interaction → `interaction`
  - 评分 / Scoring → `scoring`
  - 提示 / 样例解释 / Note / Explanation → `notes`
  - `editorial.md` → `tutorial`
- **受限 Markdown → Polygon TeX 转换**（基于 `pulldown-cmark` AST）：
  - 数学公式 `$...$` / `$$...$$` 原样透传。
  - 粗体 / 斜体 / 行内代码 / 列表 / 引用 / 基础表格映射为 Polygon `olymp.sty` 标准 TeX 语法（`\bf` / `\it` / `\t{...}` / `itemize` / `enumerate` 等）。
  - 配图 `![](./assets/foo.png){width=60%}` 通过 `problem.saveStatementResource`（multipart）上传资源文件，并在 TeX 中生成对应 `\includegraphics`；若存在同名资源且内容未变则跳过上传。
  - 遇到无法无损转换的语法（如 ```` ```typst ```` 原始块或复杂嵌套结构），输出结构化 `warning` 并降级为安全纯文本/占位注释，不静默丢弃内容。

### 4.3 检查器、校验器、交互器与标程

| 本地资产 | Polygon API | 映射规则 |
| :--- | :--- | :--- |
| `[package].checker` 为内置标准名（`wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno`） | `problem.setChecker` | 直接绑定 Polygon 内置名（如 `std::wcmp.cpp`） |
| 自定义 `checker.cpp` | `problem.saveFile(type=source)` + `problem.setChecker` | 上传源码并设为 checker |
| `validator.cpp` | `problem.saveFile(type=source)` + `problem.setValidator` | 上传源码并设为 validator |
| `interactor.cpp` | `problem.saveFile(type=source)` + `problem.setInteractor` | 上传源码并设为 interactor |
| `solutions/*` | `problem.saveSolution` | `main = true` → `MA`；其余按 `expect` 映射至 `OK` / `WA` / `TL` / `ML` / `RE` / `RJ`（`any` 映射为 `OK` 或附 warning）；按扩展名映射 `sourceType` |

### 4.4 测试数据与子任务（仅原生映射）

**不上传 `build/problems/<slug>/tests/` 下的预生成静态测试数据**，严格保持与 Polygon 原生测试模型一致：

1. **样例（`samples/*.in`）**：按序调用 `problem.saveTest`，设置 `testUseInStatements = true`（若样例包含说明性定制展示则按需填充）。
2. **手工测试点（`[[test]].file`）**：读取工作区内相对路径文件，按顺序编号调用 `problem.saveTest`。
3. **生成器测试点（`[[test]].gen` + `args` + `repeat`）**：
   - 将 `generators/<name>.cpp` 通过 `problem.saveFile(type=source)` 上传。
   - 按 `[[test]]` 声明顺序将 `repeat` 与 `{i}` 占位符展开为 Polygon 生成脚本行（如 `gen_tree --n 100000 > 5`），合并后通过 `problem.saveScript` 整体写入 `testset = "tests"`。
   - 若生成器非 Polygon 支持的语言或依赖未随包上传的本地头文件，在构建 `PushPlan` 阶段给出明确 warning。
4. **OI 子任务（`[[subtask]]`）**：
   - 存在 `[[subtask]]` 时，调用 `problem.enableGroups` 与 `problem.enablePoints`，再通过 `problem.saveTestGroup` 配置分组依赖（`dependencies`）与计分策略（`Min` → `COMPLETE_GROUP`、`Sum` → `EACH_TEST`），并在对应测试点写入 `testGroup` / `testPoints`。

---

## 5. 安全边界、门禁与推送流程

### 5.1 Working Copy 优先

- **默认不自动提交**：推送仅写入当前账号在 Polygon 上的 **Working Copy**，结束后输出题目链接与变更摘要，由用户在 Polygon 网页端复核差异后再手动点击 Commit。
- **可选自动提交**：提供显式 `--commit`（及可选 `--commit-message`）选项，在全部步骤成功后调用 `problem.commitChanges`；不默认触发 `problem.buildPackage`（耗时较长且更适合在网页端确认后触发）。

### 5.2 本地验题门禁

- 推送前检查 `xcpc-judge` 的最新验题状态：
  - 若本地尚未通过严格验题或报告已过期，**输出结构化 warning，但不强阻断推送**（便于出题开发期反复同步到 Polygon 调试）。

### 5.3 `--dry-run` 与增量比对

- 推送执行分为两阶段：
  1. **拉取远端快照 & 生成 `PushPlan`**：若已绑定 `problemId`，先只读查询 `problem.info`、`problem.files`、`problem.solutions`、`problem.script`、`problem.tests` 与 `problem.statements`，对比内容差异，生成逐项动作清单（`create` / `update` / `skip_unchanged` / `remote_only_warning`）。
  2. **执行写入**：`--dry-run` 时仅输出计划不发写请求；正式执行时跳过内容未变更的项，逐项上报进度。
- **错误处理**：任一 API 返回 `status: "FAILED"` 时立即中止当前题目推送并返回带步骤上下文与 Polygon `comment` 的结构化错误；由于变更停留在 Working Copy，用户在网页端可随时执行 Discard 恢复。

---

## 6. 交互入口设计（CLI / GUI / MCP）

### 6.1 CLI

- **凭证管理**：
  - `xcpc polygon auth login`（交互式输入或从 stdin 读取 API Key / Secret 写入系统 `keyring`，并调用只读接口校验连通性）
  - `xcpc polygon auth status`（显示当前凭证来源与校验状态，不回显密钥）
  - `xcpc polygon auth logout`（从 `keyring` 移除凭证）
- **导出推送**：
  - `xcpc export polygon <problem|contest> <id> [--problem-id <pid>] [--dry-run] [--no-statement] [--commit] [--commit-message <msg>] [--json]`
  - 整场模式（`contest <id>`）按比赛题序逐题推送，汇总每题的 `slug`、`problemId`、状态、warning 与 Polygon 链接，并在末尾明确提示「Polygon API 不支持自动组赛，请在网页端手动关联题目」。

### 6.2 GUI 轻量入口

遵循 [design-system.md](../../design-system.md) 的克制原则，不单开一级导航页，融入现有工作流：

- **出版工作室导出分体按钮（`▾` 菜单）** 与 **`Cmd+K` 命令面板**：在 DOMjudge / Hydro 导出项旁追加「推送至 Polygon」。
- **推送确认弹窗**：
  - 首次未配置凭证时，就地引导录入 API Key / Secret 并存入系统 `keyring`。
  - 展示 `--dry-run` 预检摘要（目标新建或已有 `problemId`、待更新资产计数、warning 列表），提供「跳过题面」与「完成后自动提交」两个可选开关（默认均关闭）。
  - 执行中展示逐项进度；完成后给出明确反馈与可一键打开的 Polygon 题目链接（整场推送以列表展示各题结果）。

### 6.3 MCP 安全边界

- **首期不向 MCP 开放 Polygon 推送写操作**：避免 Agent 在未经用户逐次确认的情况下携带私密 API 凭证向外部在线平台发起写请求。后续若需开放，仅限只读预览（`dry-run`）或引入显式人工确认门禁。

---

## 7. 已知限制与待验证项

1. **Polygon API 限流与超时**：需在实机测试中确认连续写入时的最佳请求间隔与大文件（如复杂配图或手工测试点）的超时阈值。
2. **多轮通信题（`runs >= 2`）**：实现前需通过真实账号验证 `problem.updateInfo` 对 `runCount` 参数的支持情况。
3. **非 C++ 源码的 `sourceType` 映射**：Polygon 的 `sourceType` 字符串随后端编译器版本演进（如 `cpp.gcc14-64-msys2-g++23`），需维护一张可覆盖的默认映射表并允许在遇到未知后缀时清晰报错。
4. **题面 TeX 兼容性**：`pulldown-cmark` 到 `olymp.sty` 的映射需用仓库现有基准题面（中英双语、表格、代码、配图、公式）在真实 Polygon 实例上做一次端到端编译验证。
