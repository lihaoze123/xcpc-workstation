---
title: 交互、通信与 OI 子任务
---

# 交互、通信与 OI 子任务

除传统题外，XCPC Workstation 原生支持基于标准输入输出（stdio）的交互题、基于 `grader/` 交互库的函数式交互题（单进程与双进程分离模式）、多轮通信题（`runs = N`）以及带依赖 DAG 与部分分的 OI 子任务评判体系。所有能力均在本地原生进程运行器中实现，开箱即用。

## stdio 交互题

### 自动识别与交互器约定

当题目目录下存在 `interactor.cpp`（或 `interactor.{17,20,23}.cpp`）时，构建引擎会自动将该题识别为**交互题**：

- 交互器使用 `testlib.h` 的 `registerInteraction(argc, argv)` 初始化，由引擎以 `interactor <input_path> <tout_path>` 启动。
- 交互题**不会**自动将 `samples/*.in` 加入测试点列表（因为题面样例通常展示交互过程示例而非隐藏输入），所有测试数据均通过 `[[test]]` 显式声明。
- 默认采用**单阶段判定**：直接由 `interactor.cpp` 的退出码与 stderr 决定最终判定（`_ok`、`_wa`、`_pe` 或 `quitp` 部分分）。
- 若在 `[package].checker` 显式配置了 Checker 或题目目录存在 `checker.cpp`，则自动启用**两阶段判定**：交互器运行结束后，引擎将交互器写入的 `<tout_path>` 交给 Checker（`checker <in> <tout> <ans>`）做二次复核。

```bash
# 快速生成交互题脚手架（包含 interactor.cpp 与交互版 solutions/std.cpp）
xcpc package init guess-number --interactive
```

### 双管道代理、ILE 死锁检测与双向日志

引擎在交互器与选手程序之间建立**两条受控代理管道**（`Interactor → Solution` 与 `Solution → Interactor`），而非直接裸连进程：

1. **精准区分 TLE 与 ILE**：
   - 运行器独立监控选手进程的 CPU 时间与双管道的最近 I/O 活跃时间戳。
   - 空闲超时阈值设为 $\min(\text{TL} + 1500\text{ms}, \text{wall\_limit})$，确保选手在合法计算耗时较长时不会误判，而一旦双方因忘记刷新缓冲区（如未 `fflush(stdout)` / `std::endl`）陷入相互等待死锁，会立即触发 **`ILE`（Idleness Limit Exceeded）** 并终止双进程。
   - 选手 CPU 时间超限则准确判定为 **`TLE`**。
2. **双向交互日志（Transcript）**：
   - 代理线程实时按行记录交互双方收发的消息内容、方向（`→` / `←`）与多轮轮次编号，采用有界首尾窗口（保留首尾各最多 30 行、单行最多 512 字符）并统计省略条数及双向总字节数，确保极端大交互量下也不会耗尽内存。
   - 发生 `WA`、`ILE` 或 `RE` 时，可在桌面端诊断面板或 CLI JSON 报告中直接回放双向交互记录，快速定位协议偏差或死锁位置。

## 函数式交互题（交互库 `grader/`）

函数式交互题中，选手不编写 `main()`，而是 `#include` 题目提供的头文件并实现约定的 C++ 接口函数，由构建引擎将评测交互库与选手源码联合编译。该能力采用**约定优于配置**设计，无需在 `problem.toml` 中新增必填字段。

### `grader/` 目录约定与自动识别

```text
problems/<slug>/
├── problem.toml
├── statement.md
├── validator.cpp
├── checker.cpp                 # 可选；单进程自定义评测器，或双进程两阶段复判
├── interactor.cpp              # 可选；与 grader/ 共存即构成双进程函数式交互
├── grader/                     # 存在 grader.cpp 即自动启用函数式联编模式
│   ├── grader.cpp              # 评测交互库（支持 grader.{17,20,23}.cpp），参与正式联编
│   ├── <name>.h                # 1..N 个头文件（*.h / *.hpp），自动加入 -I grader/
│   └── sample_grader.cpp       # 可选；样例交互库（支持 sample_grader.{17,20,23}.cpp）
└── solutions/
    └── std.cpp                 # 不含 main()，实现头文件声明的接口函数
```

