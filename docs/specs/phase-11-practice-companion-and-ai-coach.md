# Phase 11：CPH 级做题伴侣、独立选手 CLI 与 AI 训练搭子

> 2026-12-06 Swarm 全维审计 + `/grill-me` 对齐定稿。
> 目标：切入选手每天做 10+ 次的高频 Coding Loop，在不自研重型 C++ IDE 的前提下，复用 `xcpc-judge`、`xcpc bundle` 与 NSH 多窗口能力，打造对标并超越 Competitive Programming Helper（CPH）的桌面常驻做题伴侣，并同步打通独立选手 CLI 与 AI 训练搭子 MCP 闭环。

---

## 1. 设计理念与核心边界

- **为什么做**：Phase 4–10.5 打通了「赛前看赛程 / 看榜」和「赛后同步 / 补题 / 复盘」，但选手 70%–80% 的桌面时间花在「读题 → 抓样例 → 编辑器写代码 / 引板子 → 本地跑样 / 对拍 → 提交 → 复盘」。只有切入这一高频内圈，选手才会在日常刷题时把 XCPC Workstation 常驻在桌面上。
- **不自研 IDE，做外部编辑器的最强伴侣**：代码编写仍交给用户自己的 VS Code / Neovim / CLion；工作站负责接题、建文件与配好编辑器环境（含 `-I snippets`）、样例管理、本地编译运行 / Diff / ASan / 对拍、停表、一键展开板子复制、以及做完后的 AC 核销与复盘沉淀。同时提供一个**极轻代码区**，照顾「在外部写完复制进来跑样例 / 展开板子」的场景。
- **工作区单一事实源（Git 友好）**：解题源码与样例全部落在当前工作区的 `practice/` 下，与 `notes/`、`snippets/`、`training/` 一起纳入个人长期刷题 Git 仓库；编译二进制与运行临时文件继续走 `~/.cache/xcpc/` 或 `.gitignore` 下的 `build/`，绝不污染工作区 Git。

---

## 2. 工作区存储布局（`practice/`）

每道通过做题伴侣接手或本地创建的题目占一个目录：`practice/<platform>/<id>/`（如 `practice/codeforces/1999A/`、`practice/board/<contest_id>-F/`、`practice/custom/<slug>/`）：

```text
practice/
└── codeforces/
    └── 1999A/
        ├── meta.toml         # 题名、来源 URL、时限/内存限、checker、语言、关联的做题键与累计停表耗时
        ├── main.cpp          # 主解题代码（按用户个人模板生成）
        ├── samples/          # 样例与自定义测试点（01.in / 01.ans ...）
        └── stress/           # 可选：对拍用的 brute.cpp / gen.cpp（按需创建）
```

- **外部编辑器环境自动配置**：
  - 在工作区根目录或 `practice/` 维护一份与当前工具链同步的 `compile_flags.txt`（及可选 `.vscode/c_cpp_properties.json` / `.vscode/launch.json`），自动注入 `-I <workspace>/snippets` 与当前 C++ 标准，确保外部编辑器直接识别 `#include "<slug>/code.hpp"` 并支持一键单步调试，无需选手手工配路径。
- **与 `training/logs.jsonl` / `notes/` 联动**：
  - `meta.toml` 记录 `problem_key`（如 `codeforces:1999A` 或 `board:<cid>/F`），与「训练 → 做题」天然同一身份；
  - 停表累计耗时（`elapsed_seconds`）记录在 `meta.toml`，做完标 AC / 写复盘时自动带入笔记上下文，不污染 `problem.toml`。

---

## 3. CPH 级做题伴侣（Core + 桌面双形态）

### 3.1 Competitive Companion 接收器
- **可选开启的本地 HTTP 监听**：在「设置 → 工具链 / 做题」提供开关（支持常用端口如 `10043` / `27121`，仅绑定 `127.0.0.1`，默认端口可配置），兼容 Competitive Companion 浏览器扩展 JSON 协议。
- **单题与整场批量接收**：
  - 单题：自动按 `parseProblemUrl` 识别 `(platform, id)`，在 `practice/<platform>/<id>/` 落盘 `meta.toml`、`samples/*.in/.ans` 与由个人代码模板生成的 `main.cpp`（已有文件绝不覆盖），并在「训练 → 做题」中标记为进行中条目；
  - 整场（如 CF/AT 正式赛一键解析全部题）：自动按 `group` 归入对应比赛组或临时场次，批量落盘所有题目目录；
  - 可配置接收后自动动作：「仅通知 / 切到做题工作台 / 自动在外部编辑器打开 `main.cpp`」。

