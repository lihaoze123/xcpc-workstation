# Phase 11：选手环境辅助、CPH 级做题伴侣、独立 CLI 与赛后复盘 AI

> 2026-12-06 `/grill-me` 深度对齐定稿（纳入环境体检 / PCH / 编辑器配置生成、可配置目录分组与赛后复盘 AI 边界；不做托管编译器下载与分发，降低维护成本）。
> 目标：覆盖纯 C++ 选手从「一键配好编辑器与预编译头」到「每天做 10+ 次的高频 Coding Loop」，再到「赛后 VP 复盘与训练规划」的完整闭环。

---

## 1. 设计理念与核心边界

- **为什么做**：Phase 4–10.6 打通了「赛前看赛程 / 看榜」和「赛后同步 / 补题 / 复盘」，但选手日常 70%–80% 的桌面时间花在「抓样例 → 编辑器写代码 / 引板子 → 本地跑样 / 对拍 → 提交 → 复盘」，并且换机/新项目时反复折腾 VS Code / `clangd` 配置与 `bits/stdc++.h` 编译速度。补齐这两段，XCPC Workstation 才能真正成为选手的日常主力工作站。
- **不自研 IDE，不托管编译器分发**：编译器和调试器仍由用户本机环境提供（沿用 `xcpc-judge` 自动探测与平台安装指引，不维护第三方二进制下载清单与 PATH shim）；工作站专注做好外部编辑器的最强伴侣——一键生成 VS Code / `clangd` 配置、自动维护 `bits/stdc++.h.gch` 预编译头、接题按习惯目录落盘、样例管理、本地编译运行 / Diff / `stderr` 调试分离 / ASan / 对拍、停表、一键展开板子复制，以及做完后的 AC 核销与复盘沉淀。做题界面收敛为一个贴在编辑器旁的小窗（见 §4.4），不提供代码框。
- **全链路纯 C++**：Phase 11 专注 C++ 单一语言，把编译速度（PCH）、大栈、`stderr` 调试、ASan/UBSan、对拍与 `xcpc bundle` 打磨透，不分散精力做多语言运行时。
- **AI 只做赛后复盘与训练规划**：训练做题时让 AI 帮写/帮 Debug 很违和，选手侧 MCP 与 Skill 明确聚焦**赛后 VP 复盘、短板诊断、周计划与笔记/板子沉淀**，不在 MCP 暴露本地跑样/对拍工具。

---

## 2. 选手环境辅助（`xcpc env`）

基于用户本机已有工具链提供零维护负担的环境辅助，**不强依赖工作区即可全局独立使用**（在工作区内运行时自动继承 `snippets/` 与工作区工具链偏好）：

### 2.1 编辑器一键配置生成（VS Code / `clangd`）
- 通过 `xcpc env setup` 或设置页一键生成/刷新外部编辑器配置（无损保留用户已有无关字段）：
  - **VS Code / Cursor**：`.vscode/c_cpp_properties.json`、`.vscode/launch.json`（对接本机 GDB 单步调试）、`.vscode/tasks.json`、`.vscode/settings.json`、`.vscode/extensions.json`（推荐安装 `launch.json` 依赖的 `ms-vscode.cpptools`）；
  - **`clangd` 通用生态（Neovim / Zed / Helix / VS Code）**：`compile_flags.txt` / `.clangd`；
  - 自动写入当前探测到的编译器/`gdb` 路径、C++ 标准、`-DLOCAL` 与 `-I <workspace>/snippets`（若处于工作区内），让外部编辑器直接补全 `#include "<slug>/code.hpp"` 并支持一键单步调试。

### 2.2 预编译头文件（PCH）自动管理
- 基于本机生效的编译器自动生成并缓存 `bits/stdc++.h.gch`（存放于 `~/.cache/xcpc/pch/<compiler-flags-fingerprint>/`），按编译器版本、C++ 标准与关键宏（如 `-DLOCAL`、`-fsanitize=...`）分键隔离。
- 本地编译单题时自动命中对应 PCH，显著压缩反复跑样的编译等待时间；支持 `xcpc env pch build|clean` 与设置页一键重建/清理。

### 2.3 环境体检（`xcpc env doctor`）
- CLI `xcpc env doctor [--json]` 与桌面端「设置 → 工具链与环境」提供统一的一键诊断视图，逐项检查并给出对应平台/发行版的安装命令或一键修复入口：
  - C++ 编译器路径与版本、C++20/23 支持、`<bits/stdc++.h>` 可用性、PCH 缓存状态；
  - Sanitizer（ASan/UBSan）可用性、系统/链接器栈大小；
  - `gdb` 与 `clangd` 可用性、编辑器配置同步状态；
  - Competitive Companion 本地监听端口状态与占用检测。