- **自动识别优先级**：按 `grader/grader.cpp` → `grader/grader.20.cpp` → `grader/grader.23.cpp` → `grader/grader.17.cpp` 依次查找评测交互库（`sample_grader` 同理）；扫描 `grader/` 顶层所有 `.h` / `.hpp` 作为头文件列表。
- **不自动纳入 `samples/`**：只要存在评测交互库，引擎默认跳过 `samples/*.in` 自动加入前序测试点（与 `interactor.cpp` 一致）；如需将可执行的样例输入纳入评测，在 `[[test]]` 中显式声明。
- **零配置脚手架**：

```bash
# 单进程函数式交互脚手架（生成 grader/<slug_ident>.h、grader/grader.cpp 及函数版 std.cpp / wa.cpp）
xcpc package init guess-fn --grader

# 同时生成下发给选手本地调试的样例交互库 grader/sample_grader.cpp
xcpc package init guess-fn --grader --sample-grader

# 双进程分离式函数交互脚手架（同时生成 interactor.cpp 与充当协议代理的 grader/grader.cpp）
xcpc package init guess-dual --grader --interactive --sample-grader
```

在桌面端出版工作室「数据」模式的侧栏「题型」设置中，可通过正交控件**「提交方式」**在「完整程序」与「函数实现」间切换；启用「函数实现」后，侧栏会显示**「交互库」**入口，集中管理**评测交互库**（`grader.cpp`）、**头文件**（`*.h` / `*.hpp`）与可选的**样例交互库**（`sample_grader.cpp`）。

### 单进程与双进程正交组合

`grader/grader.cpp` 与 `interactor.cpp`、`[package].runs`、`[[subtask]]` 完全正交：

| 评测交互库（`grader/grader.cpp`） | 交互器（`interactor.cpp`） | 题型语义 | 选手进程编译产物 | 判定方式 |
| :---: | :---: | :--- | :--- | :--- |
| 无 | 无 | 传统题（`runs >= 2` 时为纯多轮串联） | `solution.cpp` | `[package].checker`（默认 `wcmp`） |
| 无 | 有 | stdio 交互题（`runs >= 2` 时为 stdio 多轮通信） | `solution.cpp` | `interactor.cpp`（可选 `checker` 二段复判） |
| **有** | **无** | **单进程函数式交互题** | `grader/grader.cpp` + `solution.cpp` | `[package].checker`（默认 `wcmp` 或自定义 `checker.cpp`） |
| **有** | **有** | **双进程分离式函数式交互题**（`runs >= 2` 时为双进程函数式通信题） | `grader/grader.cpp` + `solution.cpp` | `interactor.cpp`（可选 `checker` 二段复判），全量复用双管道代理、`ILE` 检测与双向交互日志 |

两种函数式模式均可自由叠加 `[[subtask]]` 与 `quitp` 部分分。

### 多源文件联编、头文件隔离与严格门禁

1. **独立翻译单元与头文件隔离**：
   - 引擎将评测交互库与解法作为两个独立翻译单元联合编译：`<cxx> <flags> -I <problem>/grader <grader_cpp> <solution_cpp> -o <bin>`。
   - 解法编译**仅**包含 `-I <problem>/grader`，不暴露题目根目录或内置 `testlib.h`，确保选手代码无法越权包含评测组件。
   - 若评测交互库与解法使用不同 C++ 标准后缀，联编自动取两者较高标准 `max(grader_std, solution_std)`。
