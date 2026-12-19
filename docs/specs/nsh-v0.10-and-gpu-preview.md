# 规格：NSH v0.10 升级与单视口 Vello / `nsh-gpu` 预览渲染引擎

> 状态：**阶段一与阶段二已落地（`v0.13.0-rc.0` → `v0.13.0-rc.1` 升级 NSH `0.10.1`、重构缩放/2D 漫游手感并放开 24× 上限 → `v0.13.0-rc.2` 修复 GPU 预览零长度虚线/中文着重号渲染），待正式版 `v0.13.0` 验收后归档至 `docs/archive/specs/`**（2026-12-18 `/grill-me` 深度对齐定稿）。本规格取代此前归档并延后的 [phase-6h-vello-preview.md](../archive/specs/phase-6h-vello-preview.md)：上游 `longbridge/nsh` `v0.10.0` 已补齐 Windows D3D12↔D3D11 零拷贝 `GpuView`、Linux/macOS `GpuView`、`GpuWaker` 并与 Vello 对齐至 `wgpu 30`，所有历史阻塞点均已解除。

---

## 1. 目标与两阶段推进节奏

按「先稳底座、再切图形管线」分两个独立可验收阶段推进：

1. **阶段一：NSH `v0.10.0` 升级与精选特性接入**
   - 升级工具链与依赖至 NSH `v0.10.0`（同步 `nsh-core`/`nsh-base` `0.10.0`、`nsh-o11y` `0.4.1`、`nsh-icon` / `nsh-icon-lucide` `0.2.5`）；
   - 适配 `v0.9.0` + `v0.10.0` 破坏性变更与更严格的样式/测试校验，吃掉免费性能与内存红利（挂载/清理线性化、长 `<Each>` 加速、WebKitGTK 按需懒加载、Linux Pango 复用、Windows 隐藏回收、去 O(n²) 编辑器热路径、`quickjs-jit 0.15.0`）；
   - 顺带接入两项高收益低风险特性：**AI 伴侣 `TextView` 增量流式渲染优化（`MarkdownStream`）** 与 **`RichEditor` 原生查找替换（`prosemirror-search`）及默认右键编辑菜单核验**。
2. **阶段二：单视口 Vello + `nsh-gpu` 实时矢量预览引擎**
   - 跳过原 6H.1 的「独立 `wgpu::Device` 离屏渲染 + CPU 读回 `PIXELS` + 保留 512px 瓦片」过渡方案；
   - 先做 `Typst Frame → Vello` 转换器与 PoC 量化门控（实测对比 `vello_gpu 0.5.0` 与经典 `vello 0.12.1`，默认倾向 `vello_gpu`），达标后直接接入 `nsh-gpu` 共享设备；
   - 采用**单视口 `<GpuView>` + 透明原生 `<Scroll>`** 拓扑，覆盖全应用所有 `<PreviewCanvas>`，实现缩放/平移手势期实时矢量重绘（零糊图、零瓦片拼接），无 GPU 环境与罕见 Typst 原语统一回退现有 `PageImage` + `typst-render`。

---

## 2. 阶段一：NSH `v0.10.0` 升级与精选接入

### 2.1 版本与依赖同步

- [flake.nix](../../flake.nix)：`nsh` 版本 `0.8.1` → `0.10.0`（同步 `x86_64-linux`、`aarch64-linux`、`aarch64-darwin`、`nsh-web` SRI SHA256）。
- [Cargo.toml](../../Cargo.toml) 与 [apps/desktop/Cargo.toml](../../apps/desktop/Cargo.toml)：
  - `nsh-core = "0.10.0"`、`nsh-base = { version = "0.10.0", default-features = false }`（桌面端启用 `math` feature）；
  - `nsh-o11y = "0.4.1"`、`nsh-icon = "0.2.5"`、`nsh-icon-lucide = "0.2.5"`。
- [apps/desktop/nsh.json](../../apps/desktop/nsh.json)：同步 `"nsh-o11y": "^0.4.1"`、`"nsh-icon": "^0.2.5"`、`"nsh-icon-lucide": "^0.2.5"`。
- [.github/workflows/ci.yml](../../.github/workflows/ci.yml) 与 [.github/workflows/release.yml](../../.github/workflows/release.yml)：`NSH_VERSION: "0.10.0"`。

### 2.2 破坏性变更适配清单

经代码扫描，主要改动点：