---

## 3. 做题目录布局与分组规则（`practice/`）

### 3.1 一题一目录（自包含、Git 友好）
每道通过做题伴侣接手、从「训练 → 做题」打开或本地创建的题目占用一个独立目录，代码、样例与元数据自包含，可随个人刷题仓库一起进 Git（编译产物与运行临时文件仍走 `~/.cache/xcpc/`，绝不污染工作区 Git）：

```text
practice/
├── cf/
│   └── 1999/
│       └── A/
│           ├── meta.toml     # 题名、来源 URL、时限/内存限、checker、problem_key、累计停表耗时
│           ├── main.cpp      # 主解题代码（由用户骨架模板生成，已有文件绝不覆盖）
│           ├── samples/      # 样例与自定义测试点（01.in / 01.ans ...）
│           └── stress/       # 可选：对拍用的 brute.cpp / gen.cpp（按需创建）
├── atc/
│   └── abc350/
│       └── A/
├── luogu/
│   └── P1001/
└── vp/
    └── icpc-2025-shanghai/
        └── A/
```

### 3.2 可配置路径模板、平台短名与外部根目录
- **默认分组与路径模板**：默认落在 `<workspace>/practice/` 下，支持在设置中自定义路径模板与平台短名映射（如 `codeforces -> cf`、`atcoder -> atc`、`luogu -> luogu`、`nowcoder -> nc`），默认规则：
  - 含比赛号的平台题：`{platform}/{contest}/{index}`（如 `cf/1999/A/`、`atc/abc350/A/`）；
  - 无比赛号的单题：`{platform}/{id}`（如 `luogu/P1001/`、`custom/<slug>/`）；
  - 本地 VP 场次题：`vp/{contest}/{index}`（如 `vp/icpc-2025-shanghai/A/`）。
- **外部做题根目录（可选）**：允许用户在设置中将做题根目录指向工作区外的已有目录（如 `~/cp`），满足已有长期刷题 Git 仓的选手习惯；目录扫描器按 `meta.toml` 递归识别题目，兼容用户手动整理的子目录分组。
- **与 `training/logs.jsonl` / `notes/` 联动**：
  - `meta.toml` 记录 `problem_key`（如 `codeforces:1999A` 或 `board:<cid>/A`），与「训练 → 做题」保持同一身份；
  - 停表累计耗时（`elapsed_seconds`）记录在 `meta.toml`，做完标 AC / 记复盘时自动带入笔记上下文，不污染 `problem.toml`。

---

## 4. CPH 级做题伴侣（Core + 桌面双形态）

### 4.1 Competitive Companion 本地接收器
- **默认关闭、按需开启**：在「设置 → 工具链与环境」及「训练 → 做题」页提供一键开关，严格仅绑定 `127.0.0.1`；默认端口 `10043`，支持配置端口列表（如 `10043,27121`），兼容 Competitive Companion 浏览器扩展 JSON 协议。
- **单题与整场批量接收**：
  - **单题**：通过 `parseProblemUrl` 识别 `(platform, contest, index/id)`，按当前路径模板落盘 `meta.toml`、`samples/*.in/.ans` 与由骨架模板生成的 `main.cpp`（已有文件绝不覆盖），并在「训练 → 做题」中标记为进行中条目；可配置接收后动作（「仅通知 / 切到做题工作台 / 自动在外部编辑器打开 `main.cpp`」）；
  - **整场批量接题**：按 `group` 归入对应比赛目录，静默批量落盘所有题目并弹出单条摘要 Toast（不狂弹窗口）。

### 4.2 本地编译、跑样例、`stderr` 调试分离、ASan 与对拍
全部下沉至 `crates/xcpc-judge` 通用纯 C++ 运行核（与出题侧共享编译器探测、PCH 缓存、三级内容哈希缓存、`rlimit` / Job Object 进程监控与 `testlib` 标准 checker）：
- **一键 / 保存自动跑样例**：监听 `main.cpp` 保存（`notify` 防抖）或点击「运行」，自动接入 PCH、`-DLOCAL`、`-I <workspace>/snippets`（工作区内）与 Windows 大栈（`-Wl,--stack`）编译并并发跑全量 `samples/`，逐点展示状态（`AC / WA / TLE / MLE / RE / CE`）、CPU 耗时、峰值内存；行级 Diff 数据保留在 `xcpc run --json` 中（CLI 也会列出不同的行），小窗只显示输入 / 期望 / 实际，差异标注推迟到远期；
- **分离展示 `stderr` 调试输出**：由于自动注入 `-DLOCAL`，选手用 `cerr` / `dbg(...)` 输出的调试信息按测试点单独折叠展示，绝不干扰 `stdout` 判题；
- **测试点编辑**：工作台内直接新增、编辑、删除自定义样例与期望输出，快速切换标准 checker（默认 `wcmp`，可选 `rcmp6` / `ncmp` / `lcmp` / `yesno`）；
- **一键 ASan / UBSan 体检**：复用 `compile_cached_sanitized`，一键定位数组越界、未初始化、有符号溢出等隐蔽 UB；
- **轻量三文件对拍**：仅 CLI（`xcpc stress`）；桌面对拍界面 2026-12-07 推迟到远期；
- **一键展开板子复制**：复用 `xcpc bundle`，一键将 `main.cpp` 中的算法库 `#include` 拓扑内联并复制到剪贴板，随时贴去 OJ 提交。