2. **缓存与全链路联动**：
   - Level 1 编译缓存键纳入评测交互库、`grader/` 下全部头文件（路径与内容）与解法源码；任意头文件或交互库改动均即时失效缓存并更新 `package_hash`。
   - 有界对拍（`xcpc package stress`）、ASan/UBSan 内存检查（`--sanitize`）与外部验题人代码试跑（`verify-external`）均自动与 `grader/grader.cpp` 及 `-I grader/` 联合编译。
3. **样例交互库编译门禁（`sample_grader_compile`）**：
   - 当存在 `grader/sample_grader.cpp` 时，它**不参与**任何测试点的正式评测；但在严格验收（`--strict`）下，引擎会强制使用 `-I <problem>/grader` 将 `grader/sample_grader.cpp` 与主标程 `std` 做联合编译检查（仅校验编译链接，不执行）。
   - 若头文件接口变更后遗漏同步样例交互库，门禁将报错并阻断签发 `verified`。
4. **题面静态检查与外部 OJ 导出**：
   - `xcpc-lint` 在存在评测交互库时会发出两条非阻断提示：题面缺少实现细节/交互说明章节（若同时存在 `interactor.cpp` 则合并为一条），或 `grader/` 下缺少 `.h`/`.hpp` 头文件。
   - 导出 **Hydro** 数据包时，引擎自动将评测交互库与头文件写入 `testdata/`（并在 `testdata/config.yaml` 中生成 `user_extra_files`；评测侧头文件自动附带受保护的 `#include "grader.cpp"` 以兼容 Hydro 默认单文件编译），同时将未修改的头文件与可选样例交互库放入 `additional_file/` 供选手下载，并附带 `hydro_functional_grader_compile_hint` 提示；导出 **DOMjudge** 数据包时不阻断打包，附带 `domjudge_functional_grader_unsupported` 结构化警告。

## 多轮通信题（`runs = N`）

对于「编码器 + 解码器」或需要多次独立调用同一可执行文件的通信题，在 `problem.toml` 中声明 `runs`（$\ge 2$）：

```toml
[package]
runs = 2
```

也可通过脚手架命令直接生成：

```bash
xcpc package init encode-decode --interactive --runs 2
```

多轮通信的执行与计费规则如下：

- **轮次串联**：
  - 交互模式（存在 `interactor.cpp`）：第 $k$ 轮交互器写出的 `<tout_path>` 自动成为第 $k+1$ 轮交互器的 `<input_path>`，每轮均创建全新的选手进程，杜绝跨轮内存泄漏。
  - 非交互模式（无 `interactor.cpp`）：第 $k$ 轮选手的 `stdout` 自动重定向为第 $k+1$ 轮选手的 `stdin`。
- **累计 CPU 计时与单轮内存限制**：
  - 所有轮次的 CPU 耗时累加计算，每轮启动时剩余时间预算为 `time_limit_ms - total_cpu_ms`；一旦累计 CPU 时间超过 `time_limit_ms`，立即判定为 `TLE` 并中止后续轮次。
  - 内存限制按单轮独立考核，报告中记录所有轮次的峰值 RSS。
- **短路与得分聚合**：任意一轮返回非 `AC` 判定时立即中止后续轮次，并在诊断信息中标明出错轮次（如「第 2 轮（共 2 轮）」）；全部通过时取各轮 `score_ratio` 的最小值。

!!! warning "外部 OJ 导出说明"
    DOMjudge 与 Hydro 目前均不原生支持 Polygon 风格的多轮通信（`runs >= 2`）。导出这类题目时，系统会生成结构化警告提示，需按目标 OJ 规则手工适配。

## OI 子任务与部分分

### `[[subtask]]` 声明与 DAG 依赖

在 `problem.toml` 中通过 `[[subtask]]` 声明子任务，并在每个非样例 `[[test]]` 上通过 `subtask = "<id>"` 指定唯一归属：

