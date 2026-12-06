// Headless test harness for `SettingsView.test.tsx` (Phase 11A ToolchainPane).

import { mount, Scroll, signal, Text, View } from "nsh";
import { languagePref } from "./i18n";
import {
  ToolchainPane,
  type EditorSetupReport,
  type EnvCheckItem,
  type EnvDoctorReport,
  type PchBuildResult,
  type PchCleanResult,
  type PchStatusReport,
  type ToolchainPaneEnvService,
} from "./SettingsView";
import { ToastHost } from "./Toast";
import { FONT_SIZE, SPACE } from "./tokens";

languagePref.set("zh-CN");

export default function ToolchainTestHarness() {
  const doctorCalls = signal(0);
  const pchBuilt = signal(false);
  const editorSynced = signal(false);
  const lastAction = signal("none");

  const makeDoctorReport = (): EnvDoctorReport => {
    const checks: EnvCheckItem[] = [
      {
        id: "compiler",
        title: "C++ 编译器",
        status: "ok",
        summary: "g++ 13.2.0",
        detail: "/usr/bin/g++",
        install_commands: [],
      },
      {
        id: "cpp_std",
        title: "C++20 / C++23 支持",
        status: "ok",
        summary: "支持 C++20 与 C++23",
        install_commands: [],
      },
      {
        id: "stdc_header",
        title: "<bits/stdc++.h>",
        status: "ok",
        summary: "头文件可用",
        install_commands: [],
      },
      {
        id: "pch_cache",
        title: "预编译头（PCH）缓存",
        status: pchBuilt() ? "ok" : "warn",
        summary: pchBuilt() ? "C++20 PCH 已就绪" : "尚未构建预编译头",
        detail: pchBuilt() ? undefined : "构建 PCH 可显著加快单文件编译",
        install_commands: [],
        fix_action: pchBuilt() ? undefined : "build_pch",
      },
      {
        id: "sanitizer",
        title: "ASan / UBSan 内存检查",
        status: "ok",
        summary: "支持 AddressSanitizer 与 UBSan",
        install_commands: [],
      },
      {
        id: "stack_size",
        title: "系统栈空间",
        status: "ok",
        summary: "unlimited",
        install_commands: [],
      },
      {
        id: "gdb",
        title: "GDB 调试器",
        status: "ok",
        summary: "GNU gdb 14.2",
        install_commands: [],
      },
      {
        id: "clangd",
        title: "clangd 语言服务",
        status: "missing",
        summary: "未检测到 clangd",
        detail: "安装 clangd 以启用代码补全与跳转",
        install_commands: [{ label: "Arch Linux", command: "sudo pacman -S clang" }],
      },
      {
        id: "editor_config",
        title: "编辑器配置同步",
        status: editorSynced() ? "ok" : "warn",
        summary: editorSynced() ? "VS Code 与 clangd 配置已同步" : "缺少编辑器配置文件",
        detail: editorSynced() ? undefined : "点击一键生成可写入 .vscode 与 .clangd",
        install_commands: [],
        fix_action: editorSynced() ? undefined : "setup_editor",
      },
      {
        id: "companion_port",
        title: "Competitive Companion 端口",
        status: "ok",
        summary: "127.0.0.1:10043 可用",
        install_commands: [],
      },
    ];
    const ok_count = checks.filter((c) => c.status === "ok").length;
    const warn_count = checks.filter((c) => c.status === "warn").length;
    const missing_count = checks.filter((c) => c.status === "missing").length;
    return {
      overall: missing_count > 0 ? "missing" : warn_count > 0 ? "warn" : "ok",
      ok_count,
      warn_count,
      missing_count,
      checks,
    };
  };

  const makePchStatus = (): PchStatusReport => {
    const built = pchBuilt();
    return {
      cache_dir: "/tmp/xcpc-cache/pch",
      active_compiler: { name: "g++", version: "g++ 13.2.0", path: "/usr/bin/g++" },
      spec: { std: "cpp20", define_local: true, sanitize: false, extra_flags: [] },
      expected_fingerprint: "abcdef0123456789",
      ready: built,
      active_entry: built
        ? {
            fingerprint: "abcdef0123456789",
            include_dir: "/tmp/xcpc-cache/pch/abcdef0123456789",
            gch_path: "/tmp/xcpc-cache/pch/abcdef0123456789/bits/stdc++.h.gch",
            size_bytes: 41943040,
            valid: true,
          }
        : undefined,
      entries: built
        ? [
            {
              fingerprint: "abcdef0123456789",
              include_dir: "/tmp/xcpc-cache/pch/abcdef0123456789",
              gch_path: "/tmp/xcpc-cache/pch/abcdef0123456789/bits/stdc++.h.gch",
              size_bytes: 41943040,
              valid: true,
            },
          ]
        : [],
      total_size_bytes: built ? 41943040 : 0,
    };
  };

  const envService: ToolchainPaneEnvService = {
    workspaceRoot: () => "/tmp/my-xcpc-ws",
    envDoctor: async () => {
      doctorCalls.set(doctorCalls() + 1);
      return { ok: true, reportJson: JSON.stringify(makeDoctorReport()) };
    },
    envPchStatus: async () => {
      return { ok: true, reportJson: JSON.stringify(makePchStatus()) };
    },
    envPchBuild: async (force) => {
      pchBuilt.set(true);
      lastAction.set(`pch_build:${force}`);
      const res: PchBuildResult = {
        fingerprint: "abcdef0123456789",
        include_dir: "/tmp/xcpc-cache/pch/abcdef0123456789",
        gch_path: "/tmp/xcpc-cache/pch/abcdef0123456789/bits/stdc++.h.gch",
        rebuilt: true,
        size_bytes: 41943040,
        duration_ms: 820,
      };
      return { ok: true, reportJson: JSON.stringify(res) };
    },
    envPchClean: async () => {
      pchBuilt.set(false);
      lastAction.set("pch_clean");
      const res: PchCleanResult = {
        removed_count: 1,
        freed_bytes: 41943040,
        removed_fingerprints: ["abcdef0123456789"],
      };
      return { ok: true, reportJson: JSON.stringify(res) };
    },
    envSetup: async (targetDir, editor) => {
      editorSynced.set(true);
      lastAction.set(`editor_setup:${editor ?? "all"}:${targetDir ?? ""}`);
      const dir = targetDir ?? "/tmp/my-xcpc-ws";
      const report: EditorSetupReport = {
        target_dir: dir,
        target: editor ?? "all",
        std: "cpp20",
        files: [
          { path: `${dir}/.vscode/tasks.json`, relative_path: ".vscode/tasks.json", status: "created" },
          { path: `${dir}/.clangd`, relative_path: ".clangd", status: "updated" },
          { path: `${dir}/compile_flags.txt`, relative_path: "compile_flags.txt", status: "unchanged" },
        ],
      };
      return { ok: true, reportJson: JSON.stringify(report) };
    },
    pickFolder: async () => ({
      cancelled: false,
      path: "/tmp/custom-cp-dir",
    }),
  };

  return (
    <View style={{ flex: 1 }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[12], padding: SPACE[8] }}>
        <Text testID="harness-doctor-calls" style={{ fontSize: FONT_SIZE.micro }}>
          {`doctor:${doctorCalls()}`}
        </Text>
        <Text testID="harness-last-action" style={{ fontSize: FONT_SIZE.micro }}>
          {lastAction()}
        </Text>
      </View>
      <Scroll style={{ flex: 1 }}>
        <View style={{ padding: SPACE[16] }}>
          <ToolchainPane envService={envService} />
        </View>
      </Scroll>
      <ToastHost />
    </View>
  );
}

mount(ToolchainTestHarness);