### 4.3 骨架模板、外部编辑器预设、停表与复盘闭环
- **可配置代码骨架模板**：支持全局默认模板与按平台覆写模板，支持常用占位符（`{{title}}`、`{{url}}`、`{{platform}}`、`{{id}}`、`{{date}}`）；
- **外部编辑器一键打开**：内置常用预设（VS Code、Cursor、Neovim、CLion）及自定义命令模板（`{file}` / `{dir}`）；
- **内置停表与做完闭环**：支持手动开始/暂停/重置及可选「打开题目自动计时」，离开不丢进度；题目通过后一键点「标为已过 / 已补」（或等待 OJ 同步自动核销），原位提供轻量「记一笔复盘」入口，默认挂载 `problems:<key>` 并可带入本次停表耗时。

### 4.4 桌面载体（2026-12-07 `/grill-me` 二次对齐，取代 12-06 版工作台方案）
1. **主窗口「训练 → 做题」**（列表结构、接收开关位置与悬停动作以 §4.6 为准）：不新增子 Tab，子页为「题目」（原「补题」）与「提交」。「题目」是做题状态管理：顶部状态筛选「待做（默认，待补 + 尝试中，沿用 VP / 正式赛 / 题单 / 其他分组）/ 已完成（已过 + 已补）/ 全部」；本地做题文件夹只是题目的属性（行上小图标），不再单独浏览；接题与 `xcpc practice open/new` 建目录时都写入一条「待做」，整场接题自成一组；接收开关是「题目」页右上角的安静图标按钮。点一行打开（或切换）小窗到该题（无文件夹则当场创建），主窗口留在列表；悬停动作为「在编辑器里打开」（同时打开小窗）与「打开题目网页」。主窗口不再有工作台。
2. **小窗（唯一的做题界面，约 360pt 宽，同一时间只有一个）**，自上而下：
   - 标题栏一行：「来源 + 题号 + 题名」+ 弱色时空限制（如「洛谷 P1001 A+B Problem 2s 256MB」）+ 图钉（置顶，默认不置顶，记住状态；未置顶时只在悬停标题栏时出现），不再单设元数据行；
   - 大圆形结果标志（Canvas 绘制，弹簧 ζ≈0.88、过冲 ≤1%、可打断，减少动态效果时直切）：未评测灰环；评测中主色圆弧旋转（<150ms 不显示）；通过绿环描圈 + ✓ 描出 + 轻微弹簧放大；未通过红环 + ✗ 两笔；编译错误红环 + `</>`（点开看报错）。只分对 / 错两色，TLE/MLE 同为红色。下方一行文字：「通过 3/3」或「答案错误 2/3（WA）」「超时（TLE）」等；
   - 结果区只有一个「评测」主按钮。时限 / 内存只显示（改 `meta.toml`）；
   - 样例列表：紧凑一行一个（编号靠左；耗时、结果缩写如 WA / TLE（通过不写字、不占位）、✓/✗ 靠右，✓/✗ 贴右边距对齐），整行点击展开 / 收起，未通过自动展开；展开只有输入 / 期望 / 实际三块纯文本（输出差异标注推迟到远期），调试输出默认折叠；展开内容不加框，整体缩进到序号之后、序号加粗、与下一行之间留一档空，以此区分层次；内容末尾左对齐弱色文字链接「编辑」「删除」，行的右键菜单里也有；末尾「+ 添加样例」原位上下两个输入框；
   - 底栏：左侧状态下拉（待做 / 尝试中 / 已过 / 已补 / 移出做题；选已过 / 已补时暂停停表并原位短暂 ✓，不弹 Toast；来自 VP / 补题组的题「已补」排前）与停表（手动开始）；右侧统一为纯图标（悬停提示）：复制展开后的代码（复制后原位短暂变 ✓）、笔记（提示里写条数；主窗口切到前台打开笔记，筛到本题，新建框挂好链接并预填「用时 mm:ss」）、在编辑器里打开、更多（越界与未定义行为检查评测、checker 选择、保存后自动评测（默认开）、打开题目网页）；
   - 窗口：首次贴屏幕右侧、高度占满、记住位置大小；关闭时停表暂停写入 `meta.toml`；主窗口退出一起关；快捷键 `Ctrl+Enter` 评测、`Ctrl+Shift+C` 复制展开后的代码。
   - 不做：极轻代码框、对拍界面（对拍推迟到远期，`xcpc stress` CLI 保留）。
