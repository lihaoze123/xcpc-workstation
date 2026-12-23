# 快速开始

安装应用后，选择一条适合当前场景的路线即可完成首次配置。题面、笔记、算法模板与训练日志都以纯文本 Markdown 和 TOML 保存在工作区目录中，方便用 Git 备份和协作；个人缓存、OJ 同步记录与偏好设置则独立存放在系统用户数据目录，不会混入工作区文件。

## 面向刷题与备赛选手

首次启动时，点击欢迎页的 **「快速开始」** 会直接打开默认个人工作区；如需自选目录，点击 **「打开文件夹…」**，或通过右侧下拉菜单进入 **「新建工作区…」→「刷题训练」**。训练工作区默认隐藏「出题」入口，随时可在 **「设置 → 导航」** 重新开启。

按需进入对应专题指南：

1. [训练与做题](../training/index.md)：同步 Codeforces、AtCoder 及国内 OJ 扩展记录，查看热力图、自评难度、Rating 曲线、技能树与成就。
2. [C++ 与编辑器环境配置](./cpp-environment.md) 与 [做题队列与悬浮小窗](../training/practice-workbench.md)：配置本地编译器、预编译头与 Competitive Companion 接题，使用悬浮小窗自动跑样、复制单文件代码与本地对拍。
3. [笔记](../notes/index.md)：以时间流记录思路、错题与复盘，通过 `@` 关联题目、VP、百科、技能节点与算法模板。
4. [信息中心](../info/index.md)：查看近期赛程、资源导航、RSS / Atom / JSON Feed 动态、5 小时防剧透本地 VP 与离线算法百科。
5. [算法库与手册](../templates-trd/index.md)：在日常写题中使用 `#include "snippets.h"`，提交时按需展开单文件，并验证模板或排版团队参考手册（TRD）。
6. [内置 AI 助手](../cli-mcp/builtin-ai.md) 与 [扩展安装与选手工具箱](../reference/extensions-and-tools.md)：按需启用右侧 AI 伴随面板（在 **「设置 → AI」** 关闭后隐藏全部入口）、[安装独立 CLI](./installation.md) 或管理离线工具插件。

## 面向命题人与办赛团队

为单场赛事或团队题库建立独立仓库时，点击 **「打开文件夹…」** 右侧下拉菜单选择 **「新建工作区…」→「出题与排版」**，并可在 **「设置 → 导航」** 仅保留「出题」与「算法库」。

- [工作区与开放目录](../publishing/workspace.md)：使用内置 Typst 引擎与 `olymp-classic`、`cnoi-classic`、`minimal` 模板完成题面编辑、实时预览、活引用组卷与定稿快照。
- [题目构建与数据包](../problem-build/index.md)：基于本机 `g++` / `clang++` 与 `testlib.h` 构建和验收传统、交互、通信与 OI 子任务题目，并与 `.xcpc.zip`、Polygon、DOMjudge 和 Hydro 互通数据包。

!!! note "产品边界"
    XCPC Workstation 定位为本地优先工具，不内置在线账号体系与云端实时协作服务，也不导出 LaTeX 源码。个人多设备同步与多人协同命题统一依托开放目录与 Git 完成。

## 下一步

- [下载与安装](./installation.md)：获取适合你操作系统的桌面客户端或纯 CLI 安装包。
- [C++ 与编辑器环境配置](./cpp-environment.md)：一键体检 C++ 编译器、生成 VS Code / `clangd` 与预编译头配置，并接通 Competitive Companion 浏览器接题。
- [快速上手](./quickstart.md)：按「刷题与备赛」「出题与排版」或「命令行」路线，几分钟走通核心工作流。
- [字体配置](../publishing/fonts.md)：需要出版中文题面时，了解内置字体、系统中文回退链与方正字体配置。
