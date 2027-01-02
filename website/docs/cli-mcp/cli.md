---
title: 命令行手册（CLI）
---

# 命令行手册（CLI）

`xcpc` 是 XCPC Workstation 的无头命令行入口，与桌面端和 `xcpc mcp` 共用同一套 Rust Core。日常本地 C++ 环境配置、做题跑样与对拍、多平台训练同步、笔记与信息中心检索、算法模板展开与验证，以及命题排版、题目构建与导出、插件管理均可在终端或 CI 流水线中完整执行。

在 **「设置 → 工具链与环境 → 命令行与 MCP」** 中安装 `xcpc`，或下载[独立 CLI 包](../getting-started/installation.md)。在终端中直接输入 `xcpc` 前，请将可执行文件所在目录加入 `PATH`。

---

## 全局选项与退出码

所有子命令共用同一套全局选项、JSON 输出格式与退出码约定。

### 全局选项

以下选项可放在任意子命令之前或之后：

| 选项 | 简写 | 说明 |
| :--- | :--- | :--- |
| `--workspace <DIR>` | `-w <DIR>` | 指定工作区根目录。未提供时优先读取环境变量 `XCPC_WORKSPACE`，否则从当前目录向上自动探测工作区 |
| `--json` | — | 在标准输出（`stdout`）打印单个机器可读的 JSON 对象，便于脚本与自动化解析 |
| `--read-only` | — | 以只读模式打开工作区（同时适用于 `xcpc mcp`）：拒绝写入工作区内的文件，拦截修改型 `info`、`plugin` 与 `sync` 命令（`xcpc sync` 及写入型 `xcpc sync handle`），并拦截未命中本地缓存的 `xcpc info board show` 网络拉取；指向工作区之外的显式输出路径（如 `-o`、`--emit-typst`、`--markdown`）仍允许写入，解析到工作区内部的路径与符号链接会被拒绝 |
| `--system-fonts` | — | 在 `XCPC_FONT_DIRS` 与内嵌字体之外，额外加载操作系统已安装的字体 |

### 退出码约定

| 退出码 | 含义 | 典型场景 |
| :---: | :--- | :--- |
| `0` | 执行成功 | 命令正常完成，所有编译、校验与门禁通过 |
| `1` | 文档、校验或评测失败 | `xcpc run` 编译错误或非 AC、`xcpc stress` 抓到反例、`xcpc env doctor` 存在缺失项、`xcpc info sync` 同步失败、`snippet verify` / `package build` 验收未通过、`contest audit` 未通过策略门禁、Typst 编译报错、`xcpc-lint` 存在 Error、冻结阻断等 |
| `2` | 参数、工作区、I/O 或权限错误 | 参数不合法、`package build --strict` 与 `--tests`/`--solutions` 混用、找不到工作区、目标文件不存在、工作区处于 `--read-only`、比赛或 TRD 已冻结、冲突或未确认危险操作 |

在 `--json` 模式下，退出码为 `1` 的业务校验失败同样会在 `stdout` 返回包含 `"ok": false` 与对应报告字段的 JSON 对象，涵盖 `env doctor`、`info sync`、`run`、`stress`、`package stress`、`verify-external` 与 `contest audit`；发生退出码为 `2` 的致命错误时，`stdout` 返回统一格式的错误对象：

```json
{
  "ok": false,
  "error": {
    "code": "read_only",
    "message": "the workspace is open read-only"
  }
}
```

在 `--json` 模式或标准输入非 TTY 的非交互环境中，执行 `problem delete`、`contest unfreeze`、`snippet delete` 或 `trd unfreeze` 时必须显式传入 `--yes`，否则直接以退出码 `2` 与错误码 `unconfirmed` 失败。

---

## 子命令速查

下表按使用频次与功能域汇总全部 CLI 子命令及其关键参数。

### 1. 本地 C++ 环境、做题运行与对拍