```toml
[[subtask]]
id = "1"
score = 20
scoring = "min"               # 捆绑计分（默认）

[[subtask]]
id = "2"
score = 30
depends = ["1"]               # 前置依赖：必须先通过子任务 1
scoring = "min"

[[subtask]]
id = "3"
score = 50
depends = ["2"]
scoring = "sum"               # 按测试点均分计分

[[test]]
gen = "gen_tree"
args = "--n 100 --seed {i}"
repeat = 3
subtask = "1"

[[test]]
gen = "gen_tree"
args = "--n 5000 --seed {i}"
repeat = 4
subtask = "2"

[[test]]
gen = "gen_tree"
args = "--n 100000 --seed {i}"
repeat = 5
subtask = "3"
```

构建引擎在运行前会静态校验子任务配置（`subtasks` 门禁）：

- 子任务 `id` 必须非空且唯一；所有 `depends` 必须指向已声明的子任务且不能形成循环依赖（强制为有向无环图 DAG）。
- 每个声明的子任务必须至少包含 1 个测试点（禁止空子任务）。
- 当题目声明了 `[[subtask]]` 时，所有非样例测试点都必须归属到一个有效子任务（单归属原则，测试点复用通过 `depends` 表达）。
- 若所有子任务分值之和不等于 `100`，会发出警告（不阻断构建）。

### 计分策略与 `quitp` 部分分

Checker 或 Interactor 可通过 `testlib.h` 的 `quitp(ratio, ...)` 返回单点部分分（退出码 `7`，stderr 格式为 `points <ratio> [message]`，其中 `ratio` 钳位在 $[0.0, 1.0]$；`ratio > 0` 记为 `AC` 并保留比例，`ratio == 0` 记为 `WA`）。

两种子任务计分策略的计算规则如下：

| 策略（`scoring`） | 语义 | 前置依赖要求 | 子任务得分公式 |
| :--- | :--- | :--- | :--- |
| `min`（默认） | 捆绑计分 | 自身及所有传递依赖子任务的全部测试点均不得失败 | $\text{score} \times \min(\text{自身与传递依赖各点的 } \text{ratio})$；任一点非 `AC` 或 `ratio == 0` 则得 `0` |
| `sum` | 按点均分 | 所有传递依赖子任务均须获得满分（`AC` 且 `ratio == 1.0`） | 若依赖均满分，则 $\frac{\text{score}}{k} \sum_{i=1}^{k} \text{ratio}_i$（$k$ 为本子任务测试点数）；否则得 `0` |

### `validator --group` 子任务约束校验

当测试点归属于某个子任务 `subtask = "<id>"` 时，引擎调用校验器会自动传入 `--group <id>` 参数（兼容 `testlib.h` 的 `validator.group()` 接口）：

```cpp
#include "testlib.h"
#include <string>

int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    std::string grp = validator.group();
    int max_n = (grp == "1") ? 100 : (grp == "2" ? 5000 : 100000);
    int n = inf.readInt(1, max_n, "n");
    inf.readEoln();
    inf.readEof();
}
```

### 解法得分与逐子任务断言

在 OI 题目中，除了整体 `expect` 外，还可为每个解法声明总分预期（精确值或闭区间 `[min, max]`）以及逐子任务预期判定：

```toml
[solutions.std]
main = true                    # 主标程强制要求所有子任务拿满总分

[solutions.brute_n2]
score = 50                     # 精确总分断言
subtasks = { "1" = "AC", "2" = "AC", "3" = "TLE" }

[solutions.greedy_partial]
score = [20, 40]               # 闭区间总分断言
subtasks = { "1" = "AC", "2" = ["WA", "TLE"] }
```

!!! tip "子任务断言与 `expect` 的默认行为"
    对于非主标程解法，只要配置了 `score` 或 `subtasks` 且未显式填写 `expect`，引擎会自动将其整体 `expect` 默认为 `"ANY"`，避免与部分分解法的非 `AC` 整体结果冲突。
