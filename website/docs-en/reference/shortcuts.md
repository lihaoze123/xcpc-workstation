---
title: Keyboard Shortcuts
---

# Desktop Keyboard Shortcuts

Press `Ctrl+/` (`⌘+/` on macOS) anywhere in the desktop app to open the searchable **Keyboard Shortcuts** overlay, or browse the complete list under **Settings → Shortcuts**.

> **Cross-platform modifier keys**: The tables below use Linux/Windows `Ctrl` notation. On macOS, shortcuts marked with `Ctrl` automatically map to `⌘` (Command), except for the diagnostics window shortcut `Ctrl+Shift+D`.

---

## Global & Navigation

| Action | Shortcut | Scope & Notes |
| :--- | :--- | :--- |
| Command Palette | `Ctrl+K` | Global. Supports English, Chinese, and Pinyin search ranked by frecency, `>` action filtering, and `oi:` / `cp:` / `note:` / `skill:` offline wiki prefixes. |
| Toggle Built-in AI Assistant | `Ctrl+J` | Main window global (only active when the built-in AI assistant is enabled). |
| Keyboard Shortcuts | `Ctrl+/` | Global. |
| Go to the Nth sidebar space | `Ctrl+1` … `Ctrl+6` | Main navigation. Keys follow the sidebar order, by default **Training**, **Info**, **Snippets**, **Authoring**, **Tools**, **Settings**; reordering or hiding spaces in **Settings → Sidebar** shifts them accordingly. |
| Open Folder… | `Ctrl+O` | Global. Opens an existing workspace or initializes a new one based on folder state. |
| Close overlay or go back | `Esc` | Global. |

---

## Problems & Contests

| Action | Shortcut | Scope & Notes |
| :--- | :--- | :--- |
| New Problem | `Ctrl+N` | Problem list (writable workspace). |
| New Contest | `Ctrl+Shift+N` | Contest list (writable workspace). |
| Focus Search | `Ctrl+F` | Problem list. |
| Next item | `j` | Problems, Contests, Snippets, and Info Feed lists (when no input is focused). |
| Previous item | `k` | Problems, Contests, Snippets, and Info Feed lists (when no input is focused). |

---

## Info Hub (Feed & Wiki Views)

| Action | Shortcut | Scope & Notes |
| :--- | :--- | :--- |
| Next / Previous feed item | `j` / `k` (or `↓` / `↑`) | Info → Feed (when no input is focused). |
| Toggle read / unread | `m` | Info → Feed. |
| Toggle star | `s` | Info → Feed. |
| Open original link in browser | `o` | Info → Feed. |
| Refresh feed sources | `r` | Info → Feed. |
| Open new wiki tab | `Ctrl+T` | Info → Wiki. |
| Close current wiki tab | `Ctrl+W` | Info → Wiki. |
| Find in page | `Ctrl+F` or `/` | Info → Wiki. `Enter` / `Shift+Enter` go to the next / previous match; `Esc` closes. |
| Previous / next page | `[` / `]` | Info → Wiki (contents order). |

---

## Publishing & Problem Authoring

| Action | Shortcut | Scope & Notes |
| :--- | :--- | :--- |
| Switch to Statement | `Alt+1` | Publishing Studio. |
| Switch to Samples | `Alt+2` | Publishing Studio. |
| Switch to Editorial | `Alt+3` | Publishing Studio. |
| Switch to Data mode | `Alt+4` | Publishing Studio (top bar **Write \| Data** toggle). |
| Check problem data | `Ctrl+B` | Publishing Studio **Data** mode (**Bold** inside the rich text editor). |
| Toggle Properties | `Ctrl+I` | Publishing Studio / Snippets & Team Reference Document (TRD) Studio (Properties drawer; **Italic** inside the rich text editor). |
| Show / Hide Preview | `Ctrl+\` | Publishing Studio (outside the full-screen Authoring console). |
| Focus Mode | `Ctrl+Shift+F` | Publishing Studio. |
| Save current file | `Ctrl+S` | Editor (in addition to 500 ms atomic auto-save). |
| Export PDF | `Ctrl+E` | Publishing Studio / Team Reference Document (TRD) Studio (**Inline Code** inside the rich text editor). |
| Find & Replace | `Ctrl+F` | Source Editor. |
| Heading 1–3 | `Ctrl+Alt+1` / `Ctrl+Alt+2` / `Ctrl+Alt+3` | Rich Text Editor. |
| Bold | `Ctrl+B` | Rich Text Editor. |
| Italic | `Ctrl+I` | Rich Text Editor. |
| Inline Code | `Ctrl+E` | Rich Text Editor. |
| Bulleted List | `Ctrl+Shift+8` | Rich Text Editor. |
| Numbered List | `Ctrl+Shift+7` | Rich Text Editor. |
| Blockquote | `Ctrl+Shift+B` | Rich Text Editor. |

---

## Preview

| Action | Shortcut / Gesture | Notes |
| :--- | :--- | :--- |
| Zoom In | `Ctrl++` | Preview canvas. |
| Zoom Out | `Ctrl+-` | Preview canvas. |
| Fit Width | `Ctrl+0` | Preview canvas. |

---

## Developer Diagnostics

| Action | Shortcut | Notes |
| :--- | :--- | :--- |
| Open (or focus) standalone Diagnostics window | `Ctrl+Shift+D` | Opens or focuses the standalone `nsh-o11y` multi-window diagnostics panel (uses `Ctrl+Shift+D` on macOS as well); also accessible from the `Ctrl+K` Command Palette by searching for `Diagnostics`. |
