// Cmd+K: jump anywhere (the Core's fuzzy match ranked by frecency, the open contest's
// problems by label first) and run what the context offers. It opens where the title
// bar's search pill is (both centered on the window), its field over the pill; every
// row has its icon on the left and its shortcut flush right. Jumps are recorded as visits.

import { cleanup, Clipboard, computed, effect, signal, Text, View } from "nsh";
import { Command, type CommandEntry, type CommandItem, type CommandRef } from "nsh/base";
import type { WikiSearchHitJs } from "xcpc-workstation/native";
import { t, resolveLocalized } from "./i18n";
import { hasRunningVp, runningVpSession } from "./training/vpSessionStore";
import { Kbd, TruncText } from "./kit";
import { Icon, type IconName } from "./Icon";
import { FilterEmpty } from "./layout";
import { buildPaletteItems, shortcutForSpace, type Space } from "./logic";
import { TITLE_BAR, titleBarCenterBounds } from "./TitleBar";
import { backdropTransition, CONTROL, overlayCloseMs, overlayTransform, overlayTransition, ROW } from "./tokens";
import { openDiagnosticsWindow } from "./o11y/windowManager";
import { shortcutsOpen } from "./ShortcutsModal";
import { modalBackdrop, modalShadow } from "./theme";
import { showErrorToast, showToast } from "./Toast";
import type { SnippetListPayload, TrdSummaryItem } from "./snippets/types";
import { runSnippetVerifyJob } from "./snippets/verifyJob";
import { wikiListPacks, wikiResolveSkill, wikiSearch } from "./info/wikiBridge";
import { parseWikiPalettePrefix, resolvePackIdByHint } from "./info/wikiLogic";
import {
  parseJsonReport,
  type PluginCommandAction,
  type RegisteredPluginCommand,
} from "./tools/types";
import { notesListAsync, type NotesListRequest } from "./notes/notesBridge";
import { extractNotePlainSummary, type NotesListResult } from "./notes/types";
import { openNoteById } from "./notes/notesNav";
import { aiEnabled, openAiPanelNewSession, toggleAiPanel } from "./ai/aiStore";
import { goInfo, goInfoWiki, infoSubTab, wikiManagerOpen } from "./info/infoStore";
import {
  activeSnippetStudio,
  activeTrdStudio,
  newTrdModalOpen,
  openNewSnippetModal,
  openSnippetStudio,
  openTrdStudio,
  snippetsRevision,
  snippetsSubTab,
} from "./snippets/snippetsStore";
import { preview } from "./store/bridge";
import {
  goSettings,
  goAuthoring,
  goSpace,
  paletteOpen,
  requestNewWorkspace,
  setSpaceHidden,
  authoringTab,
  navOpts,
  space,
  spaceEnabled,
  spaceHidden,
} from "./store/navigation";
import { openToolPlugin, pluginsRevision } from "./store/plugins";
import { sidebarOpen, toggleSidebar } from "./store/prefs";
import {
  archivedExpanded,
  dialog,
  importPolygon,
  openStudio,
  selectedContest,
  selectedProblem,
  studio,
  studioActions,
  unfreezeFor,
} from "./store/studio";
import { closeWorkspace, hasWorkspace, info, pickWorkspace, workspaceVersion } from "./store/workspace";
import { openVp } from "./training/trainingRouteStore";

import { FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "./tokens";
let cachedPluginCmdsRev = -1;
const cachedPluginCmdsByContext = new Map<string, RegisteredPluginCommand[]>();

function getCachedPluginCommands(rev: number, cmdContext: string): RegisteredPluginCommand[] {
  if (rev !== cachedPluginCmdsRev) {
    cachedPluginCmdsRev = rev;
    cachedPluginCmdsByContext.clear();
  }
  const hit = cachedPluginCmdsByContext.get(cmdContext);
  if (hit) return hit;
  const res = typeof preview.pluginListCommands === "function" ? preview.pluginListCommands(cmdContext) : undefined;
  const parsed = res?.ok ? (res.commands ?? []) : [];
  cachedPluginCmdsByContext.set(cmdContext, parsed);
  return parsed;
}

let cachedSnippetCatalogKey = "";
let cachedSnippetCatalogValue: { snips: SnippetListPayload["snippets"]; trds: TrdSummaryItem[] } = {
  snips: [],
  trds: [],
};

function getCachedSnippetCatalog(snipRev: number, wsVer: number) {
  const key = `${snipRev}:${wsVer}`;
  if (key === cachedSnippetCatalogKey) return cachedSnippetCatalogValue;
  const snipsRes = preview.listSnippets();
  const trdsRes = preview.listTrds();
  const snips = snipsRes.ok ? (snipsRes.data?.snippets ?? []) : [];
  const trds = trdsRes.ok ? (trdsRes.trds ?? []) : [];
  cachedSnippetCatalogKey = key;
  cachedSnippetCatalogValue = { snips, trds };
  return cachedSnippetCatalogValue;
}

type Action = {
  id: string;
  label: string;
  icon: IconName;
  category: "context" | "nav";
  keywords?: string[];
  shortcut?: string;
  run: () => void;
  when?: () => boolean;
  /** Whether this context action is directly relevant to the current space/studio in the default empty-query list. */
  contextWhen?: () => boolean;
};

function actions(): Action[] {
  const s = studioActions();
  const target = studio();
  const inStudio = !!target && !!s;
  const contest = inStudio && s!.isContest();
  const frozen = contest && s!.frozen();
  const archived = contest && s!.archived();
  // The authoring space's two tabs stand in for the old 题库 / 比赛 spaces in context matching.
  const curSpace: Space | "problems" | "contests" = space() === "authoring" ? authoringTab() : space();
  const opts = navOpts();
  const spaceShortcut = (sp: Space) =>
    inStudio || activeSnippetStudio() || activeTrdStudio() ? undefined : shortcutForSpace(sp, opts);
  const runningVp = hasRunningVp() ? runningVpSession() : null;

  const list: Action[] = [
    { id: "a:export-statements", category: "context", icon: "fileDown", label: t("palette.action.exportStatements"), keywords: ["pdf", "export", "statement", "statements", "导出", "题面册", "daochu", "timian"], run: () => s!.exportBook("statements"), when: () => inStudio },
    { id: "a:export-editorial", category: "context", icon: "fileDown", label: t("palette.action.exportEditorial"), keywords: ["pdf", "export", "editorial", "solution", "导出", "题解册", "daochu", "tijie"], run: () => s!.exportBook("editorial"), when: () => inStudio },
    { id: "a:export-xcpc", category: "context", icon: "database", label: t("palette.action.exportXcpc"), keywords: ["export", "xcpc", "native", "package", "zip", "导出", "题包", "daochu"], run: () => s!.exportOjPackage("xcpc"), when: () => inStudio },
    { id: "a:export-domjudge", category: "context", icon: "database", label: t("palette.action.exportDomjudge"), keywords: ["export", "domjudge", "dj", "oj", "package", "zip", "导出", "daochu"], run: () => s!.exportOjPackage("domjudge"), when: () => inStudio },
    { id: "a:export-hydro", category: "context", icon: "database", label: t("palette.action.exportHydro"), keywords: ["export", "hydro", "hydrooj", "oj", "package", "zip", "导出", "daochu"], run: () => s!.exportOjPackage("hydro"), when: () => inStudio },
    { id: "a:import-polygon", category: "context", icon: "folderOpen", label: t("palette.action.importPolygon"), keywords: ["import", "xcpc", "polygon", "zip", "package", "导入", "题包", "压缩包", "daoru"], run: () => void importPolygon(), when: () => hasWorkspace() && !info().readOnly, contextWhen: () => !inStudio && curSpace === "problems" },
    {
      id: "a:copy-markdown-samples",
      category: "context",
      icon: "copy",
      label: t("palette.action.copyMarkdownWithSamples"),
      keywords: ["copy", "markdown", "md", "samples", "复制", "样例", "fuzhi", "yangli"],
      run: () => {
        if (inStudio) {
          s!.copyMarkdownWithSamples();
          return;
        }
        const id = selectedProblem();
        if (!id) return;
        try {
          void Clipboard.writeText(preview.exportMarkdownWithSamples(id, null));
        } catch {
          // Ignore clipboard/load errors outside studio.
        }
      },
      when: () => (inStudio ? s!.hasAssets() : !!selectedProblem()),
      contextWhen: () => inStudio || curSpace === "problems",
    },
    { id: "a:reveal", category: "context", icon: "folderOpen", label: t("palette.action.reveal"), keywords: ["reveal", "folder", "finder", "explorer", "文件夹", "显示", "wenjianjia"], run: () => s!.reveal(), when: () => inStudio },
    { id: "a:tab-statement", category: "context", icon: "fileText", label: t("palette.action.tabStatement"), keywords: ["statement", "tab", "题面", "timian"], shortcut: "alt+1", run: () => s!.setTab("statement"), when: () => inStudio },
    { id: "a:tab-samples", category: "context", icon: "table", label: t("palette.action.tabSamples"), keywords: ["samples", "sample", "tab", "样例", "yangli"], shortcut: "alt+2", run: () => s!.setTab("samples"), when: () => inStudio },
    { id: "a:tab-editorial", category: "context", icon: "filePenLine", label: t("palette.action.tabEditorial"), keywords: ["editorial", "solution", "tab", "题解", "tijie"], shortcut: "alt+3", run: () => s!.setTab("editorial"), when: () => inStudio },
    { id: "a:tab-build", category: "context", icon: "database", label: t("palette.action.tabBuild"), keywords: ["build", "judge", "package", "check", "authoring", "出题", "数据", "检查", "chuti", "shuju", "jiancha"], shortcut: "alt+4", run: () => s!.setTab("build"), when: () => inStudio },
    { id: "a:sanitize-problem", category: "context", icon: "shieldCheck", label: t("palette.action.sanitizeProblem"), keywords: ["sanitize", "asan", "ubsan", "ub", "内存检查", "jiancha"], run: () => s!.runSanitize(), when: () => inStudio && !contest && s!.hasPackage() && !info().readOnly },
    {
      id: "a:contest-check",
      category: "context",
      icon: "shieldCheck",
      label: t("palette.action.contestCheck"),
      keywords: ["check", "audit", "contest", "检查", "比赛", "jiancha"],
      run: () => {
        if (contest) s!.checkContest();
        else {
          const cid = selectedContest();
          if (cid) openStudio({ target: "contest", id: cid });
        }
      },
      when: () => contest || (!inStudio && !!selectedContest()),
      contextWhen: () => contest || (!inStudio && curSpace === "contests"),
    },
    { id: "a:init-package", category: "context", icon: "plus", label: t("palette.action.initPackage"), keywords: ["package", "init", "scaffold", "polygon", "题目包", "脚手架", "初始化", "chushihua"], run: () => s!.initPackage(), when: () => inStudio && !contest && !s!.hasPackage() && !info().readOnly },
    { id: "a:inspector", category: "context", icon: "panelRight", label: t("palette.action.properties"), keywords: ["properties", "inspector", "layout", "属性", "版式", "shuxing"], shortcut: "mod+shift+i", run: () => s!.toggleInspector(), when: () => inStudio },
    { id: "a:assets", category: "context", icon: "image", label: t("palette.action.assets"), keywords: ["assets", "image", "gallery", "pic", "素材", "图片", "sucai", "tupian"], run: () => s!.openAssets(), when: () => inStudio && s!.hasAssets() },
    { id: "a:freeze", category: "context", icon: "stamp", label: t("palette.action.finalize"), keywords: ["finalize", "freeze", "lock", "定稿", "冻结", "dinggao"], run: () => s!.freeze(), when: () => contest && !frozen && !archived },
    { id: "a:unfreeze", category: "context", icon: "lockOpen", label: t("palette.action.reopen"), keywords: ["reopen", "unfreeze", "unlock", "重新编辑", "解冻", "chongxin"], run: () => unfreezeFor.set(target!.id), when: () => contest && !!frozen && !archived },
    {
      id: "a:add-to-contest",
      category: "context",
      icon: "listPlus",
      label: t("palette.action.addToContest"),
      keywords: ["add", "contest", "加入", "比赛", "jiaru", "bisai"],
      run: () => {
        const id = target?.target === "problem" ? target.id : selectedProblem();
        if (id) dialog.set({ kind: "addToContest", problemId: id });
      },
      when: () => (target ? target.target === "problem" : !!selectedProblem()),
      contextWhen: () => target?.target === "problem" || (!inStudio && curSpace === "problems"),
    },
    {
      id: "a:new-problem",
      category: "context",
      icon: "plus",
      label: t("palette.action.newProblem"),
      keywords: ["new", "problem", "create", "新建", "题目", "xinjian", "timu"],
      shortcut: "mod+n",
      run: () => dialog.set({ kind: "newProblem", addTo: contest && !frozen && !archived ? target!.id : undefined }),
      when: () => hasWorkspace() && spaceEnabled("authoring"),
      contextWhen: () => inStudio || curSpace === "problems" || curSpace === "contests",
    },
    {
      id: "a:new-contest",
      category: "context",
      icon: "plus",
      label: t("palette.action.newContest"),
      keywords: ["new", "contest", "create", "新建", "比赛", "xinjian", "bisai"],
      shortcut: "mod+shift+n",
      run: () => dialog.set({ kind: "newContest" }),
      when: () => hasWorkspace() && spaceEnabled("authoring"),
      contextWhen: () => !inStudio && curSpace === "contests",
    },
    { id: "a:new-group", category: "context", icon: "folderPlus", label: t("palette.action.newGroup"), keywords: ["new", "group", "folder", "create", "新建", "分组", "xinjian", "fenzu"], run: () => dialog.set({ kind: "newGroup" }), when: () => hasWorkspace() && !info().readOnly, contextWhen: () => !inStudio && curSpace === "problems" },
    {
      id: "a:toggle-group-sidebar",
      category: "context",
      icon: "panelLeft",
      label: sidebarOpen("library") ? t("palette.action.hideGroupSidebar") : t("palette.action.showGroupSidebar"),
      keywords: ["group", "sidebar", "panel", "toggle", "分组", "侧栏", "显示", "隐藏", "fenzu", "celan"],
      run: () => toggleSidebar("library"),
      when: () => hasWorkspace() && !inStudio && curSpace === "problems",
    },
    {
      id: "a:new-snippet",
      category: "context",
      icon: "plus",
      label: t("snippets.newSnippet"),
      keywords: ["new", "snippet", "algorithm", "新建", "算法", "算法库", "suanfa"],
      run: () => {
        goSpace("snippets");
        snippetsSubTab.set("library");
        openNewSnippetModal();
      },
      when: () => hasWorkspace() && spaceEnabled("snippets") && !info().readOnly,
      contextWhen: () => !inStudio && curSpace === "snippets",
    },
    {
      id: "a:new-trd",
      category: "context",
      icon: "plus",
      label: t("snippets.newTrd"),
      keywords: ["new", "trd", "handbook", "新建", "模板册", "mobance"],
      run: () => {
        goSpace("snippets");
        snippetsSubTab.set("trds");
        newTrdModalOpen.set(true);
      },
      when: () => hasWorkspace() && spaceEnabled("snippets") && !info().readOnly,
      contextWhen: () => !inStudio && curSpace === "snippets",
    },
    {
      id: "a:verify-all-snippets",
      category: "context",
      icon: "shieldCheck",
      label: t("palette.action.checkAllSnippets"),
      keywords: ["check", "snippet", "all", "检查", "全部算法", "jiancha"],
      run: () => {
        if (runSnippetVerifyJob({ mode: "all", slug: null, force: false })) {
          showToast({ tone: "info", text: t("snippets.action.verifying") });
        }
      },
      when: () => hasWorkspace() && spaceEnabled("snippets"),
      contextWhen: () => !inStudio && curSpace === "snippets",
    },
    // ── Navigation / Jump actions ────────────────────────────────────────────
    ...(runningVp
      ? [
          {
            id: "a:resume-vp",
            category: "nav" as const,
            icon: "trophy" as const,
            label: t("palette.action.resumeVp", { name: runningVp.contestTitle || runningVp.contestId }),
            keywords: ["vp", "virtual", "resume", "continue", "board", "standings", "继续", "模拟赛", "榜单", runningVp.contestTitle || "", runningVp.contestId],
            run: () => openVp(runningVp.id),
          },
        ]
      : []),
    { id: "a:space-training", category: "nav", icon: "activity", label: t("space.training"), keywords: ["training", "dashboard", "calendar", "submissions", "训练", "看板", "xunlian"], shortcut: spaceShortcut("training"), run: () => goSpace("training"), when: () => hasWorkspace() && spaceEnabled("training") },
    { id: "a:space-notes", category: "nav", icon: "notebookPen", label: t("space.notes"), keywords: ["notes", "memo", "journal", "笔记", "复盘", "biji"], shortcut: spaceShortcut("notes"), run: () => goSpace("notes"), when: () => hasWorkspace() && spaceEnabled("notes") },
    { id: "a:space-info", category: "nav", icon: "compass", label: t("space.info"), keywords: ["info", "feed", "rss", "directory", "nav", "信息", "动态", "导航", "xinxi", "dongtai", "daohang"], shortcut: spaceShortcut("info"), run: () => goSpace("info"), when: () => spaceEnabled("info") },
    { id: "a:info-wiki", category: "nav", icon: "bookOpen", label: t("palette.action.infoWiki"), keywords: ["info", "wiki", "oi-wiki", "cp-algorithms", "knowledge", "百科", "算法百科", "baike"], run: () => goInfo("wiki"), when: () => spaceEnabled("info") },
    { id: "a:info-board", category: "nav", icon: "trophy", label: t("palette.action.infoBoard"), keywords: ["info", "board", "standings", "vp", "xcpcio", "srk", "榜单", "模拟赛", "bangdan"], run: () => goInfo("board"), when: () => spaceEnabled("info") },
    { id: "a:info-nav", category: "nav", icon: "compass", label: t("palette.action.infoNav"), keywords: ["info", "nav", "directory", "links", "bookmark", "信息", "导航", "链接", "daohang"], run: () => goInfo("nav"), when: () => spaceEnabled("info") },
    { id: "a:info-feed", category: "nav", icon: "rss", label: t("palette.action.infoFeed"), keywords: ["info", "feed", "rss", "news", "blog", "信息", "动态", "订阅", "dongtai"], run: () => goInfo("feed"), when: () => spaceEnabled("info") },
    { id: "a:space-snippets", category: "nav", icon: "codeXml", label: t("space.snippets"), keywords: ["snippets", "trd", "algorithms", "算法库", "模板册", "suanfaku"], shortcut: spaceShortcut("snippets"), run: () => goSpace("snippets"), when: () => hasWorkspace() && spaceEnabled("snippets") },
    { id: "a:space-problems", category: "nav", icon: "libraryBig", label: t("authoring.tab.problems"), keywords: ["problems", "library", "authoring", "题库", "出题", "tiku"], run: () => goAuthoring("problems"), when: () => hasWorkspace() && spaceEnabled("authoring") },
    { id: "a:space-contests", category: "nav", icon: "trophy", label: t("authoring.tab.contests"), keywords: ["contests", "authoring", "比赛", "出题", "bisai"], run: () => goAuthoring("contests"), when: () => hasWorkspace() && spaceEnabled("authoring") },
    {
      id: "a:enable-authoring",
      category: "nav",
      icon: "libraryBig",
      label: t("palette.action.enableAuthoring"),
      keywords: ["authoring", "problems", "contests", "show", "enable", "出题", "题库", "比赛", "显示", "开启", "chuti"],
      run: () => {
        setSpaceHidden("authoring", false);
        goAuthoring("problems");
      },
      when: () => hasWorkspace() && spaceHidden("authoring"),
    },
    // Source actions belong to 导航 / 动态 / 榜单, 「管理知识库」 to 百科 (Phase 9D §4.5); run from the
    // other segment (found by a query), they switch to where they act.
    { id: "a:info-refresh", category: "context", icon: "refreshCw", label: t("palette.action.infoRefresh"), keywords: ["info", "refresh", "sync", "feed", "刷新", "信息源", "同步", "shuaxin"], run: () => goInfo(infoSubTab() === "wiki" || infoSubTab() === "schedule" ? "nav" : undefined, { triggerSync: true }), when: () => spaceEnabled("info"), contextWhen: () => !inStudio && curSpace === "info" && infoSubTab() !== "wiki" && infoSubTab() !== "schedule" },
    { id: "a:info-manage-sources", category: "context", icon: "slidersHorizontal", label: t("palette.action.infoManageSources"), keywords: ["info", "source", "sources", "rss", "opml", "manage", "管理", "信息源", "订阅源", "guanli"], run: () => goInfo(infoSubTab() === "wiki" || infoSubTab() === "schedule" ? "nav" : undefined, { openSourceManager: true }), when: () => spaceEnabled("info"), contextWhen: () => !inStudio && curSpace === "info" && infoSubTab() !== "wiki" && infoSubTab() !== "schedule" },
    { id: "a:info-manage-wiki", category: "context", icon: "slidersHorizontal", label: t("palette.action.infoManageWiki"), keywords: ["info", "wiki", "knowledge", "pack", "library", "manage", "百科", "知识库", "知识包", "管理", "guanli", "zhishiku"], run: () => { goInfo("wiki"); wikiManagerOpen.set(true); }, when: () => spaceEnabled("info"), contextWhen: () => !inStudio && curSpace === "info" && infoSubTab() === "wiki" },
    { id: "a:space-tools", category: "nav", icon: "wrench", label: t("space.tools"), keywords: ["tools", "toolbox", "plugin", "extension", "工具", "扩展", "插件", "gongju"], shortcut: spaceShortcut("tools"), run: () => goSpace("tools"), when: () => spaceEnabled("tools") },
    { id: "a:space-settings", category: "nav", icon: "settings", label: t("space.settings"), keywords: ["settings", "preferences", "设置", "shezhi"], shortcut: spaceShortcut("settings"), run: () => goSpace("settings") },
    { id: "a:navigation", category: "nav", icon: "panelLeft", label: t("palette.action.navigation"), keywords: ["navigation", "sidebar", "nav", "导航", "侧栏", "daohang", "celan"], run: () => goSettings("navigation") },
    { id: "a:appearance", category: "nav", icon: "palette", label: t("palette.action.appearance"), keywords: ["appearance", "theme", "dark", "light", "language", "sidebar", "nav", "外观", "主题", "语言", "侧栏", "导航", "waiguan", "yuyan", "celan"], run: () => goSettings("appearance") },
    { id: "a:editor", category: "nav", icon: "squareCode", label: t("palette.action.editorSettings"), keywords: ["editor", "font", "ligature", "编辑器", "字号", "行高", "连字", "bianjiqi"], run: () => goSettings("appearance") },
    { id: "a:toolchain", category: "nav", icon: "terminal", label: t("palette.action.toolchain"), keywords: ["toolchain", "compiler", "g++", "clang++", "cxx", "编译器", "工具链", "bianyiqi"], run: () => goSettings("toolchain") },
    { id: "a:ai-settings", category: "nav", icon: "bot", label: t("palette.action.aiSettings"), keywords: ["ai", "agent", "llm", "model", "provider", "openai", "deepseek", "助手", "模型", "zhushou", "moxing"], run: () => goSettings("ai"), when: () => aiEnabled() },
    { id: "a:toggle-ai", category: "nav", icon: "bot", label: t("palette.action.toggleAi"), keywords: ["ai", "agent", "chat", "assistant", "panel", "助手", "面板", "zhushou"], shortcut: "mod+j", run: () => toggleAiPanel(), when: () => aiEnabled() },
    { id: "a:new-ai-session", category: "nav", icon: "plus", label: t("palette.action.newAiSession"), keywords: ["ai", "new", "chat", "session", "新建", "对话", "助手"], run: () => openAiPanelNewSession(), when: () => aiEnabled() },
    { id: "a:shortcuts", category: "nav", icon: "code", label: t("palette.action.shortcuts"), keywords: ["shortcut", "shortcuts", "key", "help", "快捷键", "kuaijiejian"], shortcut: "mod+/", run: () => shortcutsOpen.set(true) },
    { id: "a:about", category: "nav", icon: "fileText", label: t("palette.action.about"), keywords: ["about", "version", "update", "关于", "版本", "更新", "guanyu"], run: () => goSettings("about") },
    { id: "a:diagnostics", category: "nav", icon: "activity", label: t("palette.action.diagnostics"), keywords: ["o11y", "diagnostics", "perf", "trace", "metrics", "logs", "诊断", "性能", "监控", "日志", "zhenduan", "xingneng"], shortcut: "ctrl+shift+d", run: () => openDiagnosticsWindow() },
    { id: "a:open-workspace", category: "nav", icon: "folderOpen", label: t("palette.action.switchWorkspace"), keywords: ["workspace", "open", "switch", "切换", "打开", "工作区", "gongzuoqu"], shortcut: "mod+o", run: () => void pickWorkspace() },
    { id: "a:new-workspace", category: "nav", icon: "folderPlus", label: t("palette.action.newWorkspace"), keywords: ["workspace", "new", "create", "新建", "工作区", "gongzuoqu"], run: () => requestNewWorkspace() },
    { id: "a:close-workspace", category: "nav", icon: "x", label: t("palette.action.closeWorkspace"), keywords: ["workspace", "close", "关闭", "退出", "工作区", "gongzuoqu"], when: () => Boolean(info().root), run: () => void closeWorkspace() },
  ];

  // Dynamically collect enabled plugin commands matching the current context (cached per revision).
  const rev = pluginsRevision();
  const inTools = !inStudio && curSpace === "tools";
  const cmdContext = target?.target === "problem" ? "problem" : target?.target === "contest" ? "contest" : "global";
  const pluginCmds = getCachedPluginCommands(rev, cmdContext);
  const pluginActions: Action[] = pluginCmds.map((reg) => ({
    id: `a:plugin:${reg.pluginId}:${reg.command.id}`,
    category: "context",
    icon: "sparkles",
    label: reg.command.title,
    keywords: [reg.pluginId, reg.pluginName, reg.command.id, "plugin", "tool", "插件", "工具"],
    contextWhen: () => inStudio || inTools,
    run: () => {
      const ctxPayload: Record<string, unknown> = { context: cmdContext };
      if (target?.target === "problem") ctxPayload.problem_id = target.id;
      else if (target?.target === "contest") ctxPayload.contest_id = target.id;
      else if (selectedProblem()) ctxPayload.problem_id = selectedProblem();
      void preview
        .pluginRunCommand(reg.pluginId, reg.command.id, JSON.stringify(ctxPayload))
        .then((res) => {
          if (!res.ok) {
            showErrorToast(res, { fallbackKey: "tools.commandFailed", plugin: true });
            return;
          }
          const action = parseJsonReport<PluginCommandAction>(res, { type: "none" });
          if (action.type === "open_tool") {
            openToolPlugin(action.plugin_id, {
              toolId: action.tool_id ?? undefined,
              payload: action.initial_inputs,
            });
          } else if (action.type === "message") {
            showToast({ tone: "info", text: action.text });
          } else if (action.type === "tool_result") {
            showToast({ tone: "success", text: action.result.summary ?? reg.command.title });
          }
        });
    },
  }));

  const builtins = list.filter((a) => !a.when || a.when());
  // In the Snippets space, prioritize snippet/TRD actions at the top of the action list.
  const inSnippets = !inStudio && curSpace === "snippets";
  const orderedBuiltins = inSnippets
    ? [
        ...builtins.filter((a) => a.id.includes("snippet") || a.id.includes("trd") || a.id.includes("bundler")),
        ...builtins.filter((a) => !a.id.includes("snippet") && !a.id.includes("trd") && !a.id.includes("bundler")),
      ]
    : builtins;
  // In the Tools space, sort tool/plugin commands to the very top of the palette.
  return inTools ? [...pluginActions, ...orderedBuiltins] : [...orderedBuiltins, ...pluginActions];
}

/** Fallback geometry when the title bar search pill is not mounted (e.g. inside Studio). */
const FALLBACK_TOP = TITLE_BAR + 12;
const FALLBACK_WIDTH = 560;

export function CommandPalette() {
  // Mount lazily on first open and keep mounted afterward (display: "none" when hidden)
  // so repeated Cmd+K toggles skip rebuilding the `<Command>` virtual list (~18-31ms -> <5ms).
  const hasOpened = signal(paletteOpen());
  const visible = signal(paletteOpen());
  const shown = signal(false);
  const closing = signal(false);
  let raf: number | undefined;
  let closeTimer: number | undefined;

  effect(() => {
    const isOpen = paletteOpen();
    if (raf !== undefined) {
      cancelAnimationFrame(raf);
      raf = undefined;
    }
    clearTimeout(closeTimer);
    if (isOpen) {
      if (!hasOpened()) hasOpened.set(true);
      closing.set(false);
      visible.set(true);
      raf = requestAnimationFrame(() => {
        raf = undefined;
        shown.set(true);
      });
    } else if (visible()) {
      closing.set(true);
      shown.set(false);
      const dur = overlayCloseMs();
      if (dur === 0) {
        visible.set(false);
        closing.set(false);
      } else {
        closeTimer = setTimeout(() => {
          visible.set(false);
          closing.set(false);
        }, dur);
      }
    }
  });
  cleanup(() => {
    if (raf !== undefined) cancelAnimationFrame(raf);
    clearTimeout(closeTimer);
  });

  const close = () => paletteOpen.set(false);
  const anchoredToTitleBar = () => hasWorkspace() && !studio() && !activeSnippetStudio() && !activeTrdStudio();
  const anchorTop = () => {
    if (!anchoredToTitleBar()) return FALLBACK_TOP;
    const b = titleBarCenterBounds();
    return b ? Math.max(0, Math.round(b.y)) : Math.round((TITLE_BAR - CONTROL.md) / 2);
  };
  const anchorWidth = () => {
    if (!anchoredToTitleBar()) return FALLBACK_WIDTH;
    const b = titleBarCenterBounds();
    return b && b.width > 0 ? Math.max(Math.round(b.width), FALLBACK_WIDTH) : FALLBACK_WIDTH;
  };

  return (
    <If when={hasOpened()}>
      <View
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          display: visible() ? "flex" : "none",
          zIndex: 90,
        }}
      >
        <View
          focusable={false}
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            backgroundColor: modalBackdrop(),
            opacity: shown() ? 1 : 0,
            pointerEvents: paletteOpen() ? "auto" : "none",
            ...backdropTransition(),
          }}
          onPress={() => {
            if (paletteOpen()) close();
          }}
        />
        <View desktop={{ windowDrag: true }} style={{ position: "absolute", top: 0, left: 0, right: 0, height: TITLE_BAR }} />
        <View
          style={{
            position: "absolute",
            top: anchorTop(),
            left: 0,
            right: 0,
            bottom: 0,
            alignItems: "center",
            justifyContent: "flex-start",
            pointerEvents: "box-none",
          }}
        >
          <View
            testID="command-palette"
            style={{
              width: anchorWidth(),
              maxWidth: "90%",
              maxHeight: "85%",
              borderRadius: anchoredToTitleBar() ? RADIUS.md : RADIUS.lg,
              borderWidth: 1,
              overflow: "hidden",
              boxShadow: modalShadow(),
              transformOrigin: "top center",
              opacity: shown() ? 1 : 0,
              transform: closing() ? overlayTransform(true) : overlayTransform(shown()),
              ...overlayTransition(!closing()),
              pointerEvents: paletteOpen() ? "auto" : "none",
            }}
            class="bg-card border-border"
          >
            <PaletteBody anchored={anchoredToTitleBar()} width={anchorWidth()} />
          </View>
        </View>
      </View>
    </If>
  );
}

