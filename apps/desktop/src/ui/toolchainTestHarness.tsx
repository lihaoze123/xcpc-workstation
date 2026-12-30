// Headless test harness for `SettingsView.test.tsx` (Phase 11A ToolchainPane).

import { mount, Scroll, signal, Text, View } from "nsh";
import type {
  EditorSetupReportJs,
  EnvCheckItemJs,
  EnvDoctorReportJs,
  PchBuildResultJs,
  PchCleanResultJs,
} from "xcpc-workstation/native";
import { languagePref } from "./i18n";
import { ToolchainPane, type ToolchainPaneEnvService } from "./SettingsView";
import { ToastHost } from "./Toast";
import { FONT_SIZE, SPACE } from "./tokens";

languagePref.set("zh-CN");

export default function ToolchainTestHarness() {
  const doctorCalls = signal(0);
  const pchBuilt = signal(false);
  const editorSynced = signal(false);
  const lastAction = signal("none");

  const makeDoctorReport = (): EnvDoctorReportJs => {
    const checks: EnvCheckItemJs[] = [
      {
        id: "compiler",
        title: "C++ 编译器",
        status: "ok",
        summary: "g++ 13.2.0",
        detail: "/usr/bin/g++",
        installCommands: [],
      },
      {
        id: "cpp_std",
        title: "C++20 / C++23 支持",
        status: "ok",
        summary: "支持 C++20 与 C++23",
        installCommands: [],
      },
      {
        id: "stdc_header",
        title: "<bits/stdc++.h>",
        status: "ok",
        summary: "头文件可用",
        installCommands: [],
      },
      {
        id: "pch_cache",
        title: "预编译头（PCH）缓存",
        status: pchBuilt() ? "ok" : "warn",
        summary: pchBuilt() ? "C++20 PCH 已就绪" : "尚未构建预编译头",
        detail: pchBuilt() ? undefined : "构建 PCH 可显著加快单文件编译",
        installCommands: [],
        fixAction: pchBuilt() ? undefined : "build_pch",
      },
      {
        id: "sanitizer",
        title: "ASan / UBSan 内存检查",
        status: "ok",
        summary: "支持 AddressSanitizer 与 UBSan",
        installCommands: [],
      },
      {
        id: "stack_size",
        title: "系统栈空间",
        status: "ok",
        summary: "unlimited",
        installCommands: [],
      },
      {
        id: "gdb",
        title: "GDB 调试器",
        status: "ok",
        summary: "GNU gdb 14.2",
        installCommands: [],
      },
      {
        id: "clangd",
        title: "clangd 语言服务",
        status: "missing",
        summary: "未检测到 clangd",
        detail: "安装 clangd 以启用代码补全与跳转",
        installCommands: [{ label: "Arch Linux", command: "sudo pacman -S clang" }],
      },
      {
        id: "editor_config",
        title: "编辑器配置同步",
        status: editorSynced() ? "ok" : "warn",
        summary: editorSynced() ? "VS Code 与 clangd 配置已同步" : "缺少编辑器配置文件",
        detail: editorSynced() ? undefined : "点击一键生成可写入 .vscode 与 .clangd",
        installCommands: [],
        fixAction: editorSynced() ? undefined : "setup_editor",
      },
      {
        id: "companion_port",
        title: "Competitive Companion 端口",
        status: "ok",
        summary: "127.0.0.1:10043 可用",
        installCommands: [],
      },
    ];
    const okCount = checks.filter((c) => c.status === "ok").length;
    const warnCount = checks.filter((c) => c.status === "warn").length;
    const missingCount = checks.filter((c) => c.status === "missing").length;
    return {
      overall: missingCount > 0 ? "missing" : warnCount > 0 ? "warn" : "ok",
      okCount,
      warnCount,
      missingCount,
      checks,
    };
  };

  const envService: ToolchainPaneEnvService = {
    workspaceRoot: () => "/tmp/my-xcpc-ws",
    envDoctor: async () => {
      doctorCalls.set(doctorCalls() + 1);
      return { ok: true, report: makeDoctorReport() };
    },
    envPchBuild: async (force) => {
      pchBuilt.set(true);
      lastAction.set(`pch_build:${force}`);
      const result: PchBuildResultJs = {
        fingerprint: "abcdef0123456789",
        includeDir: "/tmp/xcpc-cache/pch/abcdef0123456789",
        gchPath: "/tmp/xcpc-cache/pch/abcdef0123456789/bits/stdc++.h.gch",
        rebuilt: true,
        sizeBytes: 41943040,
        durationMs: 820,
        meta: {
          fingerprint: "abcdef0123456789",
          compilerName: "g++",
          compilerPath: "/usr/bin/g++",
          compilerVersion: "g++ (GCC) 14.2.0",
          compilerKind: "gcc",
          std: "c++20",
          defineLocal: true,
          sanitize: false,
          flags: ["-O2", "-std=c++20"],
          headerPath: "/usr/include/c++/14/bits/stdc++.h",
          gchPath: "/tmp/xcpc-cache/pch/abcdef0123456789/bits/stdc++.h.gch",
          sizeBytes: 41943040,
          builtAtUnix: 1700000000,
        },
      };
      return { ok: true, result };
    },
    envPchClean: async () => {
      pchBuilt.set(false);
      lastAction.set("pch_clean");
      const result: PchCleanResultJs = {
        removedCount: 1,
        freedBytes: 41943040,
        removedFingerprints: ["abcdef0123456789"],
      };
      return { ok: true, result };
    },
    envSetup: async (targetDir, editor) => {
      editorSynced.set(true);
      lastAction.set(`editor_setup:${editor ?? "all"}:${targetDir ?? ""}`);
      const dir = targetDir ?? "/tmp/my-xcpc-ws";
      const report: EditorSetupReportJs = {
        targetDir: dir,
        target: editor ?? "all",
        std: "cpp20",
        files: [
          { path: `${dir}/.vscode/tasks.json`, relativePath: ".vscode/tasks.json", status: "created" },
          { path: `${dir}/.clangd`, relativePath: ".clangd", status: "updated" },
          { path: `${dir}/compile_flags.txt`, relativePath: "compile_flags.txt", status: "unchanged" },
        ],
      };
      return { ok: true, report };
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