以下命令均支持脱离工作区全局独立运行；位于工作区内时自动继承 `snippets/` 头文件路径、默认做题根目录（`practice/`）与全局编译器配置：

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc env doctor` | 运行本地 C++ 开发环境结构化体检（编译器与标准支持、`<bits/stdc++.h>`、预编译头缓存、ASan/UBSan、栈大小、`gdb`、`clangd`、编辑器配置与 Competitive Companion 本地端口）；全局独立可用，自动继承工作区 `snippets/` 与全局编译器配置。支持 `--dir <PATH>`（默认工作区根目录或当前目录）、`--compiler <PATH>`、`--std <c++17\|c++20\|c++23>`（默认继承 `<dataDir>/prefs.json`，未配置时为 `c++20`）、`--no-local`（按未定义 `-DLOCAL` 检查预编译头就绪状态）、`--flags <FLAGS>`（空格分隔的附加编译参数，覆盖全局默认）、`--port <PORT>`（默认 `10043`）；存在缺失项时退出码返回 `1` |
| `xcpc env pch <build\|status\|clean>` | 管理 `bits/stdc++.h.gch` 预编译头缓存（全局独立可用，按编译器与编译标志指纹隔离存储）：`build` 支持 `--compiler <PATH>`、`--std <c++17\|c++20\|c++23>`（默认继承 `<dataDir>/prefs.json`，未配置时为 `c++20`）、`--no-local`、`--flags <FLAGS>`、`--sanitize`（ASan + UBSan 变体）、`--force`（强制重建）；`status` 查看就绪状态与缓存占用，支持 `--compiler <PATH>`、`--std <c++17\|c++20\|c++23>`、`--no-local`、`--flags <FLAGS>` 与 `--sanitize`；`clean` 清理全部缓存（`--all`，默认）或指定指纹条目（`--fingerprint <FP>`）。`build` 与 `clean` 遵守 `--read-only` |
| `xcpc env setup` | 生成或无损合并外部编辑器配置（VS Code / Cursor 的 `.vscode/c_cpp_properties.json`、`tasks.json`、`launch.json`、`settings.json`、`extensions.json`，以及 `clangd` 的 `.clangd` 与 `compile_flags.txt`），保留已有无关字段与配置段；全局独立可用，工作区内自动注入 `snippets/` 头文件路径。支持 `--editor <vscode\|clangd\|all>`（默认 `all`）、`--dir <PATH>`、`--compiler <PATH>`、`--std <c++17\|c++20\|c++23>`（默认继承 `<dataDir>/prefs.json`，未配置时为 `c++20`）、`--no-local`（省略 `-DLOCAL`）与 `--flags <FLAGS>`（将附加编译参数镜像写入 `.clangd` 与 `compile_flags.txt`），遵守 `--read-only` |
| `xcpc run [file.cpp]` | 编译并运行 C++ 源码的本地样例测试。在做题目录内可直接零参数运行（自动读取 `main.cpp`、`samples/` 与 `meta.toml`）；自动命中 `bits/stdc++.h.gch` 预编译头缓存（`--no-pch` 跳过），编译参数按 CLI 参数 > `meta.toml` > `<dataDir>/prefs.json` > 出厂默认（`c++20`、开启 `-DLOCAL`、附加参数为空）解析，并将 `stderr` 调试输出与标准输出分离展示；编译通过但有警告时会向 `stderr` 打印编译警告（命中二进制缓存时同样保留），无样例时执行纯编译检查并报告编译成功；输出各测试点 Verdict、耗时与内存，WA 时展示行级 Diff。支持 `--samples <DIR>`、`--problem <SLUG>`（读取工作区 `problems/<slug>/samples/`）、`--checker <NAME\|PATH>`（9 种内置 `wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno` 或存在的自定义 `testlib.h` 源文件路径）、`--tl <MS>`（默认 `2000`）、`--ml <MB>`（默认 `256`）、`--std <c++17\|c++20\|c++23>`、`--no-local`、`--flags <FLAGS>`、`--compiler <PATH>`、`--sanitize`（ASan + UBSan）、`-I/--include-dir <DIR>`（可重复）、`--bundle`（展开本地 `#include "..."` 为单文件自包含源码；以 `#include "snippets.h"` 开头时只展开用到的模板并编译确认，不通过则展开全部）、`--copy`（配合 `--bundle` 复制至剪贴板）与 `--json`；编译错误或存在非 AC 测试点时退出码返回 `1` |
| `xcpc stress [sol.cpp] [brute.cpp] [gen.cpp]` | 对本地 C++ 解法执行有界随机对拍。在做题目录内可直接零参数运行（默认使用 `main.cpp`、`stress/brute.cpp` 与 `stress/gen.cpp`），编译参数按 CLI 参数 > `meta.toml` > `<dataDir>/prefs.json` > 出厂默认解析。支持 `--args <ARGS>`（传给生成器的前置参数）、`--checker <NAME\|PATH>`（支持内置名称或自定义 `testlib.h` 源文件路径，默认读取 `meta.toml` 或 `wcmp`）、`--max-iter <N>`（默认 `100`）、`--timeout <S>`（默认 `30`）、`--tl <MS>`、`--ml <MB>`、`--std <c++17\|c++20\|c++23>`、`--no-local`、`--flags <FLAGS>`、`--compiler <PATH>`、`--sanitize`、`--no-pch`、`-I/--include-dir <DIR>`、`--save-hack <PATH>`（将反例写入指定路径或目录如 `samples/`）、`--save-to-samples`（将反例按序号追加至 `<problem_dir>/samples/`）与 `--json`；写入反例遵守 `--read-only`，编译错误或抓到反例时退出码返回 `1` |
| `xcpc practice open <url-or-key>` | 按「一题一目录」结构创建或打开做题目录（生成 `meta.toml`、`samples/` 与 `main.cpp`，绝不覆盖已有 `main.cpp`），支持外部 OJ URL 或短键（如 `codeforces:1999A`、`vp:icpc/A`）。支持 `--dir <ROOT>`、`--title <TITLE>` 与 `--json`，遵守 `--read-only` |
| `xcpc practice new <slug>` | 创建自定义单题做题目录（生成 `meta.toml`、`samples/` 与 `main.cpp`）。支持 `--title <TITLE>`、`--platform <NAME>`（默认 `custom`）、`--dir <ROOT>` 与 `--json`，遵守 `--read-only` |
| `xcpc practice list` | 按顶级目录分组列出做题目录。支持 `--dir <ROOT>`、`--group <PREFIX>`（按分组或路径前缀筛选）与 `--json` |
| `xcpc practice listen` | 启动本地 Competitive Companion 浏览器插件接收器，严格绑定 `127.0.0.1:<port>`（默认 `10043`，支持 `--port 0` 自动分配端口），收到题目后按「一题一目录」落盘 `meta.toml` 与样例而不覆盖已有 `main.cpp`。支持 `--port <PORT>`、`--dir <ROOT>`、`--once`（接收单个题目后正常退出）与 `--json`，遵守 `--read-only` |

