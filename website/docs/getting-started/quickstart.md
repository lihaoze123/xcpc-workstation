# 快速上手

你可以按照自己的主要使用场景选择下面任意一条路线，几分钟内完成初次配置并体验核心功能。

## 路线一：刷题与备赛选手（推荐日常使用）

### 1. 创建个人工作区并同步 OJ

1. 启动 **XCPC Workstation**，在欢迎页点击 **「新建工作区」** → 选择 **「刷题训练」**，挑一个空目录作为个人工作区，应用会自动进入 **训练** 空间。
2. 在训练空状态或 **「设置 → 账号」** 中填写你的 Codeforces / AtCoder Handle；如需接入洛谷、牛客竞赛或 QOJ，点击底部的 **「添加 OJ…」** 即可就地安装对应官方扩展，并按提示完成内置网页登录。
3. 验证账号后自动触发增量同步，数秒内即可在 **训练 → 总览** 看到过去一年热力图、原生难度分布与趋势、标签统计与多平台 Rating 曲线，并在 **训练 → 成长** 中查看算法技能树、三层题单与已达成的里程碑成就。
4. 在 **训练 → 提交** 中找到值得复盘的题目，点击一键 **收入题库**，即可将题面与样例落盘到本地题库写自己的复盘题解。

### 2. 开启备赛信息中心（看榜 VP、离线百科与动态）

1. 按 `Ctrl+2`（macOS 为 `⌘+2`）切换到 **信息** 空间：
   - **导航**：点击右上角 **「获取更多」** 可一键安装精选导航源，或点击 **「添加」** 维护个人常用站点与群号条目。
   - **动态**：已内置官方公告与更新日志源，你也可以点击 **「添加订阅」** 订阅任意博客或社区的 RSS / Atom / JSON Feed，支持 `j` / `k` 纯键盘阅读。
   - **榜单**：通过 **「获取更多」** 安装榜单源或直接导入本地 `.srk.json` / XCPCIO / CLICS 文件，点击任意赛站进入防剧透比赛页，随时一键 **开始 VP** 模拟 5 小时封榜赛程并在赛后同步复盘到训练日志。
   - **百科**：点击 **「获取更多」** 安装离线知识包插件，或在 **「管理知识库」** 中直挂本地 `git clone` 的 OI-wiki / CP-Algorithms 目录，即可毫秒级检索；随手记录与复盘写在「笔记」空间中，可用 `@` 关联题目、VP 与词条。

### 3. 沉淀个人算法模板与 TRD

1. 切换到 **算法库** 空间，新建常用算法模板（`snippets/`）并编写自测或绑定 Library Checker 题目自动验证。
2. 需要打印纸质参考手册时，新建一份 **团队参考手册（TRD）**，按章节编排模板并实时预览横向三栏（`trd-compact`）或书册（`trd-book`）PDF。

---

## 路线二：出题、组卷与题面出版

### 1. 用内置示例工作区 3 分钟体验

1. 启动 **XCPC Workstation**，点击 **「新建工作区」** → **「出题与排版」**，选择默认题面版式后点击 **「从示例创建」**，在空目录中释放内置示例工作区（含示例题目、Typst 排版范例、4 套完整可严格验收的题目包、2 场示例比赛、示例算法模板与 1 份 TRD）。
2. 在 **题库** 浏览分组与即时预览；点击任意题目或进入 **比赛 → `welcome-round`** 打开 **出版工作室**，修改 Markdown / 公式观察右侧毫秒级增量刷新，并导出试题册与题解册 PDF。
3. 切换到工作室的 **构建** 视图体验测试矩阵、对拍、交互题与 OI 子任务严格验收，或将整场比赛导出为无损 **XCPC 标准包（`.xcpc.zip`）**、**Hydro** 或 **DOMjudge** 数据包。

!!! tip "全局快捷键与外观定制"
    - 按 ++ctrl+k++（macOS 为 ++cmd+k++）打开命令面板，可快速跳转题目、比赛、百科（`oi:` / `cp:` / `skill:`）或输入 `>` 检索动作；按 ++ctrl+slash++ 查看完整快捷键列表。
    - 前往 **「设置 → 外观」** 可实时切换简体中文 / English 以及 **9 套内置浅/深双模式配色预设**；前往 **「设置 → 扩展」** 可统一管理全部插件。

---

## 路线三：命令行（CLI）快速走通

以下命令演示如何通过 `xcpc` CLI 同时驱动训练查询、离线百科、PDF 出版与题目验收：

```bash
# 1. 配置 OJ Handle 并同步训练数据
xcpc sync handle codeforces tourist
xcpc sync

# 2. 检索离线百科或查看本地榜单
xcpc info wiki search "线段树"
xcpc info board list

# 3. 释放内置示例工作区（加 --lang en 释放英文示例，加 --with-skills 装入官方 Skill）
xcpc init --example ./my-xcpc

# 4. 预检并构建整本试题册与题解册 PDF（输出至 my-xcpc/build/）
xcpc -w ./my-xcpc check contest welcome-round
xcpc -w ./my-xcpc build contest welcome-round
xcpc -w ./my-xcpc build contest welcome-round --editorial

# 5. 严格验收题目包并导出 XCPC 标准包 / Hydro 数据包
xcpc -w ./my-xcpc package build interval-sum --strict
xcpc -w ./my-xcpc export xcpc contest oi-mock
xcpc -w ./my-xcpc export hydro contest oi-mock
```

!!! note "工作区定位规则"
    `xcpc` 按以下优先级确定工作区根目录（以存在 `workspace.toml` 为标志）：
    1. 命令行参数 `-w <DIR>` / `--workspace <DIR>`
    2. 环境变量 `XCPC_WORKSPACE`
    3. 从当前工作目录逐级向上查找

    如果在 `./my-xcpc` 目录内执行命令，上述示例中的 `-w ./my-xcpc` 均可省略。

## 继续探索

- 了解多平台同步、技能树、题单与成就：[训练看板](../training/index.md)
- 了解导航、动态、离线看榜与本地 VP、离线算法百科：[信息中心](../info/index.md)
- 了解算法模板自动验证与 TRD 排版：[算法模板与参考手册](../templates-trd/index.md)
- 了解开放目录与多人 Git 协作命题：[工作区与开放目录](../publishing/workspace.md)
- 将 `xcpc` 接入 Claude Desktop、Cursor 或 Codex：[MCP 服务接入](../cli-mcp/mcp.md)