3. **VS Code 集成（重心是构建运行判样例，不投入断点调试）**：「在编辑器里打开」以做题根目录为 VS Code 文件夹并定位到本题 `main.cpp`，根目录缺配置时静默生成一次；`tasks.json` 默认构建任务（`Ctrl+Shift+B`）为「跑样例」（`xcpc run`，problemMatcher 把编译错误送进「问题」面板），另有「越界与未定义行为检查」（`xcpc run --sanitize`）与「复制展开后的代码」（`xcpc run --bundle --copy`），三个任务都带上桌面端探测到的编译器绝对路径（`--compiler`），保证与小窗、`c_cpp_properties.json` 用同一个编译器，换编译器后在体检里重新生成；`launch.json` 维持朴素 gdb 启动，可执行文件改放 `~/.cache/xcpc/`，不污染题目目录；`cppdbg` 依赖微软 C/C++ 扩展，因此同时写 `.vscode/extensions.json` 推荐 `ms-vscode.cpptools`，未安装时 VS Code 会提示安装。
4. **设置**：「工具链与环境」只管能不能编译——编译器保持；体检收成一行摘要 +「重新检查」，只列有问题的项（正常项收进「查看全部」）；PCH 重建 / 清理与「重新生成编辑器配置」成为对应体检项的行内操作，不再单独成节。新增设置导航「做题」：接收开关 + 端口同一行、收到题后（只提示 / 打开小窗 / 在编辑器里打开）、做题目录、外部编辑器（选「自定义命令」才展开输入框）、「main.cpp 模板」一行（「编辑」在外部编辑器打开 `<数据目录>/practice/template.cpp`，「恢复默认」）。

### 4.5 第五轮对齐（2026-12-07 `/grill-me`，修订 §4.4）

按四批实施，每批独立过门禁：

1. **批 1：修正与小项**
   - 小窗评测无法进行（没有编译器、文件不在等）时原位提示：圆标志保持灰环，结果行换成红字原因；编译器类问题后跟「打开工具链设置」文字链接（切到主窗口设置页）。小窗不依赖主窗口的 Toast。
   - 「题目」行尾状态胶囊只打开状态菜单，不再触发整行的「打开小窗」。
   - 删去题名旁的文件夹图标：有没有做题文件夹是实现细节，点行时没有就自动建。
   - 体检的接收端口检查：本应用自己的接收器正在监听时显示「接收中」，不再误报被占用。
   - 停表：已暂停且不为 00:00 时，右侧出现 ↺ 归零；计时中不出现。
   - 打开题目不再自动评测，只在保存 `main.cpp` 或点「评测」时运行。
   - 点标题栏的「2s 256MB」原地修改时限与内存（小弹层两个输入，回车保存），取代「只显示、改 `meta.toml`」。
   - 「提交」页只保留按时间的提交流水，去掉「按题目」视图；「题目」管「要做 / 做过的题」，「提交」管「最近交了什么」，流水中未过的题可一键加入「题目」。
2. **批 2：流程**
   - 「题目」顶栏「添加 ▾」里的「添加题目」改为一个输入框（不另加「+」，避免两个入口）：粘贴题目链接（自动识别平台与题号）或直接写题名，回车即建文件夹、记为待做并打开小窗；时空限制默认 2s / 256MB，样例在小窗里添加。只写题名的题放在 `local/<题名>/`，做题里按题名记录。原「添加单题」弹窗只留在总览的首次引导里。
   - 整场接收后直接用小窗打开第一题（不再弹摘要 Toast；分组见批 3）；小窗标题栏下方显示一行题号（A B C …，已过 / 已补带 ✓、尝试中带 ✗），点击切题，`Ctrl+Tab` / `Ctrl+Shift+Tab` 切下一题 / 上一题；单题不显示这一行。同场题目按做题根目录下 `meta.toml` 平台与比赛相同的题目文件夹认定（不看目录位置，§4.6），从「题目」行打开的比赛题同样显示。
   - 设置 → 做题：「做题目录」下新增「每道题的位置」，显示一行实时示例路径（以 Codeforces 1999A 为例，如 `~/practice/cf/1999/A/`），「修改」展开比赛题的路径模板输入框（`{platform}/{contest}/{index}`），边输边更新示例，模板须含 `{index}`（否则同场题目会挤进一个文件夹）；平台短名用内置值，不暴露别名配置，单题与 VP 模板不暴露。
