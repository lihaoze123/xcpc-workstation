---
title: Built-in AI Assistant
---

# Built-in AI Assistant

XCPC Workstation includes a global right-side companion AI assistant in the desktop app. It shares the same Rust Core tool dispatcher as external `xcpc mcp` and bundles all four official AI Skills, supporting post-contest review, note and snippet curation, local practice sample checks and stress testing, as well as statement layout and problem authoring diagnostics right beside your workspace.

![XCPC Workstation built-in AI companion panel: side-by-side layout next to the main workspace showing collapsible activity rows, math formulas, and review tables](../assets/images/ai-companion.png)

## Everyday Competitor Workflows

For post-contest review and training plans, the assistant combines local VP sessions, synced submissions, self-rated difficulty, and skill-tree gaps to diagnose problem ordering, stuck intervals, and penalty loss. It can save structured review notes directly into `notes/` or append targeted problems to your custom training sheets.

While maintaining `snippets/`, the assistant helps refine edge-case notes, complexity annotations, and unit tests, runs three-source verification and cascading regressions, and checks dependencies and layout before printing your Team Reference Document (TRD). In **Agent** mode, it can also run local sample checks or bounded stress tests during practice, or assist with statement layout checks, test-package diagnostics, and rendered PDF page inspection when authoring problems.

## Automatic Active-View Context

Open the right-side panel from any space or studio by clicking the top-bar AI icon or pressing `Ctrl+J` (`⌘J` on macOS), and drag its left edge to resize. Once open, the assistant automatically reads the item currently focused on the left—**no manual `@` path required, and no extra context chips cluttering the composer**:

- Viewing a local VP session or contest scoreboard → ask directly: "Review our problem ordering and penalty loss in this VP."
- Viewing a problem in **Training → Practice** or the practice window → ask directly: "Summarize the pitfalls in this problem and draft a review note."
- Editing a note or reading an offline wiki entry → ask directly: "Distill the key formulas from this note into a reusable snippet."
- Editing a snippet, TRD, or problem in the studio → ask directly: "Add complexity notes to this snippet" or "Check the statement layout of this problem."

If your question is unrelated to the active view, the model ignores the hint; your chat bubbles and saved history always show only the plain text you typed.

## Companion Panel Experience

Model reasoning and tool calls collapse into compact, expandable single-line activity rows showing what the assistant inspected or ran instead of walls of raw JSON, keeping math formulas, code blocks, and review tables readable. In the composer footer, switch freely between **Agent** (sandboxed read-write with domain tools) and **Ask** (strictly read-only Q&A that blocks all disk writes and build or judge mutations).

Type `/` to invoke any of the four built-in official Skills (`xcpc-training-review`, `xcpc-trd-curator`, `xcpc-problem-creator`, `xcpc-plugin-creator`) or custom workspace and global Skills, `/compact` to summarize and compact context, or `/new` to start a fresh session. Whenever you need to reference additional files, type `@` for fuzzy relative path completion across your workspace or practice root.

When the active model has **Vision** enabled, attach local screenshots or handwritten sketches via the paperclip button; when the assistant calls `render_page_png` to inspect Typst layout, page thumbnails render inline and are fed back to the model. Hover any prior user message to edit and resend from that point, or click Stop during a turn to immediately abort streaming and any running subprocess.

## Master Switch: No UI Leftovers When Disabled

To disable the assistant completely, toggle off **Enable built-in AI assistant** at the top of **Settings → AI**, or right-click the top-bar AI icon and choose **Disable built-in AI assistant**.

When disabled, the top-bar icon, `Ctrl+J` / `⌘J` shortcut, Command Palette AI actions, and right-side panel are removed from the interface. The app does not initialize the agent runtime, read `ai.toml`, spawn background threads, or send network requests, while external MCP and CLI remain unaffected. The built-in AI assistant is mounted only in the main window and never appears in the practice window or diagnostics window.

## Providers, Credentials & Models

Configure providers, credentials, proxy, and models under **Settings → AI**. Six presets are built in—OpenAI, DeepSeek, OpenRouter, SiliconFlow, Ollama (Local), and Custom OpenAI-compatible endpoints—matching the right API format automatically while keeping every endpoint field editable.

API keys use three-tier storage:

- If `api_key_env` is set in `<dataDir>/ai/ai.toml`, the process environment variable is read first;
- Otherwise keys are stored in the OS keyring (local servers can leave the key blank);
- On minimal Linux desktops without an active secret service, keys fall back to a user-only (`0600`) `<dataDir>/ai/credentials.json` file and are never written to `ai.toml` or workspace files.

Network proxy settings follow system environment variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`) by default, with an optional explicit `http://`, `https://`, or `socks5://` override in Settings. Fetch and import models from `{base_url}/models` or add model IDs manually, configure the per-model **Vision** toggle, and adjust reasoning effort in the companion panel footer when using reasoning-capable models.

## Security Boundaries and Session Storage

All file operations enforce workspace and practice-root path sandboxing, block writes to `.git/` and frozen or archived contests and TRDs, and never expose contest or TRD unfreezing, problem or contest deletion, plugin trust or installation, or external network scraping. Session logs are stored per-workspace under `<dataDir>/ai/sessions/` and never touch workspace Git repositories.