### 2. 训练同步、笔记与信息中心

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc sync` | 增量同步已配置 Handle 的 OJ 平台及赛程日历。支持 `--platform <ID>`、`--full` |
| `xcpc sync handle <platform> [handle]` | 查看、设置或清除（`--clear`）指定 OJ 平台的账号 Handle |
| `xcpc training <status\|dashboard\|contests\|submissions\|log\|progression\|skill-set\|domain-set\|sheets\|difficulty>` | 训练看板统计、自评难度（`difficulty`）、算法技能树（含单节点与领域批量标记）、题单、里程碑成就与手动记录，详细参数参见[总览与多平台同步](../training/index.md)与[成长：技能树、题单与成就](../training/progression.md) |
| `xcpc notes <list\|show>` | 读取工作区笔记（`notes/*.md`）：`list` 支持 `--tag <标签>`、`--link <对象>`（`<类型>:<目标>`、整场 VP 的 `contest:<比赛>` 或不带类型的目标）；`show <id>` 输出单条笔记，详见[笔记](../notes/index.md) |
| `xcpc info sources <list\|add-feed\|add-nav\|add-board\|enable\|disable\|remove\|set-filter>` | 管理原生订阅源与插件信息源：`list` 支持 `--kind <TYPE>`、`--enabled-only`；`add-feed <url>` 与 `add-nav <url-or-path>` 支持 `--name <NAME>`、`--ttl <SECONDS>`；`add-board <url>` 添加原生远程榜单源（支持 `--kind <xcpcio\|clics\|srk>` 省略时自动识别、`--name`、`--ttl` 默认 3600s）；`set-filter <id>` 配置动态源关键词过滤（`--exclude`、`--include`、`--clear`）；`enable`/`disable`/`remove <id>` 控制源生命周期 |
| `xcpc info sync [--source <id>] [--force]` | 同步单个或全部已启用且受信任的信息源（原生 Feed、导航清单、榜单源、声明式源与 `info_source` 插件）；`--force` 忽略 TTL 冷却与退避窗口强制同步 |
| `xcpc info feed <list\|read\|mark-read\|star>` | 浏览与管理动态流：`list` 支持 `--source`、`--unread`、`--starred`、`--query`（全文检索）、`--limit`；`read <item-id>` 查看完整元数据与清洗后 Markdown；`mark-read <item-id> \| --all [--source <id>]`；`star <item-id> [--off]` |
| `xcpc info nav <list\|add\|remove\|pin\|unpin>` | 浏览与管理聚合导航及个人条目：`list` 支持 `--category`、`--query`、`--pinned`；`add --title <T> [--url <U>] [--copy <V>] [--copy-label <L>] [--meta <M>] [--note <N>] [--detail <D>] [--category <C>] [--desc <D>] [--tag <TAG>]`（`--url` 与 `--copy` 至少提供其一）；`remove <custom-id>`；`pin`/`unpin <entry-id>` |
| `xcpc info board <list\|show\|import-local\|clear-cache>` | 浏览与管理离线赛站榜单：`list` 支持 `--query`、`--year`、`--group <类型>`（如 `ICPC`、`省赛`）、`--source`、`--cached-only`、`--limit`；`show <contest-id>` 实时计算排名（支持 `--at <MIN>`、`--team`、`--org`、`--group`、`--rule-set <original\|icpc\|ccpc2026>`、`--no-freeze`）；`import-local <path>` 导入本地 `.srk.json`、XCPCIO/CLICS 目录或 `.zip`；`clear-cache` 清理榜单缓存（保留 VP 历史） |
| `xcpc info vp <start\|submit\|finish\|list>` | 本地 5 小时虚拟参赛（VP），全部四个子命令均要求通过 `-w <dir>` 或当前目录探测打开工作区，否则返回错误码 `no_workspace` 与退出码 `2`；`start`、`submit` 与 `finish` 要求可写工作区，在 `--read-only` 模式下返回 `read_only` 与退出码 `2`，`list` 在只读模式下仍可执行：`start <contest-id>` 发起会话（支持 `--team <NAME>`、`--no-freeze`、`--rule-set <original\|icpc\|ccpc2026>`）；`submit <session-id> <problem-label> <AC\|WA\|TLE\|MLE\|RE\|CE> [--at <MIN>]` 记录手动提交；`finish <session-id>` 揭榜锁定终榜名次/奖牌、生成建议补题顺序并把赛中 AC 的题写入工作区 `training/logs.jsonl`；`list [--contest <ID>] [--limit <N>]` 列出历史会话 |
| `xcpc info opml <import\|export> <file>` | 通过标准 OPML 2.0 XML 批量导入原生 Feed 订阅源，或导出原生 `feed_url` 源，详见[信息中心](../info/index.md) |
| `xcpc info wiki <mount\|import-pack\|list-packs\|remove\|sync\|search\|toc\|section\|pack-build\|link\|unlink>` | 离线算法百科管理与检索：`mount <local-dir> [--name <NAME>]` 挂载本地 Git 仓库（如 OI-wiki / CP-Algorithms）；`import-pack <file.kpack.tar.zst>` 导入声明式知识包；`list-packs` / `remove <pack-id>` / `sync [<pack-id>]` 维护索引；`search <query> [--pack <ID>] [--skill <NODE>] [--limit <N>]` 三层中文全文检索（每篇文档一条结果）；挂载没有 Markdown 页面的文件夹时报错 `wiki_no_markdown`，`sync <pack-id>` 遇到源目录丢失时报错 `wiki_root_missing`；`toc <doc-uid>` 与 `section <doc-uid> <section-id> [--lang <LANG>] [--no-intro] [--max-chars <N>]` 按节读取；`pack-build <source-dir> --out <DIR>` 打包并校验 64 MiB 门禁与 CC BY-SA 4.0 TASL 署名；`link <skill> <doc-uid> [--anchor <ID>] [--kind primary\|reference]` 与 `unlink <skill> <doc-uid>` 维护用户手工技能关联 |

### 3. 算法模板与团队参考手册（TRD）

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc bundle [file]` | 将本地 C++ 文件或 `--snippet <slug>` 展开为单文件自包含 C++。支持 `-I/--include-dir <DIR>`、`--compact`（去注释与空行）、`-o/--output <PATH>`、`--copy`（写入剪贴板） |
| `xcpc snippet list` | 列出 `snippets/` 中的算法模板及验证状态。支持 `--tag <TAG>`、`--status <unverified\|passed\|failed\|stale>`、`--formula-only` |
| `xcpc snippet show <slug>` | 查看算法模板详情、依赖关系、反向引用、累计短哈希与验证报告 |
| `xcpc snippet new <slug>` | 创建新算法模板。支持 `--title`、`--tag`、`--time`、`--space`、`--description`、`--formula-only` |
| `xcpc snippet delete <slug>` | 删除算法模板目录（`--yes` 跳过确认） |
| `xcpc snippet verify [slug]` | 验证单个算法模板、下游依赖（`--cascade`）或全库（`--all`）。支持 `--compiler <PATH>`、`-j/--jobs <N>`、`--force`（忽略缓存重跑）；会将验证报告写入 `.xcpc/snippet-verify/<slug>.json`，在 `--read-only` 模式下被拒绝 |
| `xcpc trd list` | 列出 `trds/` 下所有团队参考手册 |
| `xcpc trd show <id>` | 查看 TRD 章节编排、冻结状态与 preflight 诊断 |
| `xcpc trd compose <id> [SLUG...]` | 编排 TRD 章节（`--chapter "章节名:slug1,slug2"`，可重复）与元数据（`--name`、`--author`、`--date`、`--template <trd-compact\|trd-book\|...>`） |
| `xcpc trd check <id>` | 执行 TRD 依赖 preflight 与 Typst 编译检查 |
| `xcpc trd build <id>` | 编译并导出 TRD PDF，支持 `-o/--output <PATH>`、`--emit-typst <FILE>` |
| `xcpc trd render <id>` | 渲染 TRD 页面为 PNG，支持 `-o/--out <DIR>`、`--scale <F32>`、`--page <N>` |
| `xcpc trd freeze <id>` | 校验、导出 PDF 并冻结 TRD 快照；`--strict` 要求所有代码模板均已通过验证 |
| `xcpc trd unfreeze <id>` | 展示快照差异并解冻 TRD（需确认或 `--yes`） |

### 4. 工作区与题库管理

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc init [dir]` | 初始化工作区，生成 `workspace.toml`、`problems/`、`contests/`、`.gitignore`、`AGENTS.md`，保留已有 `AGENTS.md`。使用 `--example` 在空目录填充示例题目与比赛，使用 `--lang <chinese\|zh\|english\|en>` 指定示例语言（默认 `chinese`）。[外部 Skills 单独安装](./skills.md)。 |
| `xcpc list` | 列出当前工作区的全部题目与比赛（含已归档标记） |
| `xcpc show <problem\|contest> <id>` | 查看单题元数据、内容哈希与样例概况，或查看比赛页码分布与难度/标签统计 |
| `xcpc fonts` | 列出排版引擎当前可见的全部字体族与字重数量 |
| `xcpc search [QUERY...]` | 检索题库。支持 `--tag <TAG>`（可重复，要求同时满足）、`--difficulty-min <1-5>`、`--difficulty-max <1-5>`、`--platform <NAME>`、`--group <NAME>`、`--ungrouped` |
| `xcpc group list` | 列出 `workspace.toml` 声明的持久化分组及未分组题目数量 |
| `xcpc group create <name>` | 创建新分组（1–64 字符） |
| `xcpc group rename <old> <new>` | 重命名分组并同步更新所有成员题目的 `problem.toml` |
| `xcpc group delete <name>` | 删除分组（成员题目转为未分组，不删除题目文件） |
| `xcpc group reorder <GROUP...>` | 按给定完整排列重排分组顺序 |
| `xcpc problem duplicate <src> <new>` | 复制题目目录至新 slug，可选 `--title <TITLE>` |
| `xcpc problem group <GROUP> <ID...>` | 批量设置题目分组；传入 `--clear <ID...>` 批量清除分组 |
| `xcpc problem tag <ID...>` | 批量增删标签：`--add <T1,T2>`、`--remove <T1,T2>` |
| `xcpc problem difficulty <1-5> <ID...>` | 批量设置难度（1 很简单 … 5 很难）；传入 `--clear <ID...>` 批量清除 |
| `xcpc problem delete <ID...>` | 批量删除题目（自动跳过被未冻结比赛引用的题目）；`--yes` 跳过确认 |
| `xcpc problem from-url <url>` | 从外部 OJ URL 创建题目（按 `[[source]]` 自动去重），可选 `--id <SLUG>`、`--title <TITLE>` |

### 5. 题面出版、模板与组卷

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc build <problem\|contest\|problems> <ID...>` | 编译并导出 PDF（默认写入 `build/`）。支持 `--editorial`（题解册）、`--language <zh\|en>`、`--template <TEMPLATE>`、`-o/--output <PATH>`、`--emit-typst <FILE>`、`--stage <draft\|ready\|release>`（默认 `ready`）；`build problems` 额外支持 `--title <TITLE>` 与 `--cover <true\|false>` |
| `xcpc check <problem\|contest> <id>` | 执行 Typst 排版与 `xcpc-lint` 预检并输出诊断、页数与溢出页码，不写入任何文件。支持 `--editorial`、`--language <zh\|en>`、`--stage <draft\|ready\|release>`（默认 `ready`） |
| `xcpc render <problem\|contest> <id>` | 渲染页面为 PNG（默认输出至 `build/<id>/page-<n>.png`）。支持 `--editorial`、`--language <zh\|en>`、`--template <TEMPLATE>`、`-o/--out <DIR>`、`--scale <F32>`（默认 `2.0`）、`--page <N>`（1-based） |
| `xcpc template list` | 列出工作区模板（`templates/*.typ`）与内置预设种子 |
| `xcpc template schema <name>` | 查看指定工作区模板解析出的声明式 `#let schema` |
| `xcpc template add <preset> [name]` | 将内置预设（`olymp-classic`、`cnoi-classic`、`minimal`）安装至 `templates/<name>.typ` |
| `xcpc template fork <source> <new_name>` | 复制现有工作区模板（含可选伴随目录 `templates/<source>/`）为新模板，并自动改写入口文件中的相对导入前缀 |
| `xcpc template eject <target> [name]` | 将已挂载插件提供的模板弹出到工作区供本地修改：单文件插件写入 `templates/<name>.typ`，多文件插件写入 `templates/<name>/` 与入口包装文件 `templates/<name>.typ` |
| `xcpc contest compose <id> [PROBLEM_ID...]` | 创建或更新比赛题目列表（按顺序分配 `A..Z`，最多 26 题）及元数据：`--name`、`--location`、`--date`、`--author`、`--language`、`--template`、`--cover`、`--blank-pages`、`--show-metadata` |
| `xcpc contest override <contest> <label>` | 设置或清除单题元数据覆写：`--title` / `--clear-title`、`--time` / `--clear-time`、`--memory` / `--clear-memory`、`--input` / `--clear-input`、`--output` / `--clear-output`、`--show-metadata` / `--clear-show-metadata` |
| `xcpc contest freeze <id>` | 预检、导出试题册/题解册 PDF 并冻结比赛至只读快照 `contests/<id>/snapshot/`。支持 `--stage <ready\|release>`（默认 `ready`）与 `--strict`（等价于 `--stage release`，不可与 `--stage` 同时传入） |
| `xcpc contest unfreeze <id>` | 展示快照与当前题库的差异并解冻比赛（需人工确认或传入 `--yes`） |
| `xcpc contest archive <id>` | 归档比赛（标记为只读并移入归档区，与冻结状态正交） |
| `xcpc contest unarchive <id>` | 取消归档，恢复比赛原有可编辑/冻结状态 |
| `xcpc contest audit <id>` | 只读执行整场比赛验题体检（验收新鲜度、时限安全边际、数据体量、解法覆盖与 `xcpc-lint`），支持 `--markdown <PATH>` 导出报告、`--fail-on <none\|error\|warning>`（覆写比赛与工作区 `[audit]` 配置）与 `--strict`（等价于 `--fail-on warning`，不可与 `--fail-on` 同时传入）；策略未通过时退出码返回 `1` |
| `xcpc contest verify-external <id> <path>` | 零污染试跑外部验题人提交目录（单层或 `<dir>/<tester>/<prob>.cpp`），支持 `--auto-build`、`-j/--jobs <N>`、`--markdown <PATH>` |

### 6. 题目构建、导入与导出

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc package inspect <id>` | 只读查看题目构建包的文件清单（含 `grader`、`sample_grader`、`grader_headers`）、子任务配置、测试点展开与最近验收报告新鲜度 |
| `xcpc package init <id>` | 生成题目构建脚手架（不覆盖已有文件）。支持 `--grader`（函数式交互库 `grader/`）、`--sample-grader`（配合 `--grader` 生成样例交互库 `grader/sample_grader.cpp`）、`--interactive`（交互题 `interactor.cpp`，与 `--grader` 组合生成双进程模式）、`--runs <N>`（多轮通信）、`--subtasks`（OI 子任务） |
| `xcpc package build <ID...>` | 编译组件、生成校验数据并运行解法矩阵（存在 `grader/grader.cpp` 时自动联编）。支持 `--strict`（全量严格验收，含 `sample_grader_compile` 门禁；与 `--tests` 或 `--solutions` 同时传入时以退出码 `2` 拒绝）、`--sanitize`（隔离 ASan/UBSan 体检）、`--tests <LIST>`、`--solutions <LIST>`、`-j/--jobs <N>`、`--contest <CONTEST>`（按比赛覆写时限与内存限制构建，并写入比赛体检、定稿与 OJ 导出所需的 `build/contests/<CONTEST>/<label>/`） |
| `xcpc package stress <id> --gen <name>` | 有界随机对拍（支持传统题、交互题与函数式 `grader/` 联编）并将首个反例写入 `tests/stress-<n>.in`。支持 `--args <TEMPLATE>`（`{i}` / `{seed}`）、`--solutions <LIST>`、`--max-iter <N>`（默认 `100`）、`--timeout <S>`（默认 `30`） |
| `xcpc package verify-external <id> <FILE...>` | 在临时目录试跑外部 `.cpp` 解法而不改动工作区。支持 `--auto-build`、`-j/--jobs <N>`、`--markdown <PATH>` |
| `xcpc package adopt <id> <file>` | 原子化收编外部 `.cpp` 到 `solutions/` 并登记至 `problem.toml`。支持 `--name`、`--expect <V1,V2>`、`--tag <T1,T2>`、`--main` |
| `xcpc import <target> <FILE...>` | 导入外部归档：`xcpc`（原生源码题包）、`polygon` 或 `<plugin>:<importer>`。`xcpc` 与 `polygon` 导入支持 `--id <SLUG>`、`--group <NAME>`、`--no-auto-group` |
| `xcpc export <format> <problem\|contest\|problems> <ID...>` | 导出数据包：`xcpc`（原生源码题包）、`domjudge`（别名 `dj`）、`hydro`（别名 `hydrooj`）或 `<plugin>:<exporter>`。支持 `-o/--output <PATH>`、`--force`（跳过严格验收要求，仍需已构建数据）、`--with-pdf`（插件导出器附带 Base64 PDF） |

### 7. 插件、离线工具与 MCP

| 命令 | 用途与主要参数 |
| :--- | :--- |
| `xcpc plugin <list\|install\|uninstall\|enable\|disable\|trust\|export>` | 插件全生命周期管理，参见[插件生态与开发](../plugins/index.md) |
| `xcpc plugin <init\|link\|unlink\|check\|pack\|test>` | 插件开发、热重载联调、静态/沙箱检查与打包（`init --kind` 支持 `tool`、`oj`、`template`、`training-pack`、`info-source`、`knowledge-pack`，可选 `--vite` 生成 TypeScript/Vite 脚手架），参见[插件开发指南](../plugins/development.md) |
| `xcpc plugin sync-workspace [--trust]` | 按工作区 `.xcpc/profile.toml` 补装缺失的插件仓库与扩展；涉及声明可执行权限的扩展时，传入 `--trust` 自动信任 |
| `xcpc plugin repo <list\|catalog\|add\|remove>` | 管理去中心化插件仓库（`index.json`）订阅与目录检索 |
| `xcpc tool list` / `xcpc tool run <plugin>:<tool>` | 列出或无头运行已启用插件提供的离线工具，支持 `--input key=value` 与 `--input-json <JSON>` |
| `xcpc mcp` | 在 `stdin`/`stdout` 上启动 MCP 服务器（通常配合 `-w <DIR>` 与可选 `--read-only` 使用），参见[MCP 服务接入](./mcp.md) |

---

## 典型组合示例

以下示例覆盖从本地环境配置、日常刷题对拍到赛前验题与导出流水线的常见组合命令。

### 1. 本地 C++ 环境体检、预编译头与编辑器配置

```bash
# 1. 检查本地 C++ 工具链、调试器、clangd 与端口状态（无需进入工作区）
xcpc env doctor

# 2. 按当前默认编译参数构建 bits/stdc++.h.gch 预编译头缓存
xcpc env pch build

# 3. 为目标目录无损生成或更新 VS Code 与 clangd 配置
xcpc env setup --editor all --dir ./my-contest
```

### 2. 本地做题、样例运行、单文件展开与对拍

```bash
# 1. 启动本地 Competitive Companion 接收器（接收单个题目后退出）
xcpc practice listen --once

# 2. 或手动按 OJ 标识创建做题目录（不覆盖已有 main.cpp）
xcpc practice open codeforces:1999A

# 3. 进入做题目录后零参数运行样例、启用 Sanitizer 并在 AC 后展开单文件复制到剪贴板
xcpc run --sanitize
xcpc run --bundle --copy

# 4. 使用默认 main.cpp + stress/brute.cpp + stress/gen.cpp 执行对拍并自动将反例入样
xcpc stress --max-iter 200 --save-to-samples
```

### 3. 日常训练同步与补题筛选

```bash
# 同步最新提交并筛选出自评「中等」至「很难」且尚未 AC 的 Codeforces 题目
xcpc sync --platform codeforces
xcpc training submissions --by-problem --unsolved --platform codeforces --min-difficulty 3 --max-difficulty 5
```

### 4. 算法模板重构、级联验证与赛场手册定稿

```bash
# 1. 修改底层模板后，级联回归所有下游依赖
xcpc snippet verify modint --cascade

# 2. 展开单文件代码并复制到剪贴板，准备提交 OJ
xcpc bundle --snippet ntt --compact --copy

# 3. 赛前严格冻结团队参考手册（确保所有代码模板均为 passed）
xcpc trd check regional-2026
xcpc trd freeze regional-2026 --strict
```

### 5. CI 赛前验题与导出流水线

```bash
# 1. 在比赛作用域下执行严格验收，并单独运行内存体检
xcpc -w ./contest-ws package build prob-a prob-b prob-c --strict --contest icpc-2026
xcpc -w ./contest-ws package build prob-a prob-b prob-c --sanitize

# 2. 校验题面与题解排版无错误
xcpc -w ./contest-ws check contest icpc-2026 --json
xcpc -w ./contest-ws check contest icpc-2026 --editorial --json

# 3. 导出整场体检报告与 DOMjudge 数据包
xcpc -w ./contest-ws contest audit icpc-2026 --markdown ./build/audit.md
xcpc -w ./contest-ws export domjudge contest icpc-2026 -o ./build/domjudge
```