3. **批 3：分组**（2026-12-07 对齐；自动分组、分组栏与组头已被 §4.6 取代，多选保留）
   - 自动分组：整场接收（Competitive Companion 一次发来多题）记为一个比赛分组，组名用插件发来的 `group`；从「提交」「题单」「添加题目」等零散加入的 Codeforces / AtCoder 题，同一场在做题里有两题及以上时自动归为该场比赛分组（组名取已同步的比赛名，没有则为「Codeforces 1999」之类），只有一题的不单独成组。其余单题按平台归组（「洛谷」「Codeforces」…），来自题单的仍按题单归组；「其他」只剩手动写题名、没有链接的题。VP 与正式赛分组保留。
   - 自定义分组：「题目」页左侧加分组栏（复用「题库」的侧栏样式，可收起）：「全部」与各自定义分组，底部「新建分组」，右键分组可重命名或删除（删除分组不影响题目）。「全部」照旧按自动分组分节显示；选中自定义分组时只列它的题，组内仍按自动分组分节。一题最多属于一个自定义分组，但不影响它在「全部」里的位置。分组存于工作区 `training/practice-groups.json`。不做拖放：用多选的「移入分组」或右键一行移入。
   - 多选（同「题库」）：行首悬停出现勾选框，点勾选框或 Ctrl / Shift + 点击开始多选；已有选中时点行只切换选中、不打开小窗；底部居中浮动栏：「已选 N」、改状态 ▾、移入分组 ▾（含新建分组、移出分组）、移出做题（不删代码文件夹）、✕，Esc 清空。VP 题同样可选。批量「设难度」见 Phase 11E。
4. **批 4：板子聚合头**（2026-12-07 对齐）
   - 工作区自动维护 `snippets/snippets.h`：先 `#include <bits/stdc++.h>`，再按依赖序包含可独立作为头文件编译的 `code.hpp` 板子，不另套 `namespace`；无法在文件顶层编译的简单代码片段或与其他板子存在命名冲突的模板自动跳过并在文件末尾注释注明（过滤结果按编译器、标志与板子内容指纹缓存）；板子增删改时更新（内容变化才写），评测与复制前也会补一次。
   - 预编译：源文件第一个 `#include` 是 `"snippets.h"` 时，整块编译为 `snippets.h.gch`（缓存在 `<cache>/pch-snippets/<指纹>/`，指纹含编译器、编译标志与全部板子内容；仅 GCC）；编译不过（如两个板子同名）记失败标记，照常编译并由编译错误说明原因。没有工作区时用只含标准库的替身 `snippets.h`。
   - 内置 `main.cpp` 模板第一行改为 `#include "snippets.h"`，用户自定义模板不动。
   - 复制代码（小窗与 `xcpc run --bundle` 共用）：只展开 `main.cpp` 实际用到的板子（按板子顶层声明的类型、别名、宏、函数与常量名匹配）及其依赖，并在本地编译一次确认；不通过则展开全部并提示（小窗结果行下方一行弱色说明）。`xcpc bundle` 始终展开全部。

第 8 条（整体心智负担的进一步减法，如「尝试中」自动化、收题后动作固定）本轮暂不改。题目难度模型重做见 Phase 11E。

---


### 4.6 第六轮对齐：「题目」页收敛（2026-12-07 `/grill-me`，取代 §4.5 批 3 的自动分组与分组栏）

「题目」页原先导航层次过多（子 Tab、分组栏、状态分段），默认又按来源平铺分组且用户改不了，行与组头信息重复、元素过多。按「做减法」收敛：

