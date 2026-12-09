---
title: 算法模板与参考手册概述
---

# 算法模板与参考手册

XCPC Workstation 将日常写题的算法模板库与赛前印刷的团队参考手册（TRD，Team Reference Document）收归同一套开放目录：模板源码既是写题时可直接 `#include` 预编译、自动验证并按需展开提交的真实 C++ 头文件，也是团队参考手册排版的唯一事实源，彻底消除「代码改了、手册忘了同步」的维护割裂。

![XCPC Workstation 团队参考手册工作台：左侧章节与条目大纲、中间实时 A4 排版与逐行累计校验短哈希预览、右侧信息与版式属性抽屉](../assets/images/trd.png)

## 选手日常工作流

从平时刷题写代码到赛前定稿打印，整条链路围绕同一份模板源码自动衔接：

1. **写题一行引入（`#include "snippets.h"`）**：工作区自动维护聚合头 `snippets/snippets.h`（包含 `<bits/stdc++.h>` 与全部代码模板）。把它写在解题代码的第一行即可直接调用库内所有算法模板；使用 GCC 本地跑样时，系统会将标准库与全部模板整体预编译一次，后续改题面代码无需重复解析模板。
2. **提交前按需展开为单文件**：在悬浮做题小窗点击 **「复制代码」**（或运行 `xcpc run --bundle --copy`）时，工具会按模板声明的名字只展开当前解题实际用到的模板及其传递依赖，并在本地自动编译确认无误后写入剪贴板；如需展开任意本地文件或指定模板，也可直接运行 `xcpc bundle`。
3. **三源自动验证与级联回归**：为模板挂接自测脚本（`self`）、工作区本地题库（`problem`）或 [Library Checker](https://judge.yosupo.jp/)（`library_checker`）测试源。修改底层模板（如 `modint`）后，所有下游依赖（如 `ntt`）自动标为待回归，一键即可按拓扑顺序级联重测。
4. **活引用编排与赛前印刷（TRD）**：在 **「算法库 → 手册」** 中按章节活引用模板与纯公式卡片，随时切换 `trd-compact`（横版紧凑多栏）或 `trd-book`（竖版讲义复习册），实时预览 A4 排版与 KACTL++ 逐行累计校验短哈希；赛前通过预检后一键定稿冻结，将确定版本的源码与成品 PDF 锁定至只读快照。

## 桌面端「算法库」空间

桌面端主导航提供独立的 **「算法库」** 空间，分为 **「模板」** 与 **「手册」** 两个标签页：

- **模板管理与编辑**：列表页聚焦日常高频操作，详情页将 **「复制单文件」** 作为主操作，并提供源码、依赖关系、反向引用查看与 **「运行检查」**；进入模板工作台后，可并排编辑 `code.hpp` 与 `notes.md`，查看验证明细与单条目 Typst 排版预览（含累计校验短哈希）。
- **手册编排与定稿**：在手册工作台中以活引用方式编排 `[[chapter]]` 章节与条目顺序，在右侧属性抽屉调整栏数、字号、哈希间隔与注释剥离选项；印刷前执行预检（排查缺失依赖、循环依赖、过期或失败条目），确认无误后定稿冻结至 `snapshot/`。

!!! tip "快速体验内置示例"
    使用 `xcpc init --example` 初始化示例工作区时，会自动创建包含 `modint`、`ntt`（依赖 `modint`）、`dsu` 与纯公式卡片 `number-theory-facts` 的算法模板库，以及一份示例团队参考手册 `icpc-regional`。

## 工作区目录结构

算法模板与团队参考手册分别存放在工作区根目录的 `snippets/` 与 `trds/` 下，全部为纯文本文件，便于 Git / jj 版本控制与队伍协作：

```text
<workspace>/
├── workspace.toml
├── snippets/                       # 算法模板库（每个条目一个独立目录）
│   ├── snippets.h                  # 自动维护的聚合头（含 <bits/stdc++.h> 与全部代码模板）
│   ├── modint/
│   │   ├── snippet.toml            # 标题、标签、复杂度、[[verify]] 声明
│   │   ├── code.hpp                # C++ 模板头文件（纯公式卡片可省略）
│   │   ├── notes.md                # 算法说明、公式推导与注意事项
│   │   └── test.cpp                # 自包含单元测试脚本
│   ├── ntt/
│   │   ├── snippet.toml
│   │   ├── code.hpp                # 通过 #include "modint/code.hpp" 声明依赖
│   │   ├── test.cpp
│   │   └── verify_conv.cpp         # Library Checker 或题库适配器
│   └── number-theory-facts/        # 纯公式与结论卡片（无 code.hpp）
│       ├── snippet.toml
│       └── notes.md
├── trds/                           # 团队参考手册（活引用 snippets/）
│   └── icpc-regional/
│       ├── trd.toml                # 手册元数据、模板选择、[[chapter]] 编排
│       └── snapshot/               # 定稿冻结后生成的只读快照与归档 PDF
└── .xcpc/
    └── snippet-verify/             # 运行时验证缓存（不污染模板源文件）
```

!!! info "状态与内容分离"
    算法模板的验证状态（`passed` / `stale` / `failed` / `unverified`）**不会**写入 `snippet.toml`，而是存放在 `.xcpc/snippet-verify/<slug>.json` 中，并在运行时结合当前文件与全部上游依赖的内容哈希实时派生。

## 深入阅读

- [算法模板与单文件展开](./snippets.md)：`snippets.h` 预编译与按需展开、`xcpc bundle`、依赖 DAG、`snippet.toml` 规范与 KACTL++ 累计短哈希原理。
- [三源自动验证](./verification.md)：`self` 自测、工作区 `problem` 题库验证与 `library_checker` 在线/离线验证，以及级联回归与状态流转。
- [团队参考手册（TRD）](./trd.md)：`trd.toml` 章节编排、`trd-compact` 与 `trd-book` 排版模板、印刷预检与可逆定稿冻结。