### 3.2 本地编译、跑样例、ASan 与对拍（复用 `xcpc-judge`）
- 全部下沉至 `crates/xcpc-judge` 通用运行核（与出题侧共享编译器探测、三级内容哈希缓存、`rlimit` / Job Object 进程监控与 `testlib` 标准 checker）：
  - **一键 / 保存自动跑样例**：监听 `main.cpp` 文件保存（`notify` 防抖）或点击「运行」，自动附带 `-I <workspace>/snippets` 编译并并发跑全量 `samples/`，逐点展示状态（`AC / WA / TLE / MLE / RE / CE`）、CPU 耗时、峰值内存与清晰行级 Diff；
  - **测试点编辑**：支持在工作台内直接新增、编辑、删除自定义样例与期望输出，支持快速切换标准 checker（默认 `wcmp`，可选 `rcmp6` / `ncmp` / `lcmp` / `yesno`）；
  - **一键 ASan / UBSan 体检**：复用 `compile_cached_sanitized`，一键定位数组越界、未初始化、有符号溢出等隐蔽 UB；
  - **轻量三文件对拍**：支持在当前题目一键生成/打开 `stress/brute.cpp` 与 `stress/gen.cpp`，一键开跑递增种子对拍，抓到反例后一键「加入样例」落盘为 `samples/NN.in` + `NN.ans`；
  - **一键展开板子复制**：复用 `xcpc bundle`，一键将 `main.cpp` 中的算法库 `#include` 拓扑内联并复制到剪贴板，随时贴去 OJ 提交。

### 3.3 停表与赛后/题后复盘闭环
- **内置停表**：进入题目时可手动开始/暂停/重置（支持配置「打开题目自动开始计时」），离开不丢失当前计时；
- **轻量代码区**：折叠/切换式的极轻代码框，支持把外部编辑器写好的代码粘贴进来直接跑样例或展开板子（不做补全/LSP/调试器）；
- **做完闭环**：题目通过后一键点「标为已过 / 已补」（或等待 OJ 同步自动核销），在原位提供轻量「记一笔复盘」入口，默认挂载 `problems:<key>` 关联并可带入本次停表耗时与卡点标签。

### 3.4 双形态桌面载体
1. **主窗口融合态（做题工作台）**：位于「训练 → 做题」中，点击任意题目行旁的「打开工作台」（或 Companion 接题触发）进入覆盖视图，左上 `←` 返回补题列表；
2. **窄侧条小窗（独立多窗口）**：复用 Phase 6B 已验证的 NSH 0.7 多窗口能力，工作台顶栏提供「弹出小窗」按钮，拆出一个约 `340–420px` 宽的窄侧条独立窗口（支持可选置顶），贴在 VS Code / Neovim 旁边常驻展示：题名 + 停表 + 样例结果列表 + 运行 / ASan / 复制展开版 / 外部打开 / 标为已过按钮，与主窗口共享同一后端状态。

---

## 4. 独立选手 CLI（`xcpc run` & `xcpc stress`）

从 `crates/xcpc-judge/src/ops.rs` 抽离不依赖 `problem.toml` 的通用编译运行与对拍核，让习惯终端 + Neovim / VS Code Task 的选手脱离 GUI 也能享受同一套引擎：

- **`xcpc run <sol.cpp>`**：
  - 参数：`[--samples <dir> | --problem <slug>] [--checker wcmp|rcmp6|...] [--tl <ms>] [--ml <mb>] [--sanitize] [-I <dir>] [--bundle --copy] [--json]`；
  - 在工作区内运行时默认自动附带 `-I <workspace>/snippets`，直接复用 `~/.cache/xcpc/` 编译缓存。
- **`xcpc stress <sol.cpp> <brute.cpp> <gen.cpp>`**：
  - 参数：`[--args "..."] [--checker wcmp|...] [--max-iter N] [--timeout <sec>] [--sanitize] [-I <dir>] [--save-hack <path>] [--json]`；
  - 递增种子并发/串行对拍，发现反例即刻打印输入/双方输出/Diff 并按需保存反例文件。
- **工作区初始化辅助**：`xcpc practice open <url-or-key>` / `xcpc practice env`（生成或刷新 `compile_flags.txt` 与 `.vscode/` 配置）。

---

## 5. 选手侧 AI / MCP 闭环（「AI 训练搭子」）