1. **默认不分组，按时间排**：所有题（VP 题、导入或整场接收的比赛题、零散题）一张列表，按最近活动倒序；同一时刻加入的按编号排，整场接收的题因此 A B C 连在一起。「最近活动」只由加入做题、状态变化、同步到新提交更新；打开、评测、保存、改时空限制或样例都不更新，避免点一行它就跳走。状态变化后行用弹簧位移到新位置。
2. **「分组方式」同题库**：无（默认）/ 分组 / 来源（平台）/ 比赛 / 难度，记在偏好 `practiceGroupBy`。分组：自定义分组按顺序，最后「未分组」；比赛：平台 + 比赛编号相同即一节（VP、导入的正式赛、整场接收、零散加入的同场题合在一起；Codeforces / AtCoder 从题号解析，解析不出的平台整场接收时用插件的 `group` 补；节标题依次取导入 / 接收时的名称、VP 名、已同步的比赛名、「Codeforces 2025」兜底），节内按题号；题单各自成节，其余「未加入比赛」；难度：同题库分档，最后「未评定」。节可折叠，节头带整节三态勾选框（同题库，组头与行左缘对齐）。不再有自动分组，不再单独维护比赛级的补题进度：去掉组头的「补题 2/5」、移出剩余未补的题、显示已移出的题、赛中已过折叠行与进行中 VP 的置顶行（进行中 VP 由训练页顶部的横条提供入口）。
3. **自定义分组**：去掉左侧分组栏与筛选。分组从「移入分组 → 新建分组…」创建；「分组」方式下右键节标题重命名或删除；一组的最后一题移出时分组随之删除。
4. **一行工具**：子 Tab 行左「题目 / 提交」，右侧「待做｜已完成｜全部」「分组方式 ▾」、搜索、「+ 添加 ▾」；训练顶栏只留同步。接收开关并入「+ 添加 ▾」作为勾选项「接收浏览器插件发来的题目」（未在接收时旁注原因）。
5. **行**：`[☐] 编号  题名 [笔记图标] …… [悬停：在编辑器里打开、打开题目网页]  难度  状态标记`。删去平台列：编号自带平台（`CF 2025D`、`ABC350 A`、`洛谷 P4719`），「比赛」方式只显示题号字母，「来源」方式省去平台。状态胶囊改为行尾固定槽位的安静标记：待补不显示、尝试中 ✗（橙）、已过 ✓、已补 ✓ 加小字「补」。笔记计数槽改为题名后的笔记图标（有笔记才显示）。其余动作都进右键菜单：改状态、移入分组、笔记、比赛复盘笔记、移出做题；VP 题另有榜单、改链接与「关联 OJ 比赛…」（自动核销保留，只是入口从组头移到行）；匹配到题库题的有「在出题中打开」。
6. **小窗题号行**：同场题目改为扫描做题根目录、按 `meta.toml` 的平台与比赛认定，不再要求在同一父目录，与目录模板解耦。

## 5. 全局独立选手 CLI（`xcpc env` / `xcpc run` / `xcpc stress` / `xcpc practice`）

从 `crates/xcpc-judge/src/ops.rs` 抽离不依赖 `problem.toml` 的通用纯 C++ 运行与对拍核，**所有选手 CLI 命令均支持脱离工作区全局独立使用**（处于工作区或题目目录内时自动继承 `snippets/`、`meta.toml`、`samples/` 与 `stress/`）：

- **`xcpc env`**：
  - `xcpc env doctor [--json]`：全项环境体检与缺失工具安装指引；
  - `xcpc env pch build|clean`：预编译 `bits/stdc++.h.gch` 管理；
  - `xcpc env setup [--editor vscode|clangd|all]`：一键生成/刷新 VS Code 与 `clangd` 配置文件。
- **`xcpc run [file.cpp]`**：
  - 在题目目录内可零参数默认运行 `main.cpp` + `samples/` 并读取 `meta.toml` 限制与 checker；在任意目录可直接指定源文件；
  - 参数：`[--samples <dir> | --problem <slug>] [--checker wcmp|rcmp6|...] [--tl <ms>] [--ml <mb>] [--sanitize] [--no-pch] [-I <dir>] [--bundle --copy] [--json]`。
- **`xcpc stress [sol.cpp] [brute.cpp] [gen.cpp]`**：
  - 在题目目录内可零参数默认使用 `main.cpp` + `stress/brute.cpp` + `stress/gen.cpp`；
  - 参数：`[--args "..."] [--checker wcmp|...] [--max-iter N] [--timeout <sec>] [--sanitize] [-I <dir>] [--save-hack <path>] [--json]`。
- **`xcpc practice`**：
  - `xcpc practice open <url-or-key>` / `new <slug>` / `list` / `listen [--port 10043]`（支持纯终端无头接题）。

---

## 6. 赛后复盘与训练规划 AI（MCP + Skill）

明确将 AI 定位收敛在**赛后复盘与训练规划**（不介入赛中/做题时的代码编写与 Debug），补齐 7 个选手侧 MCP 工具与官方复盘 Skill：

### 6.1 新增 / 补齐的 7 个 MCP 工具（遵守 `--read-only` 与工作区路径沙箱）
| 工具名 | 读写 | 职责与底层复用 |
| :--- | :---: | :--- |
| `get_practice_view` | 只读 | 暴露 `practice::practice_view`（进行中 VP、各 VP/正式赛/题单补题组与进度、零散待补队列） |
| `bind_practice` | 写 | 暴露 `bind_contest` / `bind_problem`，协助批量绑定 VP 场次与 OJ 题号 |
| `info_get_vp_detail` | 只读 | 聚合 `VpSession` + `list_vp_runs`（逐次提交时间、WA 次数、卡题间隔）+ `compute_vp_standings`（同时间点全场过题率与奖牌线差距） |
| `list_training_submissions` | 只读 | 对齐 CLI `xcpc training submissions`，查询近期具体提交与未通过轨迹 |
| `list_upcoming_contests` | 只读 | 对齐 CLI `xcpc training contests`，获取近期多平台比赛排期 |
| `add_problem_sheet_item` | 写 | 增量向工作区自定义题单追加题目（避免 `upsert_problem_sheet` 全量覆写风险） |
| `set_domain_skill_status` | 写 | 对齐 CLI `training domain-set`，批量标记领域熟练度 |

