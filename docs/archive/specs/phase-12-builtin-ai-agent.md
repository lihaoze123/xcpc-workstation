# Phase 12：内置 AI 助手（极简原子工具核、双协议多服务商与全局伴随面板）

> **状态**：已完成并归档（2026-12-08 随 `v0.12.0-beta.1` 落地；实机 UX 审查修订见 [phase-12-ux-review.md](./phase-12-ux-review.md)）。
> 参考设计：[`pi`（`@earendil-works/pi-coding-agent`）](https://pi.dev) 的极简低上下文工具心智，以及 [`t8y2/dbx`](https://github.com/t8y2/dbx) 与 [`t8y2/motty`](https://github.com/t8y2/motty) 的右侧伴随式 AI 交互面板。

---

## 1. 背景与核心设计原则

XCPC Workstation 已通过 `xcpc mcp`、结构化 `xcpc <subcommand> --json` 与官方 `skills/` 向外部 AI Agent 提供了完整的原子化能力；但在日常出题排版、题目包验题、算法库/TRD 整理、百科查阅与赛后复盘中，不必离开桌面端即可随手唤起的内置 AI 助手往往更加顺手。

Phase 12 围绕以下五条第一原则构建内置 AI 模块：

1. **随时可彻底关闭，零残留、零打扰**：
   - 用户可在「设置 → AI」（或右键顶栏 AI 图标）一键完全关闭内置 AI 助手；
   - 关闭后，顶栏图标、全局快捷键、`Cmd+K` 命令面板词条与右侧面板**全部彻底消失**，Rust 侧不初始化 Agent 状态、不起后台线程、不发任何网络请求，对纯手工用户或偏好使用外部 MCP / CLI（Claude Code、Codex、Cursor、`pi` 等）的用户保持 100% 零干扰。
2. **极简工具集与静态低上下文（`pi` 哲学）**：
   - 不把 40+ 个领域工具的完整 JSON Schema 直接灌入每次模型请求（避免每轮消耗近万 Token 并因动态切换工具集击穿服务商 KV Prompt Cache）；
   - 全程固定 **6 个常驻工具**（`read` / `write` / `edit` / `list` + `load_skill` + `xcpc` 统一网关），基础系统提示词与工具定义稳定控制在 `~1,000 tokens` 量级，领域工作流与参数细则通过 `load_skill` 按需渐进装载。
3. **单一交互面与极低耦合**：
   - 桌面端只做**全局右侧伴随侧栏**这一个交互面，不占左侧 `NavRail` 一级导航槽位，不侵入左侧任何编辑器（不做 Ghost Text 行内补全、不做编辑器内 `Cmd+I` 浮窗、不做侵入式行内 Diff 审批组件）；
   - Agent 与左侧主界面的协作完全通过**磁盘工作区原子读写 + Core 领域操作 + 既有 `notify` 文件监听热刷新**完成。
4. **单一 Rust Core，内外 100% 对称**：
   - 将现有 `xcpc-mcp` 中的工具分发核下沉至共享库 crate，桌面内置 Agent 在进程内直调同一套执行核（直接复用热内存 `Engine`、`FontStore`、`WorkspaceIndex`、`oj_sync.db`、`wiki_index.db`、`info.db` 与 `xcpc-judge`）；
   - 做题与出题边界**靠选手自觉**：补齐本地做题目录编译跑样例与对拍原子动作，内置 Agent 与外部 `xcpc mcp` 完全对称共享同一套工具能力。
5. **双协议兼容与个人数据隔离**：
   - 聚焦 **OpenAI Chat Completions** 与 **OpenAI Responses API** 两条标准协议，客户端本地无状态维护完整对话历史以兼容各类中转网关与中途切换模型；
   - 服务商配置、系统钥匙串 API Key 与会话 JSONL 全部存放在用户全局 `<dataDir>/` 下，绝不污染工作区 Git。

---

## 2. Core 架构与 Workspace 划分（`crates/xcpc-agent`）

遵守 `AGENTS.md`「业务逻辑只写在 `crates/`，`apps/desktop` 与 `xcpc-mcp` 只是外壳」的铁律，新增库 crate **`crates/xcpc-agent`**：

```mermaid
flowchart TD
    subgraph Entry["接入层（薄外壳）"]
        Desktop["apps/desktop: 右侧 AI 面板 & 设置页"]
        MCP["crates/xcpc-mcp: stdio MCP Server"]
    end

    subgraph AgentCrate["crates/xcpc-agent"]
        Loop["Agent Runner (feature = client): 异步工具循环 / 步数护栏 / 0ms 取消"]
        Proto["Wire Protocols (feature = client): Chat Completions & Responses API (tokio + reqwest SSE)"]
        Prim["6 常驻工具: read / write / edit / list / load_skill / xcpc"]
        Skills["Skills & Guides Loader: 内置 + <dataDir>/skills + 工作区 skills"]
        Sess["Session & Config Store: ai.toml + keyring + JSONL 会话 + /compact"]
        Registry["Shared XCPC Tool Dispatcher (原 xcpc-mcp 同步工具核下沉)"]
    end

    subgraph Core["既有 Rust Core"]
        App["xcpc-app / storage / domain / convert / engine / lint / judge / packages / plugin / sync / info"]
    end

    Desktop <--> Loop
    Desktop <--> Sess
    Loop --> Proto
    Loop --> Prim
    Prim --> Skills
    Prim --> Registry
    MCP --> Registry
    Registry --> Core
```

- **工具核下沉与复用**：将原位于二进制 crate `crates/xcpc-mcp/src/{mcp.rs, info_mcp.rs, notes_mcp.rs, trd_mcp.rs, guides.rs}` 的领域工具 Schema 定义与执行逻辑下沉至共享层（`xcpc-agent`），`xcpc mcp` 退化为纯粹的 stdio JSON-RPC 2.0 协议外壳。
- **补齐做题运行/对拍原子动作（内外对称）**：基于 Phase 11B 抽离的 `xcpc-judge` 通用纯 C++ 运行核，在共享工具核中新增 `run_practice`（编译并跑 `practice/` 题目样例，返回逐点判定、耗时、内存与分离的 `stderr`）与 `stress_practice`（有界对拍并返回反例摘要，支持取消令牌终止子进程），同时向内置 Agent 的 `xcpc` 网关与外部 `xcpc mcp` 开放（修订 Phase 11 §7 原「不在 MCP 暴露本地跑样/对拍」的限制）。
- **不引入重型第三方 LLM/Agent SDK，采用 `tokio` + `reqwest` 自建薄流式层（对齐 `t8y2/dbx`）**：
  - 不引入 `async-openai` / `rig-core` / `genai`（避免强类型反序列化被第三方中转网关非标字段击穿或被高层框架劫持循环状态）；
  - 复用桌面宿主 `nsh-core` 已有的 `tokio`，引入 `reqwest`（仅开启 `json`、`stream`、`rustls-tls`、`socks`），用 `tokio::select!` 监听流读取与 `Notify` 取消信号，解决推理模型长静默思考期（20–60s 无字节）下同步阻塞 `read()` 无法即时响应「停止」的硬伤；本地同步 Core 工具经 `tokio::task::spawn_blocking` 调用，既有同步 Core 零改造；
  - **Cargo Feature 隔离无头 CLI**：将 `tokio` + `reqwest` 流式客户端置于 `xcpc-agent` 的 `client` feature 下，`xcpc-mcp` / `xcpc` CLI 仅依赖默认无异步网络栈的共享同步工具分发核，保持 CLI 编译速度与体积极致精简。
- **只服务桌面端，不做终端聊天器**：CLI 保持纯粹的原子命令与 `xcpc mcp` 职责，不新增 `xcpc chat` / `xcpc ask` 等终端交互式 TUI。

---

## 3. 极简工具体系、Skills 装载与安全边界

### 3.1 固定的 6 个常驻工具（保 KV Prompt Cache）

无论用户在左侧切换何种空间或工作室，发往模型的 `tools` 数组**全程固定为以下 6 项**，确保多轮对话前缀稳定命中服务商 Prompt Cache：

| 工具名 | 只读（`Ask`）可用 | 职责与护栏 |
| :--- | :---: | :--- |
| `read` | 是 | 读取受控根目录内的文件内容。文本文件支持 `offset`（起始行）与 `limit`（默认最多 `500` 行且单次不超过 `64 KiB`，超长返回剩余行数提示，严防几十 MB 的 `.in/.ans` 测试数据撑爆上下文）；若目标为 `.png/.jpg/.webp` 配图且当前模型支持视觉，按图片内容块回传。 |
| `write` | 否（仅 `Agent`） | 创建或全量覆盖受控根目录内的文件，统一经 `xcpc-storage` 临时文件 + `rename` 原子落盘。 |
| `edit` | 否（仅 `Agent`） | 对已有文本文件执行精确片段替换（`old_text` → `new_text`，要求唯一匹配或明确报错）并原子写回，避免重写长题面或长源码消耗输出 Token。 |
| `list` | 是 | 列举目录结构、按通配符查找文件路径或在文本文件内做轻量关键字行检索（自动跳过 `build/`、`.git/`、二进制大文件与超长单行）。 |
| `load_skill` | 是 | 按名称读取内置/自定义 `SKILL.md`（及其同目录附属参考文档，如 `mistake-taxonomy.md`）、`xcpc://guides/*` 指南，或查询 `xcpc` 网关下指定动作分组的参数 Schema。 |
| `xcpc` | 按动作读写属性 | 统一进程内领域网关 `{ "action": "<tool_name>", "arguments": { ... } }`。直调共享 XCPC 工具分发核（排版编译诊断、`render_page_png` 渲染看图、题库与组卷、题目包构建/对拍、训练看板/VP 复盘、笔记、算法库/TRD、离线百科与资讯查询、做题跑样/对拍）。`Ask` 模式下自动拒绝一切写动作与评测构建写盘动作。 |

- **紧凑目录索引**：System Prompt 中仅附带：① 工作站核心目录约定摘要；② 当前可见的 Skills 名称与一句话简介列表；③ `xcpc` 网关的动作名分组索引（仅名称与极短说明，不展开全部 JSON Schema）。模型需要调用不熟悉的复杂领域动作或遵循出题/复盘规范时，先调 `load_skill` 获取精确指南与参数说明，再调 `xcpc` 执行。
- **不开放任意 `bash`**：跨 Linux / Windows 行为一致，杜绝绕过冻结比赛只读守卫或执行失控系统命令。

### 3.2 Skills 与 `AGENTS.md` 三层发现机制

1. **内置开箱即用**：编译期将仓库 4 套官方 Skills（`xcpc-problem-creator` 含 3 个子 Skill 与参考表、`xcpc-training-review`、`xcpc-trd-curator`、`xcpc-plugin-creator`）及 5 篇 `xcpc://guides/*` 直接内嵌进二进制，用户无需手动运行 `xcpc init --with-skills` 即可使用。
2. **三层同名覆盖优先级（高 → 低）**：
   - **工作区级**：`<workspace>/skills/<name>/SKILL.md` 与 `<workspace>/.agents/skills/<name>/SKILL.md`；
   - **用户全局级**：`<dataDir>/skills/<name>/SKILL.md`；
   - **应用内置级**：二进制内嵌的官方 Skills 与 Guides。
3. **工作区指令自动注入**：若打开了工作区且存在 `<workspace>/AGENTS.md`，在会话 System Prompt 末尾自动附带其内容（设合理字节上限防误放超大文件）；无工作区时不注入。
4. **轻量环境焦点提示（低耦合）**：不向各业务视图做深度状态耦合，仅在请求中附带当前是否有工作区（及工作区根目录逻辑标识 / 外部 `practice` 目录是否启用），用户需要操作具体对象时通过自然语言、相对路径或 `/` 调用对应 Skill。

### 3.3 双档运行模式、硬安全边界与并发/循环护栏

- **`Ask`（只读）与 `Agent`（读写）双档模式**：
  - 位于面板底部输入盒左下角一键切换（对齐 `motty` / `dbx` 交互）；首次默认处于 **`Agent` 模式**，并在全局 `prefs.json` 中记忆用户上次选择的档位；
  - **`Agent` 模式**：默认零确认弹窗直跑（对齐 `pi` 流畅体验），所有允许的文件修改与领域工具直接原子执行并由桌面端 `notify` 实时刷新预览；**不做内置回合级文件回退快照（Checkpoint）**，文件版本控制完全交由用户既有的 Git / `jj` 或编辑器撤销处理；
  - **`Ask` 模式**：仅放行 `read`、`list`、`load_skill` 与共享工具核中标记为 `read_only = true` 的 `xcpc` 动作，任何写文件或有副作用的动作在 Core 层直接拦截并返回明确只读提示。
- **与左侧编辑器的低耦合防抖同步**：
  - 每轮 Agent 回合启动前，宿主先自动触发一次既有统一刷盘注册表（`flushAllBeforeQuit` 机制），将左侧编辑器尚在 `500ms` 防抖窗口内的未落盘草稿先行静默刷盘，避免漏读用户刚输入的文字或触发假冲突；若左侧某文件正处于未决外部冲突状态，则拒绝向该文件写入并提示用户先处理冲突。
- **Core 层不可逾越的硬边界（即使在 `Agent` 模式下也强制生效）**：
  - **路径沙箱**：`read` / `write` / `edit` / `list` 仅允许访问当前工作区根目录与用户在「设置 → 做题」配置的做题根目录（使用 `canonicalize_clean` 防符号链接逃逸与 `..` 穿越）；**严禁写入 `.git/` 目录**；
  - **冻结与归档守卫**：严禁通过 `write` / `edit` 或 `xcpc` 修改 `frozen = true` 或 `archived = true` 的比赛目录（`contests/<id>/` 及其 `snapshot/`）；
  - **高危与外部副作用操作严格排除**：工具网关**绝不暴露**比赛解冻（`unfreeze` 仅限人类在 GUI/CLI 二次确认）、删除题目/比赛、插件安装/信任/卸载（严守 `pending_trust` 人工信任门），以及主动触发外部网络爬虫同步（OJ 提交同步与资讯源网络抓取均只由用户手动触发，AI 仅读取本地已落盘的 `oj_sync.db` 与 `info.db`）。
- **单活跃回合、后台生命周期与中断护栏**：
  - **全局单活跃回合**：同一时间仅允许最多一个 Agent 回合在运行（运行中禁止并发启动另一会话，杜绝多 Agent 同时改写同一工作区文件）；
  - **后台继续与安全中止**：同一工作区内收起右侧面板或切换左侧空间/工作室时，后台 SSE 流与工具循环继续运行（顶栏 `bot` 图标低调指示运行中）；**切换/关闭工作区、关闭 `aiEnabled` 总开关或退出应用时**，立即通过取消令牌安全中止当前回合与后台评测/对拍子进程；
  - **连续步数上限**：单次用户发送后，连续工具调用轮数上限默认 `25` 步；触达上限时自动暂停并在对话流末尾提供「继续执行」按钮，防止模型异常死循环耗尽额度；
  - **随时 0ms 硬中断**：点击输入区「停止」按钮时，通过 `tokio::sync::Notify` + `Arc<AtomicBool>` 取消令牌在 `tokio::select!` 中 0ms 立即 drop 正在等待的 `reqwest` SSE 流（即使处于推理模型长静默思考期也绝不卡死），并同步终止后台运行的编译、评测或对拍子进程。

---

## 4. 多服务商与双协议流式引擎

### 4.1 协议范围、中转容错与无状态历史重放

仅维护两条高标准、覆盖面最广的 HTTP JSON + SSE 流式协议适配器（吸纳 `t8y2/motty` 与 `t8y2/dbx` 实战验证的非标容错与脱敏细节）：

1. **OpenAI Chat Completions（`POST {base_url}/chat/completions`）**：
   - 兼容 OpenAI、DeepSeek（解析流式与非流式 `reasoning_content`）、OpenRouter、SiliconFlow、阿里云百炼、火山方舟、Moonshot、xAI、Gemini OpenAI 兼容层（原样保留并回传 `tool_calls[*].extra_content` thought signature）、本地 Ollama / vLLM / `llama.cpp` 等全部兼容服务商；
   - 流式开启 `stream: true` 与 `stream_options: { include_usage: true }`（若服务商不支持 `stream_options` 返回 400 则自动无感回退不带该字段重试或兼容缺失 usage）。
2. **OpenAI Responses API（`POST {base_url}/responses`）**：
   - 原生支持 `instructions`、结构化 `input` 项（`message`、`function_call`、`function_call_output`、`input_image`）与流式事件（`response.output_text.delta`、`response.reasoning_summary_text.delta`、`response.function_call_arguments.delta`、`response.completed`）；
   - **客户端本地无状态维护历史（`store: false`）**：不依赖服务端 `previous_response_id`，每轮由本地会话完整组装上下文（若推理模型返回 `reasoning` 项的 `encrypted_content` 则原样保存在本地记录中随历史回传）。这样既兼容不支持服务端会话存储的第三方中转网关，又允许用户在同一会话中途无缝切换模型或服务商、回退重发任意历史消息。
3. **传输健壮性与错误脱敏**：
   - 区分连接超时（如 `15s`）与流式分块空闲超时（Stall Timeout，如推理思考期 `180s`）；
   - 对上游/代理网关返回的非 JSON 错误体（如 502/504 整页 HTML）严格截断长度，并在所有错误消息与日志中主动抹除 API Key 与代理凭据字符串。

### 4.2 多模态视觉输入与排版自检闭环

每个配置的模型持有一个布尔属性 `vision`（默认按常见模型名启发式预填，用户可随时在设置页一键开关）：

- **用户附图**：当前模型 `vision = true` 时，输入盒开放选图按钮并支持剪贴板直接粘贴截图/题目草稿图（PNG / JPEG / WebP，单张压缩/限制在合理字节上限内）；
- **Agent 视觉自检（`render_page_png` / `read` 图片）**：
  - 当 Agent 调用 `xcpc(action: "render_page_png", ...)` 检查 Typst 排版效果（公式溢出、表格对齐、插图比例）或 `read` 读取 `assets/*.png` 时：
  - 若当前模型 `vision = true`：Responses API 直接在工具输出/后续输入项中注入 `input_image`；Chat Completions 在 `role: "tool"` 返回结构化元数据摘要后，紧接注入一条包含 `image_url`（`data:image/png;base64,...`）的多模态消息供模型「亲眼看图」，同时在 UI 工具卡片内展示渲染出的页面缩略图；
  - 若当前模型 `vision = false`：不回传图片 Base64（避免报错或灌入无意义乱码），仅向模型返回尺寸/页数文本摘要并提示当前模型未开启视觉能力。

### 4.3 推理思考（Reasoning）配置与解析

- 模型可配置可选的推理档位（`default` 不传参数 / `none` / `low` / `medium` / `high`），面板底部输入盒可在已启用思考的模型上快速切换档位：
  - Responses API 映射为 `reasoning: { effort: "<level>", summary: "auto" }`；
  - Chat Completions 映射为 `reasoning_effort: "<level>"`（`default` 时省略该键，保证普通非推理模型零报错）。
- 流式响应统一归一化为内部 `AgentStreamEvent`（`ThinkingDelta`、`TextDelta`、`ToolCallStart`、`ToolCallArgsDelta`、`ToolExecStart`、`ToolExecFinish`、`Usage`、`TurnComplete`、`Error`）。

---

## 5. 全局配置、代理与会话存储

### 5.1 配置文件（`<dataDir>/ai/ai.toml`）、网络代理与凭据三级托管

- **网络代理支持（HTTP / HTTPS / SOCKS5）**：
  - `reqwest` 开启 `rustls-tls` 与 `socks` 特性，默认自动遵循系统代理环境变量（`HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY` / `NO_PROXY`）；
  - 同时支持在「设置 → AI」（对应 `ai.toml` 顶层可选 `proxy = "http://127.0.0.1:7890"` 或 `socks5://...`）显式覆写代理地址，解决桌面启动器双击启动时读不到终端 Shell 代理变量的问题。
- **API Key 三级安全托管（兼容极简 Linux 桌面与环境变量）**：
  1. 若 `ai.toml` 中该服务商显式配置了 `api_key_env = "DEEPSEEK_API_KEY"`，优先读取对应进程环境变量；
  2. 默认优先存入操作系统钥匙串（`keyring`，键如 `ai-provider:<provider_id>`；本地 Ollama 等免鉴权服务可留空）；
  3. **无钥匙串桌面持久化回退**：在未运行 `gnome-keyring` / `org.freedesktop.secrets` 的极简 Linux 环境（如 Hyprland / Sway / i3 / WSL2）中，绝不只退回易失内存导致重启丢 Key——设置页明确给出非阻断提示，并自动回退持久化至 `<dataDir>/ai/credentials.json`（Unix 强制 `0600` 仅本人读写权限），**绝不写入 `ai.toml`、`prefs.json` 或任何工作区文件**。
- `<dataDir>/ai/ai.toml` 采用 `toml_edit` 保注释局部写回：

```toml
# 内置 AI 助手配置（API Key 托管于系统钥匙串或环境变量，不在此文件落盘）
default_provider = "deepseek"
default_model = "deepseek-chat"
max_tool_steps = 25
# proxy = "http://127.0.0.1:7890"     # 可选：显式 HTTP/HTTPS/SOCKS5 代理，缺省自动遵循系统环境变量

[[providers]]
id = "deepseek"
name = "DeepSeek"
protocol = "chat-completions"        # "chat-completions" | "responses"
base_url = "https://api.deepseek.com/v1"
# 以下高级低频字段不在设置 UI 铺开，用户可直接在此编辑并由 toml_edit 无损保留：
# api_key_env = "DEEPSEEK_API_KEY"
# headers = { "X-Custom" = "..." }
# temperature = 0.2

[[providers.models]]
id = "deepseek-chat"
name = "DeepSeek V3"
vision = false

[[providers.models]]
id = "deepseek-reasoner"
name = "DeepSeek R1"
vision = false
reasoning_effort = "medium"

[[providers]]
id = "openai"
name = "OpenAI"
protocol = "responses"
base_url = "https://api.openai.com/v1"

[[providers.models]]
id = "gpt-5"
name = "GPT-5"
vision = true
reasoning_effort = "medium"
```

### 5.2 会话持久化（`<dataDir>/ai/sessions/`）与上下文管理

- **按工作区分桶、零污染 Git**：
  - 会话文件存放于 `<dataDir>/ai/sessions/<bucket_id>/<session_id>.jsonl`（打开工作区时 `bucket_id` 为规范化工作区路径的短 SHA-256 前缀并在 `index.json` 记录可读路径映射；无工作区时归入 `_global` 桶）；
  - 切换工作区时，右侧面板自动切换到目标工作区最近活跃的会话（无历史则处于干净的新会话待命态）。
- **追加式 JSONL 记录与图像外置**：
  - 每行记录一个不可变事件（会话元数据头、用户消息、助手回复与思考文本、工具调用入参与截断后输出、每轮耗时与 Token 用量、`compact` 摘要检查点）；
  - 用户附带的二进制图片或 `render_page_png` 缩略图按内容哈希存放于同桶 `blobs/<sha256>.png`，避免单行 JSONL 膨胀数 MB。
- **核心会话操作**：
  1. **新建 / 切换 / 删除会话**：首条用户消息发出后立即截取前 `24` 个字符作为本地会话标题（零额外 LLM 请求开销），可在历史列表中切换或删除（删除需 3 秒内再点一次确认）；会话标题只在历史列表中出现，面板头部固定显示「AI 助手」（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D3）；
  2. **编辑早期消息截断重发**：悬停任意历史用户消息点「编辑」，修改后提交即从该点截断后续轮次并重新执行（覆盖大多数改需求重试场景，不做复杂的树状多分支可视化）；
  3. **一键压缩上下文（`/compact`）**：在输入框输入 `/compact`（`/` 菜单中选择），压缩进行中在消息流末尾显示「正在压缩上下文…」，使用当前模型将前序历史提炼为一条结构化摘要检查点写入 JSONL（保留原始历史供向上翻阅，但后续发往 API 的上下文从该摘要检查点起算）。

---

## 6. 桌面端交互与视觉规范

### 6.1 全局彻底关闭开关与单窗口边界（Zero-Interference Guarantee）

- **仅限主窗口挂载**：AI 入口与右侧面板**仅存在于主窗口**；`360pt` 窄侧条做题小窗（`practice_bench`）与独立开发者诊断窗口（`o11y`）完全不挂载任何 AI 图标、面板或快捷键。
- **出厂默认与一键彻底关闭**：用户全局 `prefs.json` 新增 `aiEnabled: boolean`（出厂默认 `true`，面板默认收起，顶栏仅一个安静的 `bot` 图标；用户可随时在「设置 → AI」首行总开关切换，也可在顶栏 AI 图标上**右键 →「关闭内置 AI 助手」**一键关闭）。
- 当 `aiEnabled === false` 时：
  - 主窗口与所有工作室（`StudioView` / `SnippetStudio` / `TrdStudio`）顶栏**不渲染** AI 图标；
  - 全局快捷键 `Cmd+J` **不注册**，`Cmd+K` 命令面板**过滤掉所有 AI 相关动作**；
  - 若关闭瞬间有正在运行的回合则立即取消中止，右侧面板组件彻底卸载，不发起任何后台配置读取或网络请求；
  - 仅保留「设置 → AI」页内的总开关供用户日后重新开启。

### 6.2 全局右侧伴随侧栏布局（对标 `dbx` / `motty`）

- **跨空间与工作室一致伴随**：
  - 在主窗口根布局层（`App.tsx`）将右侧 AI 面板挂载于主内容区（无论是普通 `NavRail + InsetPanel` 空间、无工作区只读浏览壳，还是全屏展开的 `StudioView` / `SnippetStudio` / `TrdStudio`）右侧，展开时以水平分栏并排挤压左侧区域，绝不遮挡左侧编辑器或 PDF 预览；
  - 左边缘支持鼠标拖拽调节宽度（范围 `320pt–560pt`，默认 `380pt`，持久化于 `prefs.json`，拖拽收尾遵循零抖动布局提交）；
  - 顶栏右侧（`TitleBar` `trailing` 槽位）放置安静的 `bot` 图标开关（悬停提示含快捷键 `Cmd+J`），激活态以低调选中底色标识。

```text
┌──────────────────────────────────────────────────────────────────────────────────────────┐
│ ←  ICPC 2026 Regional   A. Two Sum                         [PDF]   [🤖]                  │
├──────────┬────────────────────────┬────────────────────┬─────────────────────────────────┤
│ 封面   1 │ 题面 | 样例 | 题解     │                    │ AI 助手              +  🕒  🗑  ×│
│ A. Two 2 │                        │  olymp-classic A4  ├─────────────────────────────────┤
│ B. Gra 4 │ 给定长度为 $n$ 的数组… │  [实时纸面预览]    │              ┌─────────────────┐│
│          │                        │                    │              │ 帮我检查 A 题版面││
│          │                        │                    │              └─────────────────┘│
│          │                        │                    │ ▸ 思考过程                      │
│          │                        │                    │ ┌─────────────────────────────┐ │
│          │                        │                    │ │ >_ xcpc · compile   ✓  38ms │ │
│          │                        │                    │ │ {"target":"problem","id":…} │ │
│          │                        │                    │ │ ▸ 查看输出  2 页  0 错误    │ │
│          │                        │                    │ └─────────────────────────────┘ │
│          │                        │                    │ 第 2 页公式未溢出版心，建议…    │
│          │                        │                    │                输入 1.2k  输出 186│
│          │                        │                    ├─────────────────────────────────┤
│          │                        │                    │ ┌─────────────────────────────┐ │
│          │                        │                    │ │ 输入问题，/ 调用技能…       │ │
│          │                        │                    │ │ [Agent ▾] [gpt-5 ▾]   📎 ↑ │ │
│          │                        │                    │ └─────────────────────────────┘ │
└──────────┴────────────────────────┴────────────────────┴─────────────────────────────────┘
```

### 6.3 面板内部三段结构与视觉细则

1. **面板顶栏（Header）**：
   - 左侧：固定标题「AI 助手」；高度与左侧主面板顶栏使用同一 token，两条分隔线对齐；
   - 右侧 3 个紧凑纯图标按钮：`plus`（新建会话）、`history`（弹出当前工作区历史会话列表，行尾为相对时间，支持切换与逐条删除）、`x`（收起面板）；不放删除当前会话按钮（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D3）。
2. **对话消息流（在 `docs/design-system.md` §4 登记 AI 对话面板卡片例外）**：
   - **空状态**：未配置任何可用模型时，遵循全站 `38%` 垂直锚点 `EmptyState`，一句说明加「配置模型」实色主按钮直达「设置 → AI」；已配置模型的新会话消息区留白，不放欢迎语与 Skill 胶囊，Skill 只在 `/` 菜单中出现（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D4）；
   - **用户消息气泡**：右对齐圆角气泡（`--bg-selected` 实底 + 主文本色，圆角 `12px`，附图位于气泡上方/内部圆角缩略图）；悬停气泡左侧浮出安静的「编辑重发」与「复制」小图标；
   - **按步排列**：一轮回答按模型的实际步骤排列，步内顺序为「正文 → 过程」，流式与重新打开会话使用同一套归并规则；
   - **过程披露行**（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D1 / D2）：每步的思考与工具调用收成一行「过程」，进行中显示当前动作（如「正在读取 meta.toml」），本轮结束后自动收起为摘要（如「查看了 6 个文件，用时 14 s」）；展开后为逐条工具行：
     - 工具行为无框行（悬停 `--bg-elevated`），用白话动作描述（`get_training_dashboard` →「查看训练总览」，`read …/meta.toml` →「读取 meta.toml」），右侧状态标记（运行中 / 绿色 `✓` / 红色 `✗`；用户停止为中性次级色「已停止」）与耗时（`tabular-nums`，**严禁使用 `·` 或 `|` 拼接**）；
     - 点击工具行展开原始工具名、`MONO` 参数与限高（如 `220pt`）独立滚动输出区，附「复制」（原位确认）；失败行与带 `render_page_png` 缩略图的行默认展开；
     - 思考正文在过程展开区内以弱色显示；
   - **AI 正文与元信息行**：AI 正文**不套外层气泡边框**，直接平铺在面板底上，复用工作站原生 `TextView`（完整支持 Markdown 列表/表格、原生 KaTeX 数学公式、`syntect` 语法高亮代码块及代码顶栏一键复制）；面板内标题层级收敛（h1–h3 最多比正文大一档）；每轮回复的耗时与输入/输出 Token 数（`micro` 弱色、`tabular-nums`）平时隐藏，悬停该轮回答时在末尾淡入（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D6）；复制一律原位确认，不弹 Toast；
   - **流式滚动跟随**：流式输出期间若视口处于底部阈值内则平滑跟随；用户主动向上滚轮阅读时立即解除自动滚底，并在输入盒上方浮出紧凑的「↓ 回到底部」胶囊。
3. **底部组合输入盒（Composer Box）**：
   - `12px` 圆角、`1px --border-subtle`（聚焦时 `ring`）描边容器，内部嵌套控件严格遵循 `inner(outer, padding)` 同心圆角；
   - 支持多行自适应高度（有最大高度上限）、`Enter` 发送、`Shift+Enter` 换行；
   - **轻量 `@` 与 `/` 快捷补全（零视图耦合）**：
     - 输入 `@` 时基于当前工作区/做题目录文件列表弹出极轻的相对文件路径模糊补全（选中后仅在输入框插入相对路径纯文本，不耦合左侧任何业务视图状态）；
     - 输入首字符 `/` 时基于锚点浮出紧凑命令菜单（列出当前可用 Skills + `/compact` 压缩上下文 + `/new` 新建会话）；
   - 底部控制行：
     - 左侧：`[Ask ▾ / Agent ▾]` 模式切换器（首次默认 `Agent` 并记忆上次选择；`Ask` 模式下占位符明确提示当前仅只读问答）、模型下拉选择器 `[模型名 ▾]`（按服务商分组）、以及当模型支持推理档位时的紧凑思考档位选择器（标签写「思考 中」，记住上次选择，是唯一的档位入口（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D5））；`/`、`@` 菜单为锚定在输入盒上沿的浮层（不占布局），支持 `↑↓ / Enter / Tab / Esc`；
     - 右侧：附图按钮（`paperclip`，仅当前模型 `vision = true` 时可点，否则置灰提示）与圆形主色发送按钮（运行中切换为停止按钮）。

### 6.4 「设置 → AI」配置页

在「设置」左侧分类栏新增 **`AI`**（图标 `bot`），延续设置页无卡片平铺区块风格：

1. **总开关区**：首行「启用内置 AI 助手」开关（`Switch`），附一行克制说明（「关闭后隐藏顶栏入口与快捷键，不影响外部 MCP 与 CLI 使用」）。
2. **默认模型、网络代理与运行护栏**：默认模型下拉、可选网络代理地址输入框（占位符提示留空自动遵循系统环境变量，支持 `http://`、`https://`、`socks5://`）、以及「高级设置 → 在编辑器中打开」入口（打开 `ai.toml`，方便高阶用户配置 `api_key_env`、自定义请求头、温度参数、协议与单轮工具步数上限 `max_tool_steps`，默认 `25`）；步数上限与协议不在界面铺开（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D2 / D7）。
3. **服务商列表与预设种子**：
   - 「添加服务商」提供常用预设种子（**OpenAI** `responses`、**DeepSeek** `chat-completions`、**OpenRouter** `chat-completions`、**SiliconFlow** `chat-completions`、**Ollama 本地** `chat-completions` 免 Key、**自定义 OpenAI 兼容接口**），预设仅预填名称、协议与 Base URL，全部可自由修改；
   - 每个服务商平铺配置：`名称`（平时显示为小标题，点击原位编辑）、`Base URL`、`API Key`（掩码输入，失焦静默写入系统 `keyring`，带「测试连接」按钮原位反馈「连接正常，可用 N 个模型」或白话错误原因）；协议由预设决定（自定义接口默认 `chat-completions`），只在 `ai.toml` 中修改；
   - **模型管理（「拉取勾选 + 手动输入」双通路）**：支持点击「获取模型列表」（请求 `GET {base_url}/models` 弹窗勾选导入）与直接手动输入模型 ID 添加；每个模型行仅保留紧凑的 **`支持图片` 开关**与移除按钮（思考档位只在输入盒选择（2026-12-08 UX 审查修订，见 [phase-12-ux-review.md](./phase-12-ux-review.md) §5 D5））。

---

## 7. 明确不做（Phase 12 边界）

按「做减法与最小心智模型」原则，以下内容明确不做、不在界面留占位：

- **不开放任意本机 `bash` / Shell 工具**（所有文件与评测操作统一经受控原语与 `xcpc` 领域网关完成）；
- **不侵入左侧编辑器**（不做代码/题面 Ghost Text 自动补全、不做编辑器内 `Cmd+I` 悬浮改写框、不做编辑器内联 Diff 逐块接受/拒绝视图）；
- **不做通用外部 MCP Client**（不支持在工作站内反向挂载第三方 stdio/SSE MCP Servers）；
- **不开放 `xcpc-plugin` 插件注册自定义 AI Tool**（插件同步的 OJ、百科、资讯与模板数据已由 Core 原生工具直接覆盖）；
- **不做多 Agent 并行编排、子 Agent（Subagent）派发或流程图画布**；
- **不内嵌本地 LLM 推理引擎**（不打包 `llama.cpp` / GGUF 下载器，本地模型统一通过 Ollama / vLLM 等 OpenAI 兼容接口接入）；
- **不做第三方订阅账号 OAuth 登录**（仅支持标准 API Key 与本地免 Key 接口），**不内置原生 Anthropic `/v1/messages` 或 Gemini 私有协议**（聚焦 OpenAI Chat Completions 与 Responses API 两条协议）；
- **不做 CLI 终端交互式聊天 TUI**（`xcpc` CLI 保持无头脚本化与 `xcpc mcp` 定位）；
- **不提供独立浮动 AI 窗口与左侧 `NavRail` 一级空间**（桌面端保持全局右侧并排侧栏单一形态）。

---

## 8. 实施分批与验收计划（12A → 12B → 12C）

每个子阶段独立闭环并通过全量本地门禁（`cargo fmt`、`cargo clippy`、`cargo test`、`nsh check`、`nsh test`）：

1. **Phase 12A（Core `crates/xcpc-agent`：工具核下沉、双协议流式与会话/Skills 引擎）**：
   - 新建 `crates/xcpc-agent`，将 `xcpc-mcp` 全量工具分发核与 `guides` 下沉共享，`xcpc-mcp` 改为调用共享核并确保既有 MCP 集成测试 100% 零回归通过；
   - 补齐 `run_practice` 与 `stress_practice`（支持原子取消令牌终止子进程），内外同步暴露；
   - 实现 6 个常驻工具（含路径沙箱、`.git` 写保护、冻结/归档守卫、64 KiB / 500 行分页读取护栏、`Ask` 只读拦截）、三层 Skills + `AGENTS.md` 装载器；
   - 实现基于 `tokio` + `reqwest`（`client` feature，隔离 `xcpc` CLI）的 Chat Completions 与 Responses API（`store: false`）SSE 流式客户端（含多模态图片注入、`reasoning` 与 `extra_content` 透传、0ms `select!` 中断、代理与报错脱敏）、`ai.toml` + `keyring`/回退凭据读写、JSONL 分桶会话存储（含截断重发与 `/compact` 压缩），配齐离线 Mock SSE 单元测试。
2. **Phase 12B（桌面端「设置 → AI」与全局彻底关闭机制）**：
   - 在 `xcpc-app` 与 `apps/desktop` 建立原生桥接，落地 `aiEnabled` 全局零痕迹总开关（关闭时彻底移除顶栏入口、快捷键与 `Cmd+K` 动作）；
   - 落地「设置 → AI」页（总开关、预设服务商种子、协议切换、系统钥匙串 API Key 读写、连通性探测、`/models` 拉取与手动添加模型、`vision` 与思考档位配置、打开 `ai.toml`）及前端单测。
3. **Phase 12C（全局右侧伴随 Agent 面板、多模态看图闭环与双语文档收口）**：
   - 在 `App.tsx` 与各工作室顶栏接入 `bot` 开关、`Cmd+J` 快捷键与可拖拽调宽右侧并排面板；
   - 对标 `motty` / `dbx` 落地面板顶栏、用户消息气泡（含编辑截断重发）、思考折叠块、透明工具调用卡片（耗时、参数、限高可展开输出、`render_page_png` 缩略图）、原生 `TextView` 回复正文（KaTeX + 代码高亮 + 本轮 Token/耗时统计）与底部组合输入盒（`Ask / Agent` 切换、模型与思考档位选择、粘贴/选图、`/` Skills 与 `/compact` 菜单、发送/停止）；
   - 同步更新 `docs/architecture.md`、`website/docs/` 与 `website/docs-en/` 中英双语用户文档，完成 Linux 浅/深色实机走查与全量门禁验收。
