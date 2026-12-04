# 规格：榜单与本地 VP（Board & Local VP，Info Hub Phase 2）

> 状态：设计已对齐，排期在 [info-hub.md](./hub.md)（Phase 1：`动态 | 导航`）之后的下一阶段；后续 Phase 3 见 [info-wiki.md](./wiki.md)。  
> 关联文档：统一需求文档 [info-prd.md](./prd.md)、生态调研 [info-hub-ecosystem-research.md](../../research/info-hub-ecosystem-research.md)。

本规格在「信息」空间（[info-hub.md](./hub.md)）的基础上扩展第三个顶部分段 **`榜单`**（`动态 | 导航 | 榜单`），为 XCPC 选手提供离线优先的历年赛站榜单查阅与 5 小时本地虚拟参赛（VP）模拟赛工作台。

---

## 1. 定位与边界

### 1.1 目标

1. **离线优先的高性能看榜**：基于通用榜单模型与 XCPCIO 开放数据协议，本地缓存赛站数据后毫秒级过滤学校/队伍、查看逐题过题率、一血（First Blood）、奖牌线（金/银/铜）与单队提交时间轴。
2. **防剧透本地 VP 模拟赛**：提供独立的防剧透选赛入口，任选一场历史赛站开启 5 小时倒计时模拟赛，按当前经过时间动态重算真实赛场实时排名与各题过题数（可选还原最后 1 小时封榜），配备经典封榜窗口进度条，还原真实跟榜体感。
3. **零依赖手动记分**：置顶的本队行就是记分面板，点某题格子（或按题号键）弹出浮层一键 `+AC` / `+WA`，浮层内可改时间、删误触（按「做减法」原则移除外部 OJ 自动同步，保持轻量离线闭环）。
4. **开放源扩展、零 Core 硬编码**：Core 原生内置三套国际/社区开放榜单协议解析器——**RankLand（`.srk.json` v0.3.14，MIT）**、**XCPCIO 静态协议**（`contest_list.json` + `config.json`/`team.json`/`run.json`）与 **CLICS Contest API**（DOMjudge `/api/v4` 及本地 Contest Package）；非标准外榜（如 `rank.iccpc.cn`/CSGOJ、Codeforces Gym、QOJ、牛客）统一隔离在 QuickJS `info_source` 插件层。官方榜单目录索引（如 `rankland-index`）以插件形式按需在线拉取，**严禁将 AGPL-3.0 的 `srk-collection` 仓库数据打包进主程序本体**。
5. **与「训练」无感衔接**：VP 成绩、逐题时间轴与复盘笔记自动保存在用户全局历史中；VP 结束时赛中 AC 的题以稳定标识 `board:<contest_id>/<题号>` 静默写入当前工作区的 `training/logs.jsonl`（未打开工作区或只读时跳过），该场全部题进入「训练 → 做题」（Phase 10，见 [phase-10-training-notes-authoring.md](../phase-10-training-notes-authoring.md) §2）。
6. **VP 赛制与封榜灵活度**：「开始 VP」默认按原比赛规则并模拟封榜，旁边的「选项」菜单可切换赛制（「跟随原比赛」「ICPC / 传统 CCPC」「CCPC 2026」）与是否封榜（`usesFreeze`）；倍速与 ±5 分钟校正收在 VP 顶栏的 `⋯` 菜单里。终榜只按原比赛规则展示，不提供赛制切换与封榜态开关。

### 1.2 明确不做

- **不做赛前战力预测 / Elo 排行系统**（如 `xcpc-sight` 类的全网选手 Elo 建模，可由独立插件或外部工具承担）。
- **不做重型现场滚榜动画演出器（Resolver）**（聚焦赛后看榜分析与赛中 VP 跟榜）。
- **不替选手提交代码到外部 OJ**（VP 仅做计时、跟榜与提交状态聚合，代码提交仍在对应 OJ 或本地完成）。

---

## 2. 信息架构集成

在 [info-hub.md](./hub.md) 的「信息」空间中扩展第三个顶部分段：