1. **`RichEditor` `listMarker` 拆分（v0.9 #4583）**：[RichMarkdownEditor.tsx](../../apps/desktop/src/ui/editor/RichMarkdownEditor.tsx) 中的 `listMarker`（`RICH_CLASSES`、`STREAM_CLASSES`、`richStyles` 共 3 处）拆分为 `bulletMarker` 与 `orderedMarker`（`TextView` 的 `listMarker` 在 [markdown.ts](../../apps/desktop/src/ui/markdown.ts) 保持不变）。
2. **`nsh-o11y` `0.4.1` 与 Rust 侧接口核对**：检查 [DiagnosticsWindow.tsx](../../apps/desktop/src/ui/o11y/DiagnosticsWindow.tsx)、[apps/desktop/src/lib.rs](../../apps/desktop/src/lib.rs)、[apps/desktop/src/page_image.rs](../../apps/desktop/src/page_image.rs) 与 [apps/desktop/src/linux_chrome.rs](../../apps/desktop/src/linux_chrome.rs) 是否有枚举新分支或方法改名（如 `set_clipboard` 等）。
3. **更严格的样式与测试断言（v0.9/v0.10）**：通过 `nsh check` 捕获未知 Tailwind 类名或非法 CSS 数值；通过 `nsh test` 排查输入模态（`app.type`）或遮挡点击（`ERR_NSH_TEST_COVERED`）断言变化。

### 2.3 精选高收益特性接入

1. **AI 伴侣 `TextView` 增量流式渲染（`MarkdownStream`）**：
   - NSH `v0.9`/`v0.10` 的 `TextView` 在 `options={{ streaming: true }}` 下自动启用 `Incremental`（`MarkdownStream`）边界复用与流式代码块/表格/列表渲染，并新增 `streamingCaret`；
   - 优化 [AiCompanionPanel.tsx](../../apps/desktop/src/ui/ai/AiCompanionPanel.tsx) 中的 `AssistantMarkdownBlock`：稳定 `options` 与 `codeBlockActions` 回调引用，避免流式 token 到达时触发无关 prop 变更或破坏增量边界；流式进行中可选接克制的 `streamingCaret` 指示，并在 `aiCompanion.test.tsx` 补流式增长用例。
2. **`RichEditor` 原生查找替换与默认右键编辑菜单**：
   - 在 [RichMarkdownEditor.tsx](../../apps/desktop/src/ui/editor/RichMarkdownEditor.tsx) 注册 `RichEditorPlugin.search(...)`（`matchClass` / `activeMatchClass` 遵循 [design-system.md](../design-system.md) 配色语义）；
   - 新增极简内嵌查找/替换浮条组件（`FindReplaceBar.tsx`）：`Ctrl+F` 打开查找、`Ctrl+H` 展开替换，支持大小写（`Aa`）、全词（`Ab`）、正则（`.*`）、匹配计数（`tabular-nums`，如 `2 / 14`）、`Enter` / `Shift+Enter` 跳转、`替换` / `全部替换` 与 `Esc` 关闭回焦点；
   - 验证 NSH v0.9+ 内置右键编辑菜单（剪切/复制/粘贴）在笔记与题面编辑器下正常工作且不与 `TableMenu`、`BubbleMenuBar` 冲突。

### 2.4 阶段一验收

- 全量门禁：`cargo fmt --all -- --check`、`cargo clippy --workspace --exclude xcpc-desktop --all-targets -- -D warnings`、`cargo test --workspace --exclude xcpc-desktop`、`cd apps/desktop && nsh check && nsh test` 全绿；
- 实机验证（Linux）：富文本编辑查找替换、右键菜单、AI 伴侣流式长回复/代码块流畅度、诊断窗口与工作区常规操作零回归。

---

## 3. 阶段二：单视口 Vello + `nsh-gpu` 预览渲染引擎

### 3.1 架构决策：单视口 `<GpuView>` + 透明原生 `<Scroll>`

放弃「每页一个 `<GpuView>`」方案（高倍缩放时单页纹理尺寸随 `page.width * zoom * dpi` 膨胀至数千像素，易撞显存/纹理上限且令 Linux 读回卡死，多页比赛还会挂载数十个 `GpuRenderer` 实例），采用**单视口 `<GpuView>` 架构**：

```
┌─ PreviewCanvas 容器 (position: relative) ──────────────────────────┐
│  底层: <GpuPreviewView> (position: absolute; inset: 0; 恒定视口尺寸) │
│        单 GpuRenderer 实例，仅绘制落入当前视口的 1–3 页 + 纸张阴影/边框│
│  中层: <Scroll> (透明背景，内部撑起 stackHeight 高度与 panX 宽度)    │
│        承载原生滚动条、惯性滚动、滚轮/触控板捏合、拖拽平移、点击定位 │
│  顶层: 浮动 HUD 胶囊 / 错误覆盖层 / 加载指示                         │
└────────────────────────────────────────────────────────────────────┘
```

