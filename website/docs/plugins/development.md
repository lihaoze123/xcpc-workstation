---
title: 插件开发指南
---

# 插件开发指南

如需外部 AI 助手协助开发插件，在项目目录运行 `npx skills add lihaoze123/xcpc-workstation --skill xcpc-plugin-creator`。详见[官方 Skill 指南](../cli-mcp/skills.md)。

本页是 XCPC Workstation 插件开发的**总览与 CLI 工作流中心**，覆盖 `@xcpc-workstation/plugin-sdk` 安装、`xcpc plugin` 脚手架初始化、本地热重载联调、单测校验、打包与上架流程。按插件类型查看端到端示例与 API 速查表：

| 专题指南 | 覆盖范围 |
| :--- | :--- |
| [工具插件开发](./tool-plugins.md) | 无头表单工具（Headless `tool`）、纯 Web `<WebView>` 工具、`[[tools.inputs]]`、`ToolOutputBlock`、`window.xcpc` 桥接与 `--xcpc-*` 主题变量。 |
| [排版模板插件开发](./template-plugins.md) | `template` 能力、`[[templates]]`（题面 / 题解 / 团队参考手册（TRD））、`font_dirs` 字体捆绑与 `#let render(doc)` / `#let schema` 契约。 |
| [训练成长包开发](./training-packs.md) | 零 JS 声明式 `training_pack` 能力、`[[skill_trees]]`（`preset` / `overlay`）、`[[problem_sheets]]` 题单与 `[[achievement_packs]]` 里程碑成就包。 |
| [OJ 数据源与扩展点](./oj-and-extensions.md) | `oj_source` 钩子与凭据注入、`info_source` 信息源与榜单、`knowledge_pack` 离线知识包、`commands` / `importer` / `exporter` 扩展点、`host.workspace.*`、`host.render`、`host.archive` 与 `host.crypto`。 |
| [安全边界与信任门控](./security.md) | `pending_trust` 权限模型、QuickJS 沙箱配额、三层 WebView 隔离与路径防逃逸校验。 |