- 顶部分段控件：`导航 | 动态 | 榜单`
- 「榜单」是三层全宽页面（Phase 9D-2b 改版，取代「左侧选择器 + 右侧详情」；见 [9d-convergence.md](../9d-convergence.md) §4.1）。比赛页、终榜、VP 都只在左上角有「←」，没有侧栏开关；进入这些深层页时信息顶栏右侧的「刷新 / 添加 / 管理源」隐藏，左侧四段标签保留（是否在深层页由 store 的 `boardOpenContestId` / `activeVpSessionId` 决定）。
  1. **浏览页**：按榜单源给出的树分层（`group`：类型 → 赛季 / 省份 / 学校 → 比赛，主仓不猜分类）。类型是二级标签行（`SubTabs`），顺序 `ICPC → CCPC → 省赛 → 校赛`，其余按各源自己的顺序；右侧是搜索框。正文是当前类型的分节：赛季最新在前，省份按源里的顺序（多个源的同名类型与分节合并，按各源内的相对顺序交错排列；同一场比赛不去重）。节内比赛按开赛时间倒序，按窗口宽度排 1–3 列；行内是短名（`short_title`，没有时为完整标题单行截断，完整标题放在 tooltip）、日期（分节名含年份时为 `MM-DD`，否则为完整日期），有 VP 记录时加状态（「进行中」或「VP 第 N 名」）。没有 `group` 的比赛归入「其他 › 开赛年份」。热身赛折叠进同名正式赛（同源且 id 去掉 `-warmup` 或标题去掉「热身赛」后相同），在比赛页用「正式赛 / 热身赛」切换。搜索跨所有类型，结果按「类型 › 分节」分节，此时标签行不高亮。有进行中的 VP 时顶部出现「继续 VP」行。榜单无数据时只显示空态（不渲染标签行与搜索框）。
  2. **比赛页（无剧透）**：左上角「←」与分节名，正文是完整标题、日期、时长、题数、场次切换；「开始 VP」（实色，默认值直接开赛，队名沿用上一次）、旁边「选项 ▾」（封榜、赛制）、「查看终榜」（描边）并列；下方「我的 VP」列出本场历次 VP。进入比赛页本身不加载任何结果，终榜只在点「查看终榜」后加载。
  3. **VP 专注态**：一行头部（返回、标题、`已进行 / 总时长` 计时、暂停、`⋯`、「结束」）加贴边的细进度条（封榜窗口换色）；表格上方是队伍搜索与「仅正式队」；置顶本队行的队名下写距下一奖牌线的差距，点队名可原位改名；提前结束需二次确认，到时自动结束进入复盘。从 VP 返回时回到该场的比赛页。
  4. **终榜 / 复盘共用同一张表**：只有一列 `#`：打星队显示 `*`，其余为正式排名；「仅正式队」默认打开（隐藏打星队）。单元格只用文字颜色表达状态（通过绿字、未通过红字、封榜后待定弱化色），只有一血保留实色底，「尝试次数 / 用时」写法不变。奖牌档用行首竖条与每档最后一名下方的分隔线（「金奖线 7 题 罚时 1248」）表示，不加图例，排名数字不上色；题目表头只有题号与过题数（不画气球色）。窄窗横向滚动时「排名 + 队伍」固定在左侧（左块跟随横向偏移做合成器 `translateX`，滚动后才淡入卡片底色与右侧分隔线）。终榜点队伍行在右侧抽屉看提交时间轴。复盘页 = 揭榜后的同一张表 + 一行概要（排名、奖牌、题数、罚时），补题顺序以表头序号角标标出，笔记在右侧抽屉自动保存。
  5. **保活**：首次进入「榜单」后一直挂载（隐藏而非卸载）：切到其他段再切回，回到离开时的页面与滚动位置；下一层页面叠在上一层之上，返回时上一层的滚动位置也保留；VP 计时与自动保存在隐藏时不中断。

---

## 3. 通用榜单模型与协议扩展

### 3.1 Core 通用榜单模型（扩展 `crates/xcpc-info`）

所有来源（原生 XCPCIO、本地导入、`info_source` 插件）在进入缓存前统一归一化为同一套模型：

- **`BoardContestMeta`**：`id`、`source_id`、`title`、`start_time`、`duration_seconds`（默认 18000 = 5h）、`frozen_seconds`（默认 3600 = 最后 1h）、`problem_count`、`problem_labels`（`["A", "B", ...]`）、`penalty_minutes`（默认 20）、`medals`（金/银/铜名额或比例规则）、`groups`（正式队/打星队/女队等分组）、`group`（浏览路径，至多两级，如 `["ICPC", "ICPC 2026 (51st)"]`，只来自插件索引，Core 不按标题推断）、`short_title`（分节内短名，如「西安站」）、`index_order`（在源索引里的位置，由 Core 填）。重新拉取索引时，源里已不存在且没有被 VP 引用的比赛会被清掉。
- **`BoardTeam`**：`team_id`、`name`、`organization`（学校/单位）、`members`、`groups`（如 `official` / `unofficial` / `girl`）。
- **`BoardRun`**：`run_id`、`team_id`、`problem_index`、`timestamp_seconds`（距开赛秒数）、`status`（`AC | WA | TLE | MLE | RE | CE | PENDING | REJECTED`）。

