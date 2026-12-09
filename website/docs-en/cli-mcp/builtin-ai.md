---
title: Built-in AI Assistant
---

# Built-in AI Assistant

XCPC Workstation includes a global right-side companion AI assistant in the desktop app. It shares the exact same Rust Core tool dispatcher as external `xcpc mcp` and bundles all four official AI Skills out of the box—supporting post-contest review, note and snippet curation, local practice sample checks and stress testing, as well as statement layout and problem authoring diagnostics right beside your workspace.

![XCPC Workstation built-in AI companion panel: side-by-side layout next to the main workspace showing clean process disclosure lines, math formulas, and review tables](../assets/images/ai-companion.png)

## Everyday Competitor Workflows

- **Post-contest VP review & training plans**: Combine local VP sessions, synced submissions, self-rated difficulty, and skill-tree gaps to diagnose problem ordering, stuck intervals, and penalty loss—then save structured review notes into `notes/` or append targeted problems to your custom training sheets.
- **Algorithm Snippets & TRD maintenance**: Help refine edge-case notes, complexity annotations, and unit tests in `snippets/`, run three-source verification and cascading regressions, and verify dependencies and layout before printing your Team Reference Document (TRD).
- **Local practice & authoring checks**: In **Agent** mode, run local sample checks or bounded stress tests, or assist with statement layout checks, test-package diagnostics, and rendered PDF page inspection when authoring problems.

## Ask Directly About What Is Open (Silent View Context)

Open the right-side panel from any space or studio by clicking the top-bar AI icon or pressing `Ctrl+J` (`⌘J` on macOS; drag the left edge to resize). The assistant silently receives a lightweight pointer to the item currently focused on the left—**no manual `@` path required, and no extra context chips cluttering the composer**:

- Viewing a local VP session or contest scoreboard → ask directly: "Review our problem ordering and penalty loss in this VP."
- Viewing a problem in **Training → Practice** or the practice window → ask directly: "Summarize the pitfalls in this problem and draft a review note."
- Editing a note or reading an offline wiki entry → ask directly: "Distill the key formulas from this note into a reusable snippet."
- Editing a snippet, TRD, or problem in the studio → ask directly: "Add complexity notes to this snippet" or "Check the statement layout of this problem."

If your question is unrelated to the active view, the model ignores the hint; your chat bubbles and saved history always show only the plain text you typed.

## Companion Panel Experience

- **Clean process disclosure lines**: Model reasoning and tool calls appear as compact, collapsible single-line disclosure rows showing what the assistant inspected or ran—never walls of raw JSON—so math formulas, code blocks, and review tables remain easy to read.
- **Ask / Agent modes**: Toggle between **Agent** (sandboxed read-write with domain tools) and **Ask** (strictly read-only Q&A blocking all disk writes and build/judge mutations) in the composer footer.
- **`/` commands and built-in Skills**: Type `/` to invoke any of the 4 built-in official Skills (`xcpc-training-review`, `xcpc-trd-curator`, `xcpc-problem-creator`, `xcpc-plugin-creator`) or custom workspace/global Skills, `/compact` to summarize and compact context, or `/new` to start a fresh session.
- **`@` file references**: Type `@` whenever you want fuzzy relative path completion across other files in your workspace or practice root.
- **Multimodal image understanding**: Attach local screenshots or handwritten sketches via the paperclip button when the active model has **Vision** enabled; when the assistant calls `render_page_png` to inspect Typst layout, page thumbnails render inline and are fed back to the model.
- **Edit-and-resend & instant stop**: Hover any prior user message to edit and resend from that point; click Stop during a turn to immediately abort streaming and any running subprocess.

## Master Switch: Zero UI Trace When Disabled

- **Disable completely at any time**: Toggle off **Enable built-in AI assistant** at the top of **Settings → AI**, or right-click the top-bar AI icon and choose **Disable built-in AI assistant**.
- When disabled, the top-bar icon, `Ctrl+J` (`⌘J` on macOS) shortcut, Command Palette AI actions, and right-side panel vanish completely. The app does not initialize the agent runtime, read `ai.toml`, spawn background threads, or send network requests, while external MCP and CLI remain unaffected.
- The built-in AI assistant is mounted only in the main window and never appears in the practice window or diagnostics window.

## Providers, Credentials & Models

Configure providers, credentials, proxy, and models under **Settings → AI**:

1. **Presets and custom endpoints**: Includes presets for OpenAI, DeepSeek, OpenRouter, SiliconFlow, Ollama (Local), and Custom OpenAI-compatible endpoints—matching the right API format automatically while keeping every endpoint field editable.
2. **Three-tier API key storage**:
   - Reads the process environment variable if `api_key_env` is configured in `<dataDir>/ai/ai.toml`;
   - Otherwise stores keys in the OS keyring (local servers can leave the key blank);
   - On minimal Linux desktops without an active secret service, falls back to a user-only (`0600`) `<dataDir>/ai/credentials.json` file and never writes secrets to `ai.toml` or workspace files.
3. **Network proxy**: Follows system proxy environment variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`) by default, with an optional explicit `http://`, `https://`, or `socks5://` override in Settings.
4. **Model management**: Fetch and import models from `{base_url}/models` or add model IDs manually, and configure the per-model **Vision** toggle; when using reasoning-capable models, adjust reasoning effort on demand in the companion panel footer.

## Security Boundaries and Session Storage

- All file operations enforce workspace and practice-root path sandboxing, block writes to `.git/` and frozen/archived contests or TRDs, and never expose contest/TRD unfreezing, problem/contest deletion, plugin trust/install, or external network scraping.
- Session logs are stored per-workspace under `<dataDir>/ai/sessions/` and never touch workspace Git repositories.
