---
title: 数据包导入与导出
---

# 数据包导入与导出

XCPC Workstation 原生支持无损打包与导入自有 **XCPC 标准题包**（`.xcpc.zip`），同时支持从 **Codeforces Polygon** 标准数据包（单题或整场 ZIP）导入至本地开放目录工作区，以及将通过验收的题目或整场比赛导出为 **DOMjudge** 或 **Hydro OJ** 可直接上传的最小集合 ZIP 数据包。

## XCPC 原生标准题包（`.xcpc.zip`）

XCPC 原生标准题包是面向跨工作区分享、交接与归档的**纯源码无损 ZIP 包**，根目录包含清单 `xcpc-package.toml`。单题包完整打包 `problems/<slug>/` 下的所有工作区源文件（`problem.toml`、多语言题面与题解、样例、配图、生成器、标程、校验器、检查器、交互器、Grader 与测试文件），不依赖预生成测试数据，也不要求先通过 `--strict` 验收。整场包将 `contest.toml`、比赛专属 `template.typ` / `assets/`、已冻结比赛的 `snapshot/` 以及引用的全部题目目录打包为单个自包含 `.xcpc.zip`；对于已冻结的比赛，题目源码直接从 `contests/<id>/snapshot/<label>/` 读取，而不是活引用的 `problems/<slug>/`。

打包会自动排除 `.DS_Store` 等垃圾文件并拒绝符号链接；导入时内置 Zip Slip 与解压体积上限保护，若目标题目 slug 或比赛 ID 已存在则直接拒绝且不留半成品。桌面端「导入题包」入口会自动识别 XCPC 原生包与 Polygon 压缩包。

```bash
# 打包单题（默认输出至 build/<slug>.xcpc.zip）
xcpc export xcpc problem a-plus-b -o ./dist/a-plus-b.xcpc.zip

# 打包整场比赛（单个自包含 .xcpc.zip）
xcpc export xcpc contest icpc-2026 -o ./dist/icpc-2026.xcpc.zip

# 批量打包多道题目（默认输出至 build/batch-xcpc-<YYYYMMDD-HHMMSS>/）
xcpc export xcpc problems a-plus-b tree-dp guess-number

# 导入 XCPC 原生题包（单题或整场自动识别）
xcpc import xcpc ./dist/a-plus-b.xcpc.zip
xcpc import xcpc ./dist/a-plus-b.xcpc.zip --id my-a-plus-b --group "2026 训练赛"
xcpc import xcpc ./dist/icpc-2026.xcpc.zip --no-auto-group
```

## 导入 Polygon 数据包

Polygon 导入器可将标准单题包或整场比赛 ZIP 直接转换为本地工作区结构。

### 单题与整场导入

`xcpc import polygon` 会自动识别压缩包内的 `problem.xml`（单题）或 `contest.xml`（整场），在内存中完成全部校验与转换后原子写入工作区（解析失败时不修改工作区任何文件，且内置 Zip Slip 路径穿越防护与体积/条目数上限保护）：

```bash
# 导入单题 Polygon ZIP（默认使用 problem.xml 中的 short-name 作为 slug）
xcpc import polygon './a-plus-b-12$linux.zip'

# 显式指定目标题目 slug 与所属分组
xcpc import polygon './a-plus-b-12$linux.zip' --id my-a-plus-b --group "2026 训练赛"

# 导入整场 Polygon 比赛 ZIP（自动创建所有题目与 contests/<id>/contest.toml）
xcpc import polygon ./regional-contest.zip

# 整场导入默认按比赛名称自动创建并归属分组；可覆写分组名或关闭自动分组
xcpc import polygon ./regional-contest.zip --group "ICPC 2026 区域赛"
xcpc import polygon ./regional-contest.zip --no-auto-group
```

| 参数 | 说明 |
| :--- | :--- |
| `--id <ID>` | 覆写导入后的题目 slug（单题）或比赛 ID（整场） |
| `--group <NAME>` | 将导入的题目统一归入指定的持久化分组（不存在时自动注册到 `workspace.toml`） |
| `--no-auto-group` | 仅对整场导入生效：关闭「按比赛名自动归入分组」的默认行为 |

### 自动还原的内容

导入器会尽可能完整地将 Polygon 资产映射到工作区结构。题面转换会自动解析 `statement-sections/<lang>/` 或 `statements/<lang>/problem.tex`（优先还原中英文），将 LaTeX 章节、数学公式、列表与表格转换为工作区 Markdown（`statement.zh.md` / `statement.en.md`），并保留原样例到 `samples/`。

