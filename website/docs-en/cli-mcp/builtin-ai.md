---
title: Built-in AI Assistant
---

# Built-in AI Assistant

XCPC Workstation includes a global right-side companion AI assistant in the desktop app. It shares the exact same Rust Core tool dispatcher and official AI Skills as external `xcpc mcp`, helping with statement layout checks, Problem Authoring & Export, Algorithm Snippets & Team Reference Document (TRD) curation, training review, and local practice sample testing and stress testing.

## Enabling and Zero-Trace Disabling

- **Disable completely at any time**: Toggle off **Enable built-in AI assistant** at the top of **Settings → AI**, or right-click the top-bar AI icon and choose **Disable built-in AI assistant**.
- When disabled, the top-bar icon, `Ctrl+J` (`⌘J` on macOS) shortcut, Command Palette AI actions, and right-side panel are all removed. The app does not initialize the agent runtime, read `ai.toml`, spawn background threads, or send network requests, while external MCP and CLI remain unaffected.
- The built-in AI assistant is mounted only in the main window and never appears in the practice side window or diagnostics window.

## Providers and Models

Configure providers, credentials, proxy, and models under **Settings → AI**:

1. **Dual wire protocols**:
   - **OpenAI Chat Completions** (`/chat/completions`): Compatible with OpenAI, DeepSeek, OpenRouter, SiliconFlow, Ollama, vLLM, `llama.cpp`, and other OpenAI-compatible gateways.
   - **OpenAI Responses API** (`/responses`): Uses stateless client-managed history (`store: false`) for proxy compatibility and seamless mid-session model switching.
2. **Presets and custom endpoints**: Includes presets for OpenAI, DeepSeek, OpenRouter, SiliconFlow, Ollama (Local), and Custom OpenAI-compatible endpoints; all fields remain editable.
3. **Three-tier API key storage**:
   - Reads the process environment variable if `api_key_env` is configured in `<dataDir>/ai/ai.toml`;
   - Otherwise stores keys in the OS keyring (local servers can leave the key blank);
   - On minimal Linux desktops without an active secret service, falls back to a user-only (`0600`) `<dataDir>/ai/credentials.json` file and never writes secrets to `ai.toml` or workspace files.
4. **Network proxy**: Follows system proxy environment variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`) by default, with an optional explicit `http://`, `https://`, or `socks5://` override in Settings.
5. **Model management**: Fetch and import models from `{base_url}/models` or add model IDs manually, with per-model **Vision** toggle and default **Reasoning** effort.

## Companion Panel Workflow

Click the top-bar AI icon or press `Ctrl+J` (`⌘J` on macOS) from any space or studio to toggle the side-by-side panel (drag the left edge to resize):

- **Ask / Agent modes**: Switch between **Agent** (read-write within sandbox) and **Ask** (strictly read-only Q&A) in the composer footer.
- **`/` commands and Skills**: Type `/` to invoke built-in or custom Skills, `/compact` to summarize and compact context, or `/new` to start a new session.
- **`@` file references**: Type `@` for fuzzy relative path completion across the workspace and practice root.
- **Multimodal vision loop**: Attach local images when the active model has **Vision** enabled; when the assistant calls `render_page_png` to inspect Typst layout, thumbnails render inline in the tool card and are fed back to the model.
- **Edit-and-resend & instant stop**: Hover any prior user message to edit and resend from that point; click Stop during a turn to immediately abort streaming and any running judge/stress subprocess.

## Security Boundaries and Session Storage

- All file operations enforce workspace and practice-root path sandboxing, block writes to `.git/` and frozen/archived contests or TRDs, and never expose contest unfreezing, problem/contest deletion, plugin trust/install, or external network scraping.
- Session logs are stored per-workspace under `<dataDir>/ai/sessions/` and never touch workspace Git repositories.