> **实时重算原则**：榜单不在存储层预计算死排名，而是由 Core 内存引擎按 `(cutoff_seconds, apply_freeze, group_filter, virtual_team_runs)` 毫秒级重算（一场 500 队 × 5000 发提交的赛事在 Rust 中全量重算耗时 `< 2ms`），天然支撑 VP 实时跟榜、封榜模拟与任意时间点拖拽回放。

### 3.2 原生三大开放协议支持

1. **RankLand（`.srk.json` v0.3.14，MIT 协议）**：支持直接导入或通过官方索引插件按需拉取公开 CDN 的 `.srk.json`；严格保留未知扩展字段，处理 `rows[].statuses` 终榜摘要态（适合快速还原 AC 节奏与奖牌线）；因 `algoux/srk-collection` 采用 AGPL-3.0，主程序绝不打包其数据文件。
2. **XCPCIO 静态协议**：支持订阅任意 XCPCIO 兼容 HTTPS 镜像（`index/contest_list.json` + `config.json`/`team.json`/`run.json`）与本地目录/ZIP 导入；因 XCPCIO 缺乏正式字段文档，编码前须直接审计 `xcpcio/board-data/python/validate_data.py` 与 2020–2026 真实样例，Rust 解析层须实现宽容反序列化（启发式秒/毫秒时间戳归一化、状态多别名折叠、`serde(untagged)` 兼容多形态奖牌与解封时间字段）。
3. **CLICS Contest API（DOMjudge `/api/v4` / Kattis / ICPC Tools CDS）**：支持标准 HTTPS 只读 REST 端点（`contests`/`problems`/`teams`/`submissions`/`judgements`/`scoreboard`）与本地 CLICS Contest Package 目录导入，覆盖高校校赛与海外赛事。

### 3.3 插件 `info_source` 扩展（`[[board_sources]]`）

在 Phase 1 的 `capabilities = ["info_source"]` 基础上增量扩展，零破坏兼容：

```toml
[[board_sources]]
id = "iccpc-rank"
name = { zh = "ICCPC 外榜", en = "ICCPC Standings" }
```

QuickJS 导出新增可选方法（复用 `[permissions].domains` 与 `pending_trust`）：

```ts
export interface InfoSourcePlugin {
  // Phase 1
  fetchInfoFeed?(ctx: InfoFeedFetchContext): InfoFeedFetchResult | Promise<InfoFeedFetchResult>;
  fetchInfoNav?(): InfoNavFetchResult | Promise<InfoNavFetchResult>;

  // Phase 2
  fetchBoardIndex?(ctx: { boardSourceId: string }): BoardIndexResult | Promise<BoardIndexResult>;
  fetchBoardContest?(ctx: { boardSourceId: string; contestId: string }): BoardContestData | Promise<BoardContestData>;
}
```

---

## 4. 存储设计（扩展 `<dataDir>/info.db`）

复用用户全局 `<dataDir>/info.db`（通过 `PRAGMA user_version` 递增迁移）：

```sql
-- 1. 赛站目录索引（轻量元数据，按需加载完整 run 数据）
CREATE TABLE board_contests (
    id                TEXT PRIMARY KEY,        -- "<source_id>::<contest_key>"
    source_id         TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    title             TEXT NOT NULL,
    year              INTEGER,
    start_time        INTEGER,
    duration_seconds  INTEGER NOT NULL DEFAULT 18000,
    frozen_seconds    INTEGER NOT NULL DEFAULT 3600,
    problem_count     INTEGER NOT NULL DEFAULT 0,
    meta_json         TEXT NOT NULL,           -- BoardContestMeta 完整 JSON（含插件给的 group / short_title 与 index_order）
    data_cached_at    INTEGER,                 -- NULL 表示仅索引、尚未下载 teams/runs
    data_blob_path    TEXT                     -- 缓存于 <dataDir>/board_cache/<hash>.json.zst（避免大 JSON 撑大 SQLite）
);

-- 2. VP 模拟赛会话与历史
CREATE TABLE vp_sessions (
    id                TEXT PRIMARY KEY,
    contest_id        TEXT NOT NULL REFERENCES board_contests(id),
    contest_title     TEXT NOT NULL,           -- 冗余保留，防上游源删除后历史丢失
    team_name         TEXT NOT NULL,
    started_at        INTEGER NOT NULL,
    ended_at          INTEGER,                 -- NULL 表示进行中
    elapsed_seconds   INTEGER NOT NULL DEFAULT 0, -- 累计有效计时（支持暂停）
    apply_freeze      INTEGER NOT NULL DEFAULT 1, -- 是否模拟最后 1h 封榜
    rule_set          TEXT NOT NULL DEFAULT 'original', -- original | icpc | ccpc2026
    final_rank        INTEGER,
    final_medal       TEXT,                    -- gold | silver | bronze | honorable | null
    solved_count      INTEGER NOT NULL DEFAULT 0,
    penalty_minutes   INTEGER NOT NULL DEFAULT 0,
    notes_md          TEXT NOT NULL DEFAULT ''
);

-- 3. VP 虚拟队提交记录（手动快捷记分落表）
CREATE TABLE vp_runs (
    id                TEXT PRIMARY KEY,
    session_id        TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
    problem_index     INTEGER NOT NULL,
    timestamp_seconds INTEGER NOT NULL,        -- 距 VP 开赛秒数
    status            TEXT NOT NULL,           -- AC | WA | TLE | MLE | RE | CE
    source            TEXT NOT NULL            -- manual
);
CREATE INDEX idx_vp_runs_session ON vp_runs(session_id, timestamp_seconds);
```