元数据和测试资产方面，导入器还原标题、时间/内存限制、标准 Checker 名称或自定义 `checker.cpp`、`validator.cpp`、所有生成器与解法源码及其预期判定（将 Polygon 标签映射为 `main = true` 与 `AC`、`WA`、`TLE`、`MLE`、`PE` 等），并自动识别 `interactor.cpp`、`[package].runs` 多轮通信配置以及 `<groups>` 子任务与依赖关系到 `[[subtask]]`。若目标题目 slug 或比赛 ID 在工作区中已存在，导入器会直接拒绝并报错，不会覆盖已有数据。

## 导出 OJ 数据包（DOMjudge / Hydro）

验收通过后，可将单题、多题或整场比赛直接打包为 DOMjudge 或 Hydro OJ 可上传的 ZIP 数据包。

### 「动静分离」与验收哈希门控

`xcpc export` 严格遵守「动静分离」原则：**导出过程绝不编译或执行任何 C++ 代码**，而是直接打包已构建好的测试数据，并在打包前用 Typst 引擎实时编译题面 PDF 嵌入包内。普通单题读取 `problems/<slug>/` 与 `build/problems/<slug>/tests/`；所有比赛导出都从 `build/contests/<id>/<label>/tests/` 读取已构建测试数据，并将新鲜度校验限定在该比赛作用域与有效限制范围内，其中草稿比赛从 `problems/<slug>/` 读取题目源码，已冻结比赛从 `contests/<id>/snapshot/<label>/` 读取题目源码。若已冻结快照缺少评测源码或附件源文件，导出器会将其判定为旧版快照并拒绝导出，需先解冻再重新定稿。

默认情况下，导出器会先执行静态新鲜度检查，比对 `package_hash`、`verified_report.json` 与已落盘的测试数据哈希：

- 仅当题目处于 **`verified_fresh`**，即最新严格验收通过且此后文件与已构建测试数据均未改动时才允许导出。
- 导出整场比赛 `export <format> contest <id>` 时，会按比赛作用域预检场内**所有题目**，只要有一题未通过检查就整体中止，不会在磁盘留下残缺输出。
- 批量导出多题 `export <format> problems <id1> <id2> ...` 时，未通过验收或缺少测试数据的题目会被记为跳过并汇总报告，不中断其余题目的导出。
- 如确需跳过严格验收门控，可传入 `--force` 参数；即使使用 `--force`，对应作用域下仍必须已有构建好的测试数据，即单题的 `build/problems/<slug>/tests/`，或草稿与已冻结比赛的 `build/contests/<id>/<label>/tests/`。

### CLI 用法

格式名支持 `domjudge`（别名 `dj`）与 `hydro`（别名 `hydrooj`）：

```bash
# 导出单题为 DOMjudge ZIP（默认输出至 build/<slug>-domjudge.zip）
xcpc export domjudge problem a-plus-b -o ./dist/a-plus-b-dj.zip

# 导出单题为 Hydro ZIP
xcpc export hydro problem tree-dp -o ./dist/tree-dp-hydro.zip

# 导出整场比赛（输出为目录，内含按题号命名的 <Label>-<slug>.zip）
xcpc export domjudge contest icpc-2026 -o ./dist/icpc-2026-dj/

# 批量导出多个题目（未指定 -o 时输出至 build/batch-<format>-<YYYYMMDD-HHMMSS>/）
xcpc export hydro problems a-plus-b tree-dp guess-number

# 强制导出未严格验收的题目（仍需已有构建好的测试数据）
xcpc export domjudge problem a-plus-b --force
```

!!! tip "插件自定义导出器"
    `xcpc export` 与 `xcpc import` 同样支持由已启用插件提供的自定义格式（`<plugin>:<exporter>` / `<plugin>:<importer>`），可附加 `--with-pdf` 将编译好的题面 PDF 以 Base64 传给插件导出器。详见 [插件生态与开发](../plugins/index.md)。

## 导出 ZIP 内部结构对照