function PaletteBody(props: { anchored: boolean; width: number }) {
  const query = signal("");
  const panelWidth = signal(props.width - 2);
  let cmdRef: CommandRef | null = null;
  let focusRaf: number | undefined;
  // Reset query and focus the search input whenever the kept-mounted palette opens.
  effect(() => {
    const isOpen = paletteOpen();
    if (focusRaf !== undefined) {
      cancelAnimationFrame(focusRaf);
      focusRaf = undefined;
    }
    if (isOpen) {
      query.set("");
      panelWidth.set(props.width - 2);
      focusRaf = requestAnimationFrame(() => {
        focusRaf = undefined;
        cmdRef?.focus();
      });
    }
  });
  cleanup(() => {
    if (focusRaf !== undefined) cancelAnimationFrame(focusRaf);
  });
  // `Command`'s virtualized list sizes each rendered row to its content, so the row
  // declares the panel's live inner width (minus list `px-1.5` and row `px-2.5`) so
  // shortcuts align flush right at every window width without clipping on narrow windows.
  const rowWidth = () => Math.max(200, Math.floor(panelWidth()) - 12 - 20);
  const close = () => paletteOpen.set(false);

  const activeContest = () => {
    const target = studio();
    return target?.target === "contest" ? target.id : null;
  };

  const actionMode = () => query().trimStart().startsWith(">");

  const jumps = computed(() => {
    if (!paletteOpen() || !hasWorkspace() || actionMode()) return [];
    void info();
    return preview.fuzzyJump(query().trim(), activeContest());
  });

  const snippetCatalog = computed(() => {
    if (!paletteOpen() || !hasWorkspace() || !spaceEnabled("snippets")) {
      return { snips: [] as SnippetListPayload["snippets"], trds: [] as TrdSummaryItem[] };
    }
    return getCachedSnippetCatalog(snippetsRevision(), workspaceVersion());
  });

  const snippetHits = computed(() => {
    if (!paletteOpen() || !hasWorkspace() || !spaceEnabled("snippets") || actionMode()) return [];
    const { snips, trds } = snippetCatalog();
    const q = query().trim().toLowerCase();
    const out: { id: string; kind: "snippet" | "trd"; slug: string; label: string; group: string; hasCode?: boolean }[] = [];
    for (const s of snips) {
      const hay = `${s.title} ${s.slug} ${(s.tags ?? []).join(" ")}`.toLowerCase();
      if (!q || hay.includes(q)) {
        out.push({
          id: `s:${s.slug}`,
          kind: "snippet",
          slug: s.slug,
          label: s.title,
          group: t("snippets.tab.library"),
          hasCode: s.hasCode,
        });
      }
    }
    for (const trd of trds) {
      const hay = `${trd.name} ${trd.id}`.toLowerCase();
      if (!q || hay.includes(q)) {
        out.push({
          id: `t:${trd.id}`,
          kind: "trd",
          slug: trd.id,
          label: trd.name,
          group: t("snippets.tab.trds"),
        });
      }
    }
    return out.slice(0, q ? 12 : space() === "snippets" ? 8 : 0);
  });

  interface WikiPaletteHit {
    id: string;
    kind: "doc" | "skill";
    docUid: string;
    anchor?: string;
    label: string;
    meta?: string;
    group: string;
  }

  const wikiPrefix = computed(() => parseWikiPalettePrefix(query()));

  /** One palette row per page: the matched section (or the pack) as meta. */
  function wikiHitRows(hits: WikiSearchHitJs[], kind: WikiPaletteHit["kind"], multiPack: boolean): WikiPaletteHit[] {
    return hits.map((h, i) => {
      const title = h.title.trim();
      const path = h.headingPath.trim();
      const section =
        h.matchKind === "heading" || h.matchKind === "body"
          ? path.startsWith(`${title} / `)
            ? path.slice(title.length + 3)
            : path === title
              ? ""
              : path
          : "";
      return {
        id: `w:${kind}:${i}:${h.docUid}`,
        kind,
        docUid: h.docUid,
        anchor: h.sectionId !== "intro" ? h.sectionId : undefined,
        label: h.title,
        meta: section || (multiPack ? h.packName : undefined),
        group: t("palette.group.wiki"),
      };
    });
  }

  const wikiHits = computed((): WikiPaletteHit[] => {
    if (!paletteOpen() || !spaceEnabled("info") || actionMode()) return [];
    const pref = wikiPrefix();
    const multiPack = wikiListPacks().length > 1;
    if (pref) {
      if (pref.mode === "pack") {
        const packId = resolvePackIdByHint(wikiListPacks(), pref.packHint);
        if (!pref.query) return [];
        return wikiHitRows(wikiSearch(pref.query, { packId, limit: 10 }), "doc", false);
      }
      if (pref.mode === "skill") {
        if (!pref.query) return [];
        const res = wikiResolveSkill(pref.query);
        if (res && res.docs.length > 0) {
          return res.docs.slice(0, 10).map((d, i) => ({
            id: `w:sk:${i}:${d.docUid}`,
            kind: "skill",
            docUid: d.docUid,
            label: d.title,
            meta: res.skillNodeId,
            group: t("palette.group.wiki"),
          }));
        }
        return wikiHitRows(wikiSearch(pref.query, { skillNodeId: pref.query, limit: 10 }), "skill", multiPack);
      }
    }

    const q = query().trim();
    if (q.length < 2) return [];
    return wikiHitRows(wikiSearch(q, { limit: 5 }), "doc", multiPack);
  });

  interface NotePaletteHit {
    id: string;
    noteId: string;
    label: string;
    meta?: string;
    pinned?: boolean;
    group: string;
  }

  const NOTE_SEARCH_DEBOUNCE_MS = 120;
  const noteHits = signal<NotePaletteHit[]>([]);
  let noteReqSeq = 0;
  let noteSearchTimer: ReturnType<typeof setTimeout> | undefined;

  function mapNotePaletteHits(parsed: NotesListResult): NotePaletteHit[] {
    const notes = parsed.notes ?? [];
    const labels = parsed.labels ?? {};
    return notes.map((n) => {
      const firstLine = extractNotePlainSummary(n.body, n.id);
      const metaParts: string[] = [];
      if (n.created) {
        const ts = Date.parse(n.created);
        if (Number.isFinite(ts)) {
          const diffMin = Math.max(0, Math.floor((Date.now() - ts) / 60000));
          const rel =
            diffMin < 1
              ? t("time.justNow")
              : diffMin < 60
                ? t("time.minutesAgo", { count: diffMin })
                : diffMin < 60 * 24
                  ? t("time.hoursAgo", { count: Math.floor(diffMin / 60) })
                  : t("time.daysAgo", { count: Math.floor(diffMin / (60 * 24)) });
          metaParts.push(rel);
        }
      }
      for (const tag of (n.tags ?? []).slice(0, 2)) {
        metaParts.push(`#${tag}`);
      }
      if (metaParts.length < 3) {
        for (const [kind, targets] of Object.entries(n.links ?? {})) {
          if (!targets || targets.length === 0) continue;
          const entry = labels[`${kind}:${targets[0]}`];
          const text = entry
            ? typeof entry.label === "string"
              ? entry.label
              : resolveLocalized(entry.label)
            : targets[0];
          if (text) {
            metaParts.push(text);
            break;
          }
        }
      }
      return {
        id: `n:${n.id}`,
        noteId: n.id,
        label: firstLine,
        meta: metaParts.length > 0 ? metaParts.join("  ") : undefined,
        pinned: Boolean(n.pinned),
        group: t("palette.group.notes"),
      };
    });
  }

  effect(() => {
    if (noteSearchTimer !== undefined) {
      clearTimeout(noteSearchTimer);
      noteSearchTimer = undefined;
    }
    if (!paletteOpen() || !hasWorkspace() || !spaceEnabled("notes") || actionMode() || wikiPrefix()) {
      noteReqSeq += 1;
      noteHits.set([]);
      return;
    }
    void workspaceVersion();
    const q = query().trim();
    const seq = ++noteReqSeq;
    const req: NotesListRequest = {
      limit: q ? 6 : 3,
      includeRender: false,
      includeTags: false,
      ...(q ? { query: q } : {}),
    };
    const runFetch = () => {
      void notesListAsync(req).then((res) => {
        if (seq !== noteReqSeq) return;
        noteHits.set(res.ok ? mapNotePaletteHits(res.data) : []);
      });
    };
    if (!q) {
      runFetch();
    } else {
      noteSearchTimer = setTimeout(() => {
        noteSearchTimer = undefined;
        runFetch();
      }, NOTE_SEARCH_DEBOUNCE_MS);
    }
  });

  cleanup(() => {
    if (noteSearchTimer !== undefined) clearTimeout(noteSearchTimer);
    noteReqSeq += 1;
  });

  const allActions = computed(() => (paletteOpen() ? actions() : []));
  const actionById = computed(() => new Map(allActions().map((a) => [a.id, a])));
  const jumpById = computed(() => new Map(jumps().map((h) => [`j:${h.visitKey}`, h])));
  const snipHitById = computed(() => new Map(snippetHits().map((h) => [h.id, h])));
  const wikiHitById = computed(() => new Map(wikiHits().map((h) => [h.id, h])));
  const noteHitById = computed(() => new Map(noteHits().map((h) => [h.id, h])));

  const built = computed(() =>
    buildPaletteItems(query(), jumps(), allActions(), activeContest(), {
      prioritizeActions: !studio() && (space() === "tools" || space() === "snippets"),
    }),
  );

  const items = computed<CommandItem[]>(() => {
    const q = query().trim();
    if (!q && !actionMode()) {
      // Default ordering: in a contest studio show contest problems first; otherwise boost
      // recent notes, then authoring recents (only when authoring is enabled), then context actions & navigate.
      const out: CommandItem[] = [];
      const curContest = activeContest();
      const allJumps = jumps();
      if (curContest) {
        const contestItems = allJumps
          .filter((h) => h.kind === "contest_item")
          .sort((a, b) => (a.label ?? "").localeCompare(b.label ?? ""))
          .slice(0, 6);
        for (const h of contestItems) {
          out.push({ id: `j:${h.visitKey}`, label: h.title, group: t("palette.group.currentContest"), shortcut: null });
        }
        const recentOthers = allJumps.filter((h) => h.kind !== "contest_item").slice(0, 5);
        for (const h of recentOthers) {
          out.push({ id: `j:${h.visitKey}`, label: h.title, group: t("palette.group.recent"), shortcut: null });
        }
      } else {
        for (const n of noteHits().slice(0, 3)) {
          out.push({ id: n.id, label: n.label, group: t("palette.group.recent"), shortcut: null });
        }
        if (spaceEnabled("authoring")) {
          for (const h of allJumps.slice(0, 4)) {
            out.push({ id: `j:${h.visitKey}`, label: h.title, group: t("palette.group.recent"), shortcut: null });
          }
        }
      }
      const acts = allActions();
      for (const a of acts) {
        if (a.category === "context" && (!a.contextWhen || a.contextWhen())) {
          out.push({ id: a.id, label: a.label, group: t("palette.group.action"), shortcut: a.shortcut ?? null });
        }
      }
      for (const a of acts) {
        if (a.category === "nav") {
          out.push({ id: a.id, label: a.label, group: t("palette.group.navigate"), shortcut: a.shortcut ?? null });
        }
      }
      return out;
    }

    const wikiItems: CommandItem[] = wikiHits().map((w) => ({
      id: w.id,
      label: w.label,
      group: w.group,
      shortcut: null,
    }));
    if (wikiPrefix()) {
      return wikiItems;
    }
    const noteItems: CommandItem[] = noteHits().map((n) => ({
      id: n.id,
      label: n.label,
      group: n.group,
      shortcut: null,
    }));
    const snipItems: CommandItem[] = snippetHits().map((x) => ({
      id: x.id,
      label: x.label,
      group: x.group,
      shortcut: null,
    }));
    const baseItems: CommandItem[] = built().items.map((x) => ({
      id: x.id,
      label: x.label,
      group: x.groupLabel,
      shortcut: x.shortcut ?? null,
    }));
    return q.length > 0 ? [...noteItems, ...snipItems, ...baseItems, ...wikiItems] : baseItems;
  });

  function select(id: string) {
    // Capture action / jump / wiki / note hit BEFORE close() sets paletteOpen(false), which clears maps.
    const action = id.startsWith("a:") ? actionById().get(id) : undefined;
    const wikiHit = id.startsWith("w:") ? wikiHitById().get(id) : undefined;
    const noteHit = id.startsWith("n:") ? noteHitById().get(id) : undefined;
    const hit =
      !id.startsWith("s:") && !id.startsWith("t:") && !id.startsWith("a:") && !id.startsWith("w:") && !id.startsWith("n:")
        ? jumpById().get(id)
        : undefined;
    close();
    if (noteHit) {
      openNoteById(noteHit.noteId, true);
      return;
    }
    if (wikiHit) {
      goInfoWiki({ docUid: wikiHit.docUid, anchor: wikiHit.anchor });
      return;
    }
    if (id.startsWith("s:")) {
      openSnippetStudio(id.slice(2));
      return;
    }
    if (id.startsWith("t:")) {
      openTrdStudio(id.slice(2));
      return;
    }
    if (id.startsWith("a:")) {
      setTimeout(() => action?.run(), 0);
      return;
    }
    if (!hit) return;
    if (hit.kind === "problem") openStudio({ target: "problem", id: hit.id });
    else if (hit.kind === "contest") {
      if (hit.archived) archivedExpanded.set(true);
      selectedContest.set(hit.id);
      openStudio({ target: "contest", id: hit.id });
    } else if (hit.contestId) openStudio({ target: "contest", id: hit.contestId, label: hit.label ?? undefined });
  }

  const hitOf = (id: string) => jumpById().get(id);
  const snipHitOf = (id: string) => snipHitById().get(id);
  const wikiHitOf = (id: string) => wikiHitById().get(id);
  const noteHitOf = (id: string) => noteHitById().get(id);
  const formatRelMs = (tsMs: number): string => {
    const diffMin = Math.max(0, Math.floor((Date.now() - tsMs) / 60000));
    if (diffMin < 1) return t("time.justNow");
    if (diffMin < 60) return t("time.minutesAgo", { count: diffMin });
    if (diffMin < 60 * 24) return t("time.hoursAgo", { count: Math.floor(diffMin / 60) });
    return t("time.daysAgo", { count: Math.floor(diffMin / (60 * 24)) });
  };
  const meta = (id: string) => {
    const nh = noteHitOf(id);
    if (nh) return nh.meta;
    const wh = wikiHitOf(id);
    if (wh) return wh.meta;
    const sh = snipHitOf(id);
    if (sh) return sh.slug !== sh.label ? sh.slug : undefined;
    const hit = hitOf(id);
    if (!hit) return undefined;
    const parts: string[] = [];
    if (hit.lastVisitedSecs != null && hit.lastVisitedSecs > 0) {
      parts.push(formatRelMs(hit.lastVisitedSecs * 1000));
    }
    if (hit.kind !== "contest_item" && hit.id !== hit.title) {
      parts.push(hit.id);
    }
    return parts.length > 0 ? parts.join("  ") : undefined;
  };
  const lead = (id: string) => {
    const nh = noteHitOf(id);
    if (nh) {
      return <Icon name="notebookPen" size="md" />;
    }
    const wh = wikiHitOf(id);
    if (wh) {
      return <Icon name={wh.kind === "skill" ? "activity" : "bookOpen"} size="md" />;
    }
    const sh = snipHitOf(id);
    if (sh) {
      return <Icon name={sh.kind === "trd" ? "bookOpen" : sh.hasCode === false ? "sigma" : "code"} size="md" />;
    }
    if (id.startsWith("a:")) return <Icon name={actionById().get(id)?.icon ?? "arrowRight"} size="md" />;
    const hit = hitOf(id);
    if (hit?.kind === "contest_item")
      return (
        // token-exempt: compact inline icon box
        <View style={{ width: 18, height: 18, borderRadius: RADIUS.xs, alignItems: "center", justifyContent: "center" }} class="bg-muted">
          <Text style={{ fontSize: FONT_SIZE.micro, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
            {hit.label ?? ""}
          </Text>
        </View>
      );
    return <Icon name={hit?.kind === "contest" ? "trophy" : "fileText"} size="md" />;
  };

  return (
    <Command
      ref={(r) => {
        cmdRef = r;
      }}
      onLayout={(e) => {
        if (e.bounds.size.width > 0) panelWidth.set(e.bounds.size.width);
      }}
      items={items()}
      filterable={false}
      query={query()}
      onQueryChange={(e) => query.set(e.query)}
      onSelect={(e) => select(e.id)}
      onCancel={close}
      autoFocus
      placeholder={!studio() && space() === "snippets" ? t("palette.placeholderSnippets") : t("palette.placeholder")}
      searchPrefix={<Icon name="search" size={props.anchored ? "sm" : "md"} tone={actionMode() ? "primary" : "muted-foreground"} />}
      searchSuffix={<Kbd keys="escape" faint />}
      searchBarClass={props.anchored ? "px-3 flex-row items-center gap-2 border-b border-border" : "px-3.5 flex-row items-center gap-2.5 border-b border-border"}
      searchBarStyle={{ height: props.anchored ? CONTROL.md : ROW.list }}
      searchClass={props.anchored ? "flex-1 text-[12px] text-foreground bg-transparent placeholder:text-muted-foreground" : "flex-1 text-[14px] text-foreground bg-transparent placeholder:text-muted-foreground"}
      searchStyle={{ height: props.anchored ? CONTROL.sm : CONTROL.lg, fontSize: props.anchored ? FONT_SIZE.caption : FONT_SIZE.strong }}
      listClass="max-h-[440px] px-1.5 py-1.5"
      itemClass="h-9 px-2.5 flex-row items-center focus:bg-accent hover:bg-accent transition-colors"
      itemStyle={{ borderRadius: RADIUS.sm }}
      groupClass="px-2.5 pt-2.5 pb-1 text-[11.5px] text-muted-foreground"
      separatorClass="h-px mx-1 my-1 bg-border"
      renderItem={(entry: CommandEntry) => (
        <View style={{ width: rowWidth(), flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <View style={{ width: 18, alignItems: "center", flexShrink: 0 }}>{lead(entry.id)}</View>
          <TruncText style={{ numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.strong }} class="text-foreground">
            {entry.label}
          </TruncText>
          {meta(entry.id) && (
            <TruncText style={{ numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1, fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.strong, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
              {meta(entry.id)!}
            </TruncText>
          )}
          {hitOf(entry.id)?.archived && (
            // token-exempt: compact inline badge height
            <View style={{ height: 18, paddingLeft: SPACE[6], paddingRight: SPACE[6], borderRadius: RADIUS.xs, justifyContent: "center", flexShrink: 0 }} class="bg-muted">
              <Text style={{ fontSize: FONT_SIZE.micro }} class="text-muted-foreground">
                {t("contests.archived")}
              </Text>
            </View>
          )}
          <View style={{ flex: 1 }} />
          {entry.shortcut && <Kbd keys={entry.shortcut} faint />}
        </View>
      )}
      empty={
        <FilterEmpty
          message={t("common.searchNotFound", { query: built().query || query().trim() })}
          onClear={
            query().trim().length > 0
              ? () => {
                  query.set("");
                  cmdRef?.focus();
                }
              : undefined
          }
          clearLabel={t("common.clear")}
          style={{ flex: 0, height: 72, paddingVertical: SPACE[0] }}
        />
      }
    />
  );
}