> **权威 API 契约**（以仓库内 TypeScript 类型定义与 JSON Schema 为唯一事实源）：
> - QuickJS 宿主全局对象 `host` 与插件导出契约：[`packages/plugin-sdk/host.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/host.d.ts)
> - WebView 能力桥接 `window.xcpc` 与 `getXcpc()`：[`packages/plugin-sdk/ui.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/ui.d.ts)
> - Vite 单文件打包插件 `xcpcPlugin(options?)`：[`packages/plugin-sdk/vite.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/vite.d.ts)
> - `manifest.toml` JSON Schema：[`packages/plugin-sdk/manifest.schema.json`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/manifest.schema.json)

---

## 1. 安装 `@xcpc-workstation/plugin-sdk`

`@xcpc-workstation/plugin-sdk`（当前版本 `v0.5.0`）已发布至 npm，直接安装为开发依赖即可：

```bash
npm install -D @xcpc-workstation/plugin-sdk
```

使用 `xcpc plugin init <dir> --vite` 创建项目时，该依赖会自动写入 `package.json`。

`@xcpc-workstation/plugin-sdk` 提供四个子路径导出：

| 子路径 | 用途 |
| :--- | :--- |
| `@xcpc-workstation/plugin-sdk/host` | QuickJS 沙箱 `host` 全局类型与各能力模块契约（`OjSourcePlugin`、`ToolPlugin`、`CommandPlugin`、`ImporterPlugin`、`ExporterPlugin` 等）。 |
| `@xcpc-workstation/plugin-sdk/ui` | 类型化的 `window.xcpc` 桥接接口（`XcpcBridge`）与 `getXcpc()` 辅助函数。 |
| `@xcpc-workstation/plugin-sdk/vite` | 零配置 `xcpcPlugin(options?)` Vite 插件：将 WebView 界面打包为单文件自包含 IIFE `dist/ui.html`，将 `src/index.ts` 编译为 `dist/index.js` 并启用 QuickJS 禁用 API 编译期护栏，同时复制 `manifest.toml`。 |
| `@xcpc-workstation/plugin-sdk/manifest.schema.json` | 供编辑器（如 Taplo / YAML Language Server）提供 `manifest.toml` 自动补全与静态校验。 |

---

## 2. 初始化脚手架（`xcpc plugin init`）

`xcpc plugin init` 覆盖全部七种插件形态，支持**免构建（零 Node 依赖）**与 **Vite + TypeScript 工程化**两条轨道（`--kind` 支持 `tool`、`oj`、`template`、`training-pack`、`info-source`、`knowledge-pack`；其中 `tool` 同时涵盖无头表单工具与纯 Web `<WebView>` 工具）：

```bash
# 1. 免构建工具插件（默认 --kind tool；生成 manifest.toml + index.js + ui.html，
#    删除 ui_entry 与 ui.html 即可作为无头表单工具）
xcpc plugin init ./my-tool

# 2. Vite + TypeScript 工程化工具插件（自动配置 @xcpc-workstation/plugin-sdk/vite）
xcpc plugin init ./my-tool --kind tool --vite
cd ./my-tool && npm install && npm run build

# 3. OJ 数据源插件（免构建：manifest.toml + index.js；加 --vite 生成 TypeScript 工程）
xcpc plugin init ./my-oj --kind oj
xcpc plugin init ./my-oj-ts --kind oj --vite

# 4. 排版模板插件（纯声明式，零 JS，生成 manifest.toml + templates/sample.typ + assets/badge.svg）
xcpc plugin init ./my-template --kind template

# 5. 训练成长包插件（纯声明式，零 JS，生成 manifest.toml + trees/starter.toml + achievements/starter.toml）
xcpc plugin init ./my-training-pack --kind training-pack

# 6. 信息源插件（默认生成纯声明式导航包 manifest.toml + nav/starter.toml；也可扩展 [[declarative_feeds]]、QuickJS [[info_feeds]] 或 [[board_sources]]）
xcpc plugin init ./my-info-source --kind info-source

# 7. 知识包插件（纯声明式，零 JS，生成 manifest.toml + pack/pack.toml + pack/LICENSE + pack/docs/index.md）
xcpc plugin init ./my-knowledge-pack --kind knowledge-pack
```

> 在编辑器中为 `manifest.toml` 首行保留 `# yaml-language-server: $schema=./node_modules/@xcpc-workstation/plugin-sdk/manifest.schema.json`（或配合 Taplo 配置），即可获得字段补全与静态检查。

---

## 3. 本地联调、按插件热重载与单测

桌面端内置**按插件 ID 粒度**的文件监听：编辑或重建某个插件时，仅重载该插件本身，不会重置其他已打开的工具页面。

### 免构建插件

直接链接源码目录，保存 `manifest.toml`、`index.js`、`ui.html`、`.typ` 或 `.toml` 后即刻生效：

```bash
xcpc plugin link ./my-tool
```

### Vite 工程化插件

先完成首次构建，链接产物目录 `dist/`，再启动增量监听构建：

```bash
npm run build
xcpc plugin link ./dist
npm run dev   # 等价于 vite build --watch，保存即更新 dist/ 并触发桌面端热重载
```

### 放行敏感权限（`xcpc plugin trust`）

若插件声明了 `domains`、`credentials`、`workspace_read = true` 或 `workspace_write = true`，链接或安装后处于 `pending_trust` 状态，需执行一次信任确认（纯声明式 `template`、`training_pack`、`knowledge_pack` 与仅含 `[[nav_packs]]`/`[[declarative_feeds]]` 的 `info_source` 插件无需 `index.js` 且免信任弹窗；详见 [安全边界与信任门控](./security.md)）：

```bash
xcpc plugin trust my-tool
```

### 无头快速单测（`xcpc plugin test`）

无需安装或启动桌面端，即可直接在 QuickJS 沙箱中调用插件导出函数：

```bash
# 工具插件默认调用 runTool，参数为 [toolId, inputs]
xcpc plugin test ./dist runTool --args '["hello", {"text":"XCPC"}]'

# OJ 插件默认调用 verify
xcpc plugin test ./my-oj verify --args '{"handle":"tourist"}'

# 需要访问当前工作区数据时，通过 -w 指定工作区目录
xcpc -w ./my-workspace plugin test ./my-ext runCommand --args '["stats", {}]'
```

### 取消开发链接

开发完成后可取消链接（不会删除本地源码目录）：

```bash
xcpc plugin unlink my-tool
```

---

## 4. 校验与打包（`check` / `pack`）

分发前使用 `xcpc plugin check` 与 `xcpc plugin pack` 完成完整性与安全检查：

```bash
# 校验 manifest.toml、路径沙箱、QuickJS 导出契约、ui_entry、模板与训练成长包（支持 --json）
# 注意：Vite 项目应校验产物目录 dist/，而非源码根目录
xcpc plugin check ./dist

# 校验并打包为干净的分发 .zip（默认输出到父目录 <id>-<version>.zip，避免触发热重载），同时打印 SHA-256
xcpc plugin pack ./dist

# 或手动指定输出路径
xcpc plugin pack ./dist -o ./release/my-tool-0.1.0.zip
```

---

## 5. 向 `xcpc-plugins` 社区上架

1. 执行 `xcpc plugin pack ./dist`，记录生成的 `.zip` 文件与终端打印的 SHA-256 校验和；
2. 将 `.zip` 上传至你的 GitHub Release（或任何支持 HTTPS 的静态托管地址）；
3. 用户即可通过本地 `.zip` 文件或 `xcpc plugin install <path-or-id>` 安装；
4. 如希望上架至默认内置的官方索引，向 [lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins) 提交 PR，在 `registry.toml` 中登记插件元数据、HTTPS `download_url` 与 `sha256`。仓库 CI 会自动拉取安装包、校验 SHA-256 与安全规则，合并后自动更新 `index.json`。信息源插件的索引条目会带上 `provides`（`nav` / `feed` / `board`，取自 `xcpc plugin check --json` 按 manifest 推导的结果，无需手写），桌面端据此在信息各段的「获取更多」弹窗里只列出对应的插件。