### 6.2 赛后复盘 MCP Guide 与官方 Skill
- 在 `crates/xcpc-mcp/src/guides.rs` 新增 `xcpc://guides/training-and-vp`（说明看板、做题队列、VP 复盘与笔记/算法库沉淀的组合用法）；
- 仓库内新增 `skills/xcpc-training-review/`（`SKILL.md` 及工作流，支持 `xcpc init --with-skills` 安装）：
  - **赛后 VP 复盘**：调用 `info_get_vp_detail` + `get_practice_view` 分析开题顺序、罚时损耗、卡题点与奖牌线差距，生成结构化复盘写入 `notes/` 并协助绑定 OJ 链接；
  - **短板诊断与周计划**：结合 `get_training_dashboard`、`get_training_progression`、`list_training_submissions`、`list_upcoming_contests` 生成本周训练安排与定制 `training/sheets/*.toml`；
  - **赛后知识沉淀**：基于已过题的复盘笔记与代码，协助提炼通用模板或公式卡沉淀进 `snippets/`。

---

## 7. 不做（Phase 11 边界）
- 不托管下载/安装编译器、GDB 或 `clangd` 二进制，不维护工具链下载清单与 `PATH` shim（编译器由用户本机安装，工作站只做探测、体检指引、PCH 缓存与编辑器配置生成）；
- 不自研 C++ IDE（不做 LSP 补全、符号跳转、图形化 GDB 调试器）；
- 不代选手向外部 OJ 自动提交代码（保持一键复制展开版由选手自行提交的安全与合规边界）；
- 全链路纯 C++，不做多语言运行时托管或 Python/Rust/Java 支持；
- 不做做题伴侣内的本地交互题调试（`interactor.cpp`）、复杂自定义编译档位矩阵或工作台内题面预览；
- 不在 MCP 暴露 `run_practice_samples` / `stress_practice`（不鼓励做题时用 AI 帮写或 Debug）；
- 不在主仓库硬编码 `QOJ` / `VJudge`，不做防剧透主动挑题器与多人 Handle VP 自动同步。

---

## 8. 实施分批（11A → 11E）
1. **Phase 11A（选手环境辅助：`xcpc env`）**：落地全局可用的 `xcpc env`（`doctor` / `pch` / `setup`）、`bits/stdc++.h.gch` 预编译头缓存、VS Code（`c_cpp_properties` / `launch` / `tasks` / `settings`）与 `clangd`（`compile_flags.txt` / `.clangd`）一键配置生成，以及桌面端「设置 → 工具链与环境」体检与生成入口。
2. **Phase 11B（通用运行核、目录分组与独立 CLI）**：从 `xcpc-judge` 抽离无 `problem.toml` 依赖的纯 C++ 运行/对拍核（含 PCH 命中、`-DLOCAL`、`stderr` 分离与 Windows 大栈），落地一题一目录的 `practice/` 路径模板/平台短名/外部根目录配置，以及全局可用的 `xcpc run`、`xcpc stress`、`xcpc practice`。
3. **Phase 11C（CPH 级做题伴侣：主窗 + 窄侧条小窗）**：落地默认关闭的 Competitive Companion 本地接收器（单题/整场批量）、骨架模板与外部编辑器预设、「训练 → 做题」融合工作台（目录分组浏览、保存自动跑样、样例 CRUD、Diff、`stderr` 折叠、ASan、三文件对拍与反例入样、一键展开板子复制、停表、极轻代码框、复盘入口），以及 NSH 多窗口「窄侧条小窗」。
4. **Phase 11D（赛后复盘 MCP + Skill + 文档收口）**：落地 7 个赛后复盘与训练规划 MCP 工具、`xcpc://guides/training-and-vp`、`skills/xcpc-training-review/`，同步更新中英双语 `website/` 文档并通过全量本地门禁验收。
5. **Phase 11E（题目难度模型重做）**：平台原生难度难以界定，不再替用户决定题目难度，完全由用户自己评价：做完一道题时顺手评难度、「题目」页批量设难度，并据此筛选与复盘。尺度与存储见 §9。

---