补齐选手侧 MCP 工具与官方 Skill，使 AI Agent 能够像协助出题一样完整协助选手日常训练、VP 复盘与本地 Debug：

### 5.1 新增 / 补齐的 MCP 工具（遵守 `--read-only` 与工作区路径沙箱）
| 工具名 | 读写 | 职责与底层复用 |
| :--- | :---: | :--- |
| `get_practice_view` | 只读 | 暴露 `practice::practice_view`（进行中 VP、各 VP/正式赛/题单补题组与进度、零散待补队列） |
| `bind_practice` | 写 | 暴露 `bind_contest` / `bind_problem`，协助批量绑定 VP 场次与 OJ 题号 |
| `info_get_vp_detail` | 只读 | 聚合 `VpSession` + `list_vp_runs`（逐次提交时间、WA 次数、卡题间隔）+ `compute_vp_standings`（同时间点全场过题率与奖牌线差距） |
| `list_training_submissions` | 只读 | 对齐 CLI `xcpc training submissions`，查询近期具体提交与未通过轨迹 |
| `list_upcoming_contests` | 只读 | 对齐 CLI `xcpc training contests`，获取近期多平台比赛排期 |
| `add_problem_sheet_item` | 写 | 增量向工作区自定义题单追加题目（避免 `upsert_problem_sheet` 全量覆写风险） |
| `set_domain_skill_status` | 写 | 对齐 CLI `training domain-set`，批量标记领域熟练度 |
| `run_practice_samples` | 只读执行 | 对工作区 `practice/` 下的解题代码跑样例与 ASan 诊断（返回结构化 verdict、耗时与 Diff） |
| `stress_practice` | 只读执行 | 对工作区 `practice/` 下的 `main.cpp` + `brute.cpp` + `gen.cpp` 执行受限轮次对拍并返回反例 |

### 5.2 选手侧 MCP Guide 与官方 Skill
- 在 `crates/xcpc-mcp/src/guides.rs` 新增 `xcpc://guides/training-and-vp`（说明看板、做题队列、VP 复盘、笔记与 `practice/` 本地测样/对拍的组合用法）；
- 仓库内新增 `skills/xcpc-training-coach/`（`SKILL.md` 及配套工作流，同步支持 `xcpc init --with-skills` 安装）：
  - **赛后 VP 复盘**：调用 `info_get_vp_detail` + `get_practice_view` 分析开题顺序、罚时损耗、卡题点与奖牌差，生成结构化复盘写入 `notes/` 并协助绑定 OJ 链接；
  - **短板诊断与周计划**：结合 `get_training_dashboard`、`get_training_progression`、`list_training_submissions`、`list_upcoming_contests` 生成本周训练安排与定制 `training/sheets/*.toml`；
  - **本地 Debug 与对拍**：对工作区 `practice/` 题目调用 `run_practice_samples` / `stress_practice`（含 ASan）协助定位 WA/RE/TLE 反例，赛后将通用技巧沉淀进 `snippets/` 或 `notes/`。

---

## 6. 不做（Phase 11 边界）
- 不自研 C++ IDE（不做 LSP 补全、符号跳转、图形化 GDB 调试器）；
- 不代选手向外部 OJ 自动提交代码（保持一键复制展开版由选手自行提交的安全与合规边界）；
- 不在主仓库硬编码 `QOJ` / `VJudge`（留给 `xcpc-plugins` 插件仓库独立演进）；
- 本阶段不做防剧透「主动挑题器（Practice Picker）」与多人 Handle VP 自动同步。

---

## 7. 实施分批建议
1. **Batch 1（通用运行核 + 独立 CLI）**：从 `xcpc-judge` 抽离无 `problem.toml` 依赖的运行/对拍核，落地 `xcpc run`、`xcpc stress`、`practice/` 目录读写与 `compile_flags.txt` / `.vscode/` 生成。
2. **Batch 2（Competitive Companion + 做题工作台）**：落地本地 HTTP 接收器、主窗口做题工作台（样例 CRUD、保存自动跑样、Diff、ASan、三文件对拍、停表、轻代码区、一键展开板子复制与复盘入口）。
3. **Batch 3（NSH 窄侧条小窗）**：复用多窗口能力实现「弹出窄侧条小窗」及与主窗口的实时状态同步。
4. **Batch 4（选手侧 MCP + Skill + 文档）**：落地 9 个 MCP 工具、`xcpc://guides/training-and-vp`、`skills/xcpc-training-coach/`，同步更新中英双语 `website/` 文档与本地全量门禁验收。
