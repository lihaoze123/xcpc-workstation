# XCPC Workstation 文档

XCPC Workstation 是本地优先的 **个人 XCPC 全流程工作站**（支持 Linux、Windows 与 macOS Apple Silicon）。涵盖多平台训练看板与算法技能树成长体系、「信息」模块（导航、动态阅读器、离线看榜与本地 VP、离线算法百科）、Living TRD 活体板子书与可验证算法库、开放目录题库与活引用组卷、与 [`polygon-chinese-template`](https://github.com/lihaoze123/polygon-chinese-template)（`olymp.sty` 中文版）版式一致的 Typst 题面出版、本地 Polygon 出题验题与 XCPC 标准包流转、混合沙箱插件生态与统一「设置 → 扩展」管理、基于 `nsh-o11y` 的独立诊断窗口，并把 Agent/MCP 作为一等用户来支持。Phase 0–9 均已落地，后续演进见 [roadmap.md](./roadmap.md)。

> 面向外部用户的中英双语产品文档站位于仓库根目录的 [`website/`](../website/)（Zensical），与本目录的内部工程/设计文档分离。

## 核心活文档

| 文档 | 内容 |
| :--- | :--- |
| [product.md](./product.md) | 产品定位、核心概念（题目 / 比赛 / 训练）、功能范围、OJ 生态互通 |
| [architecture.md](./architecture.md) | 技术栈、crate 划分、领域模型、双层存储、格式转换管线、MCP/CLI 与安全边界 |
| [statement-style.md](./statement-style.md) | 默认题面 `olymp-classic` 的基准与版式细则、字体、题解册、`xcpc-lint`、TRD、双语 |
| [design-system.md](./design-system.md) | 应用界面的信息架构、色彩/圆角/字体/动效 Token、文案克制规范与交互工艺细则 |
| [plugin-development.md](./plugin-development.md) | 插件开发指南：三种插件模式、安全与沙箱边界、CLI 工作流、`@xcpc-workstation/plugin-sdk` 与纯 Web `<WebView>` 示例 |
| [roadmap.md](./roadmap.md) | 各阶段演进路线、里程碑与待定事项 |

## 目录结构

| 目录 | 定位与内容 |
| :--- | :--- |
| [specs/](./specs/) | **活跃待实施规格**：当前正在推进或待排期的 PRD 与技术规格（[Phase 10 训练/做题/笔记与出题收敛](./specs/phase-10-training-notes-authoring.md) · [Phase 10.5 纯选手闭环修复](./specs/phase-10.5-competitor-loop-polish.md) · [Phase 10.6 全站 RichEditor 升级](./specs/phase-10.6-rich-markdown-editor.md) · [Phase 11 做题伴侣与 AI 训练搭子](./specs/phase-11-practice-companion-and-ai-coach.md) · [Phase 9D 全局 UI/UX 收敛](./specs/9d-convergence.md) · [Polygon API 导出推送](./specs/polygon-api-export.md)） |
| [specs/info/](./specs/info/) | 「信息」模块（[PRD](./specs/info/prd.md) · [Phase 1 动态与导航](./specs/info/hub.md) · [Phase 2 榜单与本地 VP](./specs/info/board-vp.md) · [Phase 3 离线算法百科](./specs/info/wiki.md) · [9A 精致度审查](./specs/info/9a-polish.md) · [9C 精致度审查](./specs/info/9c-polish.md)） |
| [specs/backlog/](./specs/backlog/) | **延后 / 概念草案**：[极简领域化 Git 与盲验流转](./specs/backlog/workspace-vcs-and-handoff.md) · [本地比赛求解器概念](./specs/backlog/local-contest-solver-concept.md) |
| [research/](./research/) | **外部生态调研报告**：[信息模块生态调研](./research/info-hub-ecosystem-research.md) · [离线算法百科生态调研](./research/info-wiki-ecosystem-research.md) |
| [archive/specs/](./archive/specs/) | **已落地历史规格归档**：Phase 3–8 已实施的功能规格、UI 精修与缺陷修复记录（只读参考） |
| [reference/](./reference/) | **v1 遗留参考材料**：只读，不迁移（详见下文） |
| [images/](./images/) | 根 [`README.md`](../README.md) 使用的产品界面截图 |

## 文档生命周期与放置约定

1. **核心活文档（`docs/*.md`）**：长期维护且路径保持稳定；架构或设计变更时同步更新对应活文档，不在 `docs/` 顶层堆放阶段性或一次性文件。
2. **新规格与归档（`docs/specs/` → `docs/archive/specs/`）**：新需求的 PRD / Spec 放入 `docs/specs/<模块>/` 或 `docs/specs/<主题>.md`；暂缓或未排期的概念草案放入 `docs/specs/backlog/`；功能正式落地验收后，将其归档至 `docs/archive/specs/` 并同步更新相对链接。
3. **调研材料（`docs/research/`）**：外部生态或技术选型调研统一沉淀到 `docs/research/`，与可执行规格分离。
4. **一次性验收截图与评审记录**：UX 实机走查截图与临时缺陷清单不提交到 `docs/` 顶层（问题修复后直接清理，依赖 `jj`/Git 历史或外部 Issue/PR 留痕）。
5. **断链校验**：新增、移动或归档文档后，运行 `python3 scripts/check-docs-links.py` 校验 `docs/`、`AGENTS.md` 与 `README.md` 中的相对链接全部有效。

## 参考材料（`reference/`）

本项目是全新产品，**不迁移 v1 的数据，也不保留 v1 的代码**。下面这些文件只用于查阅：

- `v1_lib.typ`：v1 的 Typst 题面模板，字体回退链和 i18n 词条可以参考。版式**不能**参考它，版式以 [statement-style.md](./statement-style.md#11-基准) 中的参考模板为准。
- `v1_polygon_converter.ts`：v1 的 Polygon ZIP 解析器，可以参考 Polygon XML 和 statement 的各种边界情况。
- `color_system_preview.html`：色彩 Token 与界面骨架的交互式预览，在浏览器中打开即可查看精确色板和布局克制程度。