## 9. Phase 11E：题目难度模型重做（2026-12-07 对齐）

平台原生难度口径各异（CF 数值、洛谷档位、AtCoder 换算），硬换算成统一分数并不可信。改为**难度完全由用户自己评价**，全应用只有一套难度：

### 9.1 尺度
- 5 档命名：`1` 很简单、`2` 简单、`3` 中等、`4` 难、`5` 很难（英文 Very easy / Easy / Medium / Hard / Very hard）。Core 定义为 `Difficulty`（1–5），取代 `RatingBand` 的 6 档 rating 分档；未评的归「未评定」。
- 显示为「`6pt` 档位色点 + 中性文字」，档位色借用 CF 段位色阶（灰 / 绿 / 蓝 / 紫 / 红），只用在色点上；分布柱单一品牌色，长度只表达数量（`docs/design-system.md` §3.3）。

### 9.2 存储
- **题库题**：`problem.toml` 顶层 `difficulty = 1..5`（出题人 / 整理者自己的评价，组卷统计用它），取代 `rating = 1600`。旧的 `rating` 不再读取（未知字段照常保留，不做迁移）。`[[source]].difficulty` 仍是来源平台的原生难度字符串，只作参考。
- **训练侧的题**（做题、同步来的 OJ 题、VP、手工记录）：工作区 `training/difficulty.toml`，键与 `training/logs.jsonl` 一致（小写 `codeforces:1999a`、`board:<contest>/<label>`、`custom:<id>` 等），原子写入，随刷题仓库进 Git：

  ```toml
  [problems]
  "codeforces:1999a" = 2
  "atcoder:abc350_g" = 5
  ```
- 训练侧显示与统计用的难度：自评优先，否则落到匹配上的题库题的 `difficulty`，再没有就是「未评定」。手工练题记录的 `rating` 字段改为 `difficulty`（1–5）。

### 9.3 删除
- 跨平台难度优先级换算整体删除：`DifficultyResolver` 的优先级（`resolve_priority`、`effective_priority`）、`oj_sync.db` 的 `problem_priority_overrides` 表、`sync_config.json` 的 `difficulty_priorities`、插件 `[difficulty]` 档位上的 `priority`、MCP `list_difficulty_priorities` / `set_platform_difficulty_priority` / `reset_platform_difficulty_priority` / `set_problem_priority_override` / `reset_problem_priority_override` 与 CLI `xcpc training priority`、设置页的优先级调整入口。自评由 MCP `set_training_difficulty`、CLI `xcpc training difficulty <1-5|--clear> <key>...` 写入；题库题由 `xcpc problem difficulty` 与 `batch_update_problems` 的 `difficulty` 写入。
- 插件 `[difficulty]` 只保留原生难度的显示（档位名与原生色），只在提交、题单题目等处作为只读参考，不参与任何分组、筛选、统计或推荐。
- 看板的难度趋势（P75 / P90）、按平台的原生难度统计、标签平均难度删除；「难度分布」改为已做出题目的 5 档自评分布（含未评定）。
- 成就「破壁者」（做出某 rating 的题）删除；`[achievements]` 规则的 `min_rating` 改为 `min_difficulty`（1–5），`max_solved_rating` 指标删除。插件给工作区题目的读写接口与模板数据里的 `rating` 改为 `difficulty`（1–5），导入草稿不再带 `rating`。
- 题库收入 OJ 题时不再把原生难度写进 `difficulty`。

### 9.4 用到难度的地方
- **题库**：难度筛选、按难度分组、批量设难度、比赛难度分布均改为 5 档；MCP `search_problems` 的 `rating_min/max` 改为 `difficulty_min/max`（1–5），`batch_update_problems` 的 `rating` 改为 `difficulty`。
- **训练「题目」页**：按难度分组为 5 档加「未评定」；行尾难度槽显示自评；批量「设难度 ▾」；右键「设难度 ▾」。
- **做完时顺手评**：小窗底栏的状态菜单下半部分加「难度」一组 5 个勾选项（已评的打勾，点已勾的那项清除），平时不占底栏空间，不弹窗、不强制。
- **行内显示**：列表行尾固定难度槽（做题「题目」页、题库、比赛题目列表）显示「色点 + 中性文字」（`● 很简单` … `● 很难`，槽宽固定、左对齐，色点成列），未评定什么都不画；难度菜单项与按难度分组的组标题带同样的色点。
- **技能树与成就**：标签权重按 5 档；成就门槛从 rating 改为档位（原 1600 → 中等，1800 / 2000 → 难，2400 → 很难）；「做出 X 难度的题」的峰值成就删除（由「硬仗行者」「高难试炼」覆盖）。题单题目的推荐顺序只按题单顺序，不再按难度换算。