关键特性：
- **渲染目标尺寸恒定有界**：无论放大到 400% 还是 50 页比赛，GPU 纹理永远固定为可视视口大小（`viewportWidth × viewportHeight × scale`）；
- **手势期真矢量实时重绘**：捏合缩放、Ctrl+滚轮、拖拽平移与惯性滚动期间，将相机参数 `(zoom, panX, scrollY)` 直接同步给 `GpuRenderer`（支持走 `nsh-gpu` 的 `set_animated_number` 零 JS 往返），每帧直接按新 `Affine` 矩阵实时光栅化可见页，零糊图、零 512px 分块瓦片、零松手二次提交闪烁；
- **事件与唤醒**：后台 `typst::compile` 产出的新页指纹进入共享缓存后，通过 `GpuWaker::wake()` 精准触发单帧重绘，静止时 `animating() == false` 零空转；
- **冷启动首帧快照兼容**：冷启动磁盘 PNG 快照在编译就绪前可作为位图纹理直接绘入对应纸张区域，编译完成后 `waker.wake()` 无缝切换至矢量场景；
- **全覆盖所有 `<PreviewCanvas>`**：一次改造统一惠及出版工作室（单题/题解）、比赛组卷、题库连续阅读器、TRD 与算法模板预览。

### 3.2 渲染后端选型与回退策略（PoC 实测已定型）

- **PoC 实测结论（2026-12-18，Mesa Intel Arc MTL，dev profile）**：
  - **画质门控通过**：3 套 `olymp-ref`（13 页）与合成复杂矢量页自动像素比对及并排目视检查全部零缺字、零错位、零裁切错误，9.5pt 方正书宋笔画比 `typst-render` 更清晰锐利；
  - **经典 `vello 0.12.1` 全面胜出**：复杂矢量页 1.5× / 4× 视口 P95 为 **3.86ms / 3.56ms**（较 `typst-render` 的 `210ms / 1168ms` 提速 **54× / 328×**，比 `vello_gpu 0.5.0` 快 1.4–2.0×）；TRD 三栏密集代码页 4× 视口 P95 **4.72ms**（提速 **2.09×**，含 Linux 读回 7.08ms 仍稳进 120Hz 8.33ms 预算）；中文密集页 `contest-zh p03` 4× 视口 p50 **1.65ms**。
- **GPU 主后端定型为经典 `vello 0.12.1`**：
  - `vello::Scene` 是分辨率无关命令缓冲，按 `page_fingerprint` 缓存后，缩放/平移/滚动每帧只需微秒级 `append(affine)`，CPU 零条带化开销；
  - 渲染至复用中间 `Rgba8Unorm`（`STORAGE_BINDING`）纹理后，通过 `wgpu::util::TextureBlitter` 零 CPU 参与地直绘入 `GpuFrame::target`（天然兼容 Windows `Bgra8Unorm` 与 Linux `Rgba8Unorm`）；
  - 按做减法原则移除 `vello_gpu` / `glifo` 依赖，不再维护两套 Vello 后端。
- **不引入 `vello_cpu`**：遵循做减法原则，不额外维护第三套渲染器。
- **两层透明回退**：
  1. **单页罕见原语回退**：`Typst Frame → Vello` 转换器遇到彩色位图/SVG/COLR Emoji 字形、内嵌 PDF 图片等不支持原语时，中止该页矢量构建并记 `WARN` 日志，改由 `typst-render` 光栅化该页并以 `ImageBrush` 绘入同一 `<GpuView>`；
  2. **整视图无 GPU 回退**：运行环境无 GPU、设备初始化失败、无头测试或显式设置 `XCPC_PREVIEW_RENDERER=cpu` 时，`<PreviewCanvas>` 静默保持现有 `<PageImage>` + `typst-render` 管线（`GpuRenderer` 首帧通过 `GpuFrame::emit("ready", ...)` 确认接管后才隐藏 `PageImage` 并跳过 CPU 光栅化）。

### 3.3 `Typst Frame → Vello` 转换器与资源治理