- 赛站完整 `teams` + `runs` 以压缩缓存文件存放在 `<dataDir>/board_cache/`，避免上百场赛站数据膨胀 `info.db` 体积；支持在「设置 / 源管理」中一键清理离线榜单缓存（不影响 `vp_sessions` 历史）。

---

## 5. VP 工作流与训练联动

### 5.1 VP 生命周期

1. **发起 VP**：在赛站选择器中选中任意赛站，点「开始 VP」直接开赛（默认跟随原比赛、模拟封榜，队名沿用上一次）；赛制与封榜可在「选项」菜单中改。
2. **赛中跟榜**：
   - 计时器以本地单调时钟推进，头部显示 `已进行 / 总时长`（封榜期计时换色，悬停显示剩余），下沿细进度条末段着色标出封榜窗口；支持暂停/继续，倍速（`1× / 2× / 5× / 10×`）与 `±5 分钟` 校正收在 `⋯` 菜单；
   - 榜单仅纳入 `timestamp_seconds <= elapsed_seconds` 的历史提交，虚拟队置顶高亮并实时显示当前名次与距下一奖牌线题数/罚时差；
   - **手动记分**：点置顶本队行某题格子弹出浮层（不推动布局），一键 `+AC` / `+WA`（记为当前经过时间），浮层内列出本题已有提交，可改时间或删除；键盘按题号字母打开浮层，`Enter` 记 AC，`W` 记 WA。
3. **赛后复盘与写入训练**：
   - 时间用尽自动结束，或点「结束」并确认提前结束后，自动揭榜（解除封榜、锁定最终虚拟排名与对应奖牌档位），展示逐题赛时表现与未过题按真实赛场过题率排序的「建议补题顺序」；
   - 用户可在右侧抽屉撰写复盘笔记（停止输入 1 秒或失焦后自动保存）；
   - 结束时自动把赛中 AC 的题以 `board:<contest_id>/<题号>` 写入当前工作区 `training/logs.jsonl`（静默；已是已过 / 已补的题不重复写；未打开工作区或只读时跳过），不再提供「同步到训练日志」按钮与 `sync-training` 子命令（Phase 10）。

---

## 6. CLI 与只读 MCP 扩展

### 6.1 CLI（`xcpc info board` / `xcpc info vp`）

```bash
# 榜单源与浏览
xcpc info sources add-board <xcpcio-index-url> [--name <name>]
xcpc info board list [--query <q>] [--year <y>] [--group <类型>] [--json]
xcpc info board show <contest-id> [--at <minutes>] [--team <q>] [--org <q>] [--json]
xcpc info board import-local <dir-or-zip>

# 本地 VP
xcpc info vp start <contest-id> [--team <name>] [--no-freeze] [--rule-set <original|icpc|ccpc2026>]
xcpc info vp submit <session-id> <problem-label> <AC|WA|TLE|MLE|RE|CE> [--at <minutes>]
xcpc info vp finish <session-id>   # 带可写工作区时同时写入赛中 AC
xcpc info vp list [--json]
```

### 6.2 只读 MCP 工具增量

- `info_list_boards`：检索已索引赛站列表；
- `info_get_board_summary`：查询单场赛站奖牌线、逐题过题统计与指定学校/队伍排名；
- `info_list_vp_sessions`：查询本地历史 VP 成绩与复盘笔记（供 AI 辅助赛后复盘与制定补题计划）。

---

## 7. 安全边界

- XCPCIO 远程目录与赛站数据拉取同样强制 `https://`（仅豁免本地回环地址），单场赛站数据包上限 `16 MiB`、连接超时 10s / 读取超时 30s；
- 本地 ZIP 导入强制防 Zip Slip 路径穿越与解压体积上限；
- 非标准榜单插件完全复用现有 `xcpc-plugin` 沙箱、`[permissions].domains` 白名单与 `pending_trust` 信任门。