=== "DOMjudge（对齐 Polygon2DOMjudge）"

    ```text
    <problem>.zip
    ├── domjudge-problem.ini          # short-name、externalid、timelimit（LF 换行，不含 color）
    ├── problem.yaml                  # name、limits.memory（MiB）、validation、validator_flags
    ├── problem.pdf                   # 由当前工作区 Typst 模板实时编译的题面 PDF
    ├── data/
    │   ├── sample/                   # 自适应补零（>=100 点自动 3 位），保持字典序
    │   │   ├── 01.in
    │   │   └── 01.ans
    │   └── secret/
    │       ├── 01.in
    │       └── 01.ans
    └── output_validators/            # 仅交互题或自定义 checker.cpp 时生成
        ├── interactor/               # 或 checker/
        │   ├── interactor.cpp        # （或 checker.cpp）
        │   ├── testlib.h             # 有效 testlib.h
        │   ├── build                 # 0755 可执行编译脚本
        │   └── run                   # 0755 可执行运行封装（将 testlib 退出码映射为 42/43）
    ```

    内置 Checker 映射规则为：`wcmp`/`ncmp`/`lcmp` → `default`（`case_sensitive`）；`fcmp` → `space_change_sensitive case_sensitive`；`rcmp4`/`rcmp6`/`rcmp9` → `float_tolerance 1e-4/1e-6/1e-9`；`yesno`/`nyesno` → `default`（大小写不敏感）。

    DOMjudge 采用 ICPC 赛制：导出包含 `[[subtask]]` 的题目时会将所有隐藏测试点扁平化放入 `data/secret/` 并产出警告；交互题仅打包 `interactor.cpp`（不附带独立 Checker）；包含函数式交互库 `grader/` 时不阻断打包，并产出 `domjudge_functional_grader_unsupported` 结构化警告。

=== "Hydro OJ"

    ```text
    <problem>.zip
    ├── problem.yaml                  # title 与 tag 列表
    ├── problem_zh.md                 # 或 problem_en.md，内嵌 @[pdf](file://problem.pdf?noDisposition=1)
    ├── additional_file/
    │   ├── problem.pdf               # 由当前工作区 Typst 模板实时编译的题面 PDF
    │   ├── <name>.h                  # 函数式交互题：头文件（*.h / *.hpp）
    │   ├── sample_grader.cpp         # 函数式交互题（可选）：样例交互库
    │   └── <attachment>              # problem.toml 中 [[attachment]] 声明的选手附件
    └── testdata/
        ├── config.yaml               # type、time、memory、checker/interactor、user_extra_files 与 subtasks 配置
        ├── checker.cpp               # 非默认 Checker 或自定义 checker.cpp 时包含
        ├── interactor.cpp            # 交互题时包含
        ├── testlib.h                 # 交互题、自定义 checker.cpp，或存在题目/工作区 testlib.h 覆写的非默认内置 Checker 时包含
        ├── grader.cpp                # 函数式交互题：评测交互库（连同 *.h/*.hpp 写入 user_extra_files）
        ├── 01.in
        └── 01.out
    ```

    可在 `problem.toml` 中通过 `[[attachment]]` 声明本地交互器、示例程序、辅助工具等选手附件（或在桌面端**「数据 → 选手附件」**中直接添加、重命名与移除），导出时自动打包至 `additional_file/`。可选字段 `name` 用于指定扁平导出文件名（缺省沿用源文件 basename）；路径严格限制在题目目录内，禁止符号链接与目录，并与 `problem.pdf`、函数式交互库自动生成文件及其他附件进行重名冲突校验；修改 `[[attachment]]` 不会导致已通过严格检查的题目包失效。

    ```toml
    [[attachment]]
    file = "attachments/local_interactor.cpp"
    name = "interactor.cpp"
    ```

    若题目声明了 `[[subtask]]`，导出器会在 `testdata/config.yaml` 中完整生成 `subtasks` 列表，包含分值（`score`）、计分类型（`min`/`sum`）、前置依赖索引（`if`）与对应测试点映射（`cases`）。若存在 `grader/grader.cpp`，导出器将评测交互库与头文件写入 `testdata/` 并在 `config.yaml` 生成 `user_extra_files`（评测侧头文件自动附带受保护的 `#include "grader.cpp"` 以兼容标准 Hydro 的单文件编译），同时将未修改的头文件与可选样例交互库放入 `additional_file/` 供选手下载，并附带 `hydro_functional_grader_compile_hint` 提示（双进程模式仍保留 `type: interactive`）。

    内置 Checker 方面，`wcmp`/`ncmp`/`lcmp` 映射为 `checker_type: default`；其余内置 Checker（`fcmp`/`rcmp*`/`yesno`/`nyesno`）与自定义 `checker.cpp` 均打包为 `checker_type: testlib` 并附带对应源码。