- **Crate 与 Feature 隔离**：转换器与按页矢量场景缓存放在 `crates/xcpc-engine/src/vello/`，受可选 Cargo feature `vello-preview` 控制；仅 `apps/desktop`（经 `xcpc-app` feature 透传）开启，`xcpc` CLI 与 `xcpc-mcp` **不编译 Vello 与 `wgpu`**，CLI 渲染、MCP `render_page_png`、视觉回归基准与 PDF 导出继续使用 `typst-render` / `typst-pdf`。
- **原语支持矩阵**：沿用 [phase-6h-vello-preview.md §4.1](../archive/specs/phase-6h-vello-preview.md#41-原语支持矩阵)（`Group` 变换/裁剪、`Text` 轮廓字形与精确偏移、`Shape` 路径/填充/描边/虚线、`Solid`/`Gradient`/`Tiling`、PNG/JPEG/GIF/WebP 与 `resvg` SVG 图像缓存、罕见原语单页回退 `typst-render`、`Link`/`Tag` 跳过）。
- **全局共享指纹缓存与活跃挂载生命周期**：
  - Rust Core 维护跨所有 `<PreviewCanvas>` 共享的有界 LRU 矢量场景缓存（键为 `page_fingerprint(page): u128`，上限 24–32 页），编辑单页只重转指纹变化页，切换空间回看已编页面可秒出首帧；
  - `<PreviewCanvas>` 仅在 `active` 时挂载 `<GpuPreviewView>`，非活跃 Tab 卸载以释放视口级 GPU 缓冲；
  - 离开预览空闲超时后接入现有 `reclaim_memory` 链路清空矢量场景缓存与上传纹理，守住空闲内存基线。
- **界面克制与可观测性**：
  - **设置页零新增开关**，主工作区不显示渲染后端徽标；
  - 独立诊断窗口（`nsh-o11y`）展示生效预览后端（`vello-gpu` / `typst-render`）、单页场景转换耗时、单帧绘制耗时与单页回退次数；
  - 保留开发者环境变量 `XCPC_PREVIEW_RENDERER=auto|gpu|cpu`（默认 `auto`）便于 A/B 对比与排障。

### 3.4 双平台策略与前置 PoC 三项硬门控

- **双平台默认启用**：Linux（GTK4 `GdkMemoryTexture` 读回）与 Windows（D3D12↔D3D11 共享纹理零拷贝）均默认启用 `nsh-gpu` 单视口矢量路径。
- **前置 PoC 基准**：在接入主链路前，先于 `crates/xcpc-engine` 建立基准（`examples/vello_bench.rs`），覆盖三类真实负载：① `tests/fixtures/olymp-ref/contest-zh` 中文多页题面（1.5× 与 4× 局部视口）；② 复杂 CeTZ 几何/图论矢量页；③ TRD 横版三栏密集代码页。
- **三项硬门控**（全部通过方可切入桌面主链路）：

| 门控维度 | 通过标准 | 未达标时动作 |
| :--- | :--- | :--- |
| **画质** | 3 套 `olymp-ref` 基准（13 页）自动化像素回归无缺字、错位或裁切错误；9–10pt 中英文与数学公式并排目视笔画清晰不发虚 | 调整字形提示/抗锯齿或修正转换差异，达标前不合入 |
| **性能** | 复杂 CeTZ 页或高倍缩放（≥ 2.5×）光栅化 P95 相比 `typst-render` 提速 **≥ 2×**，Linux 与 Windows 连续缩放/滚动帧率不低于现有 CPU 路径 | 在 `vello_gpu` 与经典 `vello` 间按实测择优；若实测 Linux `GdkMemoryTexture` 读回在高 DPI 下拖后腿，按数据在 Linux 单独默认回退 CPU 路径并反馈上游 DMA-BUF |
| **内存与体积** | 离开工作室空闲回收后进程私有内存回归既有基线（Windows ≤ 100 MB）；`xcpc` CLI 二进制与内存零回归（不引入 `wgpu`） | 检查资源释放与活跃挂载边界，达标前不合入 |

---

## 4. 明确不做

- 不采用每页一个 `<GpuView>` 的纹理膨胀布局，也不保留独立离屏 `wgpu::Device` 读回 `PIXELS` 的过渡层（原 6H.1）。
- 不额外引入 `vello_cpu` 作为第三套渲染后端。
- 不替换现有稳定的 [reorder.ts](../../apps/desktop/src/ui/studio/reorder.ts) 列表拖拽与 `lib.rs` 文件对话框安全封装。
- 不在「设置」页面新增硬件加速或渲染后端切换开关。
- 不替换 `xcpc` CLI、`xcpc-mcp`、`scripts/olymp-regress.sh` 与 PDF 导出的 `typst-render` / `typst-pdf`。
