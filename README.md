# agy-tui

[English](README.md) | [简体中文](README.zh-CN.md)

[![CI](https://github.com/jswysnemc/agy-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/jswysnemc/agy-tui/actions/workflows/ci.yml)
[![Release](https://github.com/jswysnemc/agy-tui/actions/workflows/release.yml/badge.svg)](https://github.com/jswysnemc/agy-tui/releases)

`agy-tui` is a lightweight, pure-Rust terminal UI client for **Antigravity CLI (`agy`)**, built on the standard **ACP v1 ([Agent Client Protocol](https://agentclientprotocol.com))**. By default it connects directly to `agy acp` with zero configuration, and it supports parallel multi-session work, heterogeneous cross-ACP Worker orchestration, remote WeChat bridging, a full bilingual (Chinese/English) UI, and rich terminal media rendering. It also works with other standard stdio-based ACP v1 backends.

> `agy-tui` follows a lightweight, external-ACP-only architecture: it does not bundle a built-in Agent kernel, Personal Bots, Goal, Code Mode, daemon attach, or other heavy features — so it starts faster with fewer dependencies.

> Visual design is inspired by [LiteMiyu](https://github.com/miyu-agent/litemiyu), and the interaction model borrows from [sai](https://github.com/jswysnemc/sai).

---

## Table of Contents

- [Core Capabilities](#core-capabilities)
- [Installation & Quick Start](#installation--quick-start)
- [CLI Options & Subcommands](#cli-options--subcommands)
- [TUI Shortcuts & Slash Commands](#tui-shortcuts--slash-commands)
- [Multi-ACP Worker Orchestration](#multi-acp-worker-orchestration)
- [WeChat Two-Way Bridge](#wechat-two-way-bridge)
- [Themes & Custom Colors](#themes--custom-colors)
- [Third-Party ACP v1 Backend Compatibility](#third-party-acp-v1-backend-compatibility)
- [Configuration & Data Paths](#configuration--data-paths)
- [Changelog & License](#changelog--license)

---

## Core Capabilities

| Area | Highlights |
| --- | --- |
| **Deep agy integration & parallel sessions** | Zero-config connection to `agy acp` reusing local credentials; background parallel sessions with millisecond-level sidebar switching and live status badges; model switching, persisted reasoning effort, execution mode switching, and compact context/cache statistics. |
| **Heterogeneous multi-ACP Worker orchestration** | Provides the `agy-tui worker` subcommand and an independent ACP backend pool to spawn `agy` / `codex` / `claude` or custom ACP Workers, with role presets, fan-in aggregation waits, Git worktree isolation and merging, permission/path/timeout guardrails, a sidebar overview, and `Alt+1..9` quick switching. |
| **Two-way WeChat bridge & remote control** | A shared multi-instance background daemon with long-polling recovery and heartbeat reconnects; terminal QR code login, per-instance routing, remote approval for permission and question forms, plain-text configuration menus, and two-way image/video/file transfer. |
| **Rich terminal media & typography** | Box-drawing adaptive tables, Unicode/rasterized Mermaid diagrams, LaTeX formulas, standalone SVG, and inline terminal image previews (Kitty / iTerm2 / Sixel / half-block fallback); source/preview toggle for Markdown, SVG, Mermaid, and formulas; syntax highlighting for 20+ languages; word-level Diff folding; long user message folding; and interactively wrap-expanded Q&A cards. |
| **Cross-backend semantic normalization & bilingual UI** | Normalizes tool names, categories, paths, diffs, and streaming output across Codex ACP and Claude ACP; the complete Chinese/English UI and tool labels switch live via `/lang` or `--lang` and persist automatically (Chinese labels or semantic English verbs like `Ran` / `Read` / `Edited` / `Explored`). |
| **Multi-platform input & low-latency rendering** | `Shift+Enter` newline, external editor (`Ctrl+G`), `Ctrl+H` input history search, async `/` `#` `@` completion and slash subcommand completion, `/overview` message overview, `/context info` context inspector, `/width` transcript width, Windows/Linux clipboard image paste, drag-to-select auto-copy, and DEC Mode 2026 synchronized frame updates. |

---

## Installation & Quick Start

### Prebuilt Binaries

Download the archive for your platform and the `SHA256SUMS.txt` checksum file from [GitHub Releases](https://github.com/jswysnemc/agy-tui/releases):

- Windows: `x86_64` (`.zip`)
- Linux: `x86_64`, `aarch64` (`.tar.gz`)
- macOS: `arm64`, `x86_64` (`.tar.gz`)

### Build from Source

Requires the Rust Stable toolchain:

```bash
cargo install --path .
```

> Local build note: `.cargo/config.toml` enables Rust's bundled `rust-lld` linker for the Windows GNU target (`x86_64-pc-windows-gnu`), so local builds work without system MinGW `libgcc`/`libgcc_eh`. Linux, macOS, and the MSVC toolchain are unaffected.

### Quick Start

```bash
# Connect directly to agy acp in the current directory
agy-tui

# Pass extra backend launch arguments (e.g. sandbox mode)
agy-tui --cmd "agy acp --sandbox"

# Choose a workspace or resume a session directly
agy-tui --cwd /path/to/workspace
agy-tui --resume <session-id>

# Pick a theme, transparent background, UI language (zh/en), or enable WeChat bridge
agy-tui --theme catppuccin-mocha --transparent
agy-tui --lang en --wechat

# Offline preview of tables, code blocks, diffs, thought folding, and rich media typography
agy-tui --demo
```

### Switching Between Chinese and English

- At launch: `agy-tui --lang en` starts the full English UI (`--lang zh` for Chinese; the legacy `--tool-labels` flag is still accepted).
- In session: `/lang en` / `/lang zh` / `/lang toggle` switches UI copy, tool labels, command completion, and help immediately, and persists the preference.

---

## CLI Options & Subcommands

### Main Program Options

| Option | Description |
| --- | --- |
| `--acp <ALIAS\|COMMAND>` (alias `--ACP`) | Select an ACP backend alias or full command (e.g. `agy` / `codex` / `claude` / `agy acp --sandbox`) |
| `--cmd <COMMAND>` | Backward-compatible backend launch command, equivalent to `--acp`; defaults to `"agy acp"` |
| `--yolo` / `--plan` / `--mode <MODE>` | Start in YOLO / Plan mode, or specify the initial execution mode (`default` / `accept-edits` / `yolo` / `plan`) |
| `--cwd <DIR>` | Session working directory (defaults to the current directory) |
| `-r, --resume <SESSION_ID>` | Resume the specified session directly on startup |
| `--theme <ID>` | Select a built-in or custom theme ID |
| `--transparent` | Use a transparent background, inheriting the host terminal background |
| `--no-sidebar` | Hide the right sidebar on startup |
| `--lang <zh\|en>` | Switch the full UI and tool label language (alias `--language`, compatible with legacy `--tool-labels`) |
| `--wechat` / `--no-wechat` | Force-enable or disable the WeChat bridge for this session (overrides saved preferences) |
| `--demo` | Offline rendering preview mode without spawning a backend process |

> `agy-tui` does not ship a built-in kernel or a `--builtin` flag; a legacy `builtin` default backend automatically falls back to the external `agy acp`.

### Top-Level Subcommands

- `agy-tui worker <spawn|send|wait|backends|merge|list|status|cancel|close>`: orchestrate parallel Worker sessions from a running Agent.
- `agy-tui wechat <login|send-file|send-text|status|daemon>`: WeChat QR login, message/media sending, and daemon management.

---

## TUI Shortcuts & Slash Commands

### Input & Message Scheduling

| Shortcut / Command | Description |
| --- | --- |
| `Enter` / `Shift+Enter` (`Ctrl+J`) | Send message / insert newline (multi-line input supports `↑`/`↓` across lines) |
| `Ctrl+S` / `↑` (empty input) | Steer immediately while generating (or send the queue head) / recall a queued message to the input box |
| `/queue [queue\|steer\|toggle\|send\|pop\|clear]` | Switch between Queue and Steer modes, or manage the pending queue |
| `Ctrl+A` / `Ctrl+E` | Move cursor to the start / end of the input (`Home`/`End` move to the start/end of the current line) |
| `Ctrl+G` (alias `Alt+G`) | Edit the input text in `$VISUAL` / `$EDITOR` (defaults to `notepad.exe` on Windows) and write it back |
| `Ctrl+H` | Search the session input history and recall an entry (`Enter` accepts, `Esc` cancels) |
| `/` · `#` · `@` | Trigger commands, Skills (`SKILL.md`), and workspace file completion popups (`Tab` completes, `Enter` confirms) |
| `Ctrl+V` / `Alt+V` / drag image | Paste clipboard screenshots, image files, or paths (atomic chips can be removed with one keypress) |
| `/image [path]` (aliases `/img`, `/paste`) | Attach an image from the clipboard or a specified local path |

### Sessions, Navigation & Observability

| Shortcut / Command | Description |
| --- | --- |
| `/resume` · `/new [dir]` · `/clear` | Search and resume previous sessions (`Tab` switches between current directory and all sessions) / start a new parallel session (optionally in a directory) |
| `/model` · `/effort` · `/perm` (compatible with `/mode`) | Interactively switch model, reasoning effort, and execution permission mode (preferences are persisted per ACP backend and applied automatically) |
| `/context info` · `/width` | Open the interactive context inspector (tools, skills, system prompt, and usage breakdown) / switch and persist transcript display width (narrower / wider / full) |
| `/overview [on\|off]` | Enable or disable the right-side message overview; hover to preview and click to jump by turn |
| `Shift+Tab` | Cycle execution modes (`default` / `accept-edits` / `plan`) |
| `Ctrl+B` / `/sidebar` / top-right `[◂]` `[▸]` | Show or hide the right sidebar (project identity, subagents, todos, context/usage, workers, and recent sessions) and persist the state |
| `Alt+1..9` | Jump directly to the 1st through 9th priority Worker session in the sidebar |
| Top-right `[more (N) ▾]` | Open the full session user-message jump popup and jump directly to the selected question |
| `Ctrl+T` / `/todos [compact\|expand\|toggle]` | Toggle the bottom Todos dock, or configure compact single-line / expanded defaults (aliases `/todo`, `/tasks`) |
| `/thought [compact\|preview\|expanded\|toggle]` | Configure thinking blocks as a single-line summary, a 3-line tail preview, or fully expanded |
| `Ctrl+O` | Expand or collapse all thinking and tool details (long user messages over 8 lines fold automatically and can be stepped or fully expanded; question cards show full Q&A details by default after answering) |
| `PgUp` / `PgDn` / wheel / `End` | Scroll the transcript or long question drawer (the transcript scrollbar appears on hover) / jump back to the bottom and resume auto-follow |
| `Esc` | Cancel the current generation / close an overlay / clear the input |

### Appearance, Copy & WeChat Management

| Shortcut / Command | Description |
| --- | --- |
| `/theme [id\|reload\|export\|dir]` | Switch themes, hot-reload custom colors, export a 44-color template, or view the theme directory |
| `/bg` | Toggle opaque themed background vs. transparent background |
| `/lang [zh\|en\|toggle]` | Switch the full Chinese/English UI and tool labels and persist the preference |
| `/wechat [on\|off\|login\|status]` | Manage the current session's WeChat bridge, open the QR login overlay, or check status (alias `/wx`) |
| Left-button drag / `/copy [n\|all]` | Drag to select and auto-copy on release (strips decorations and soft wraps) / copy the nth-last or all conversation Markdown |
| `/mouse` | Toggle mouse capture (disable it or hold `Shift` for native terminal selection) |
| `/help` · `/quit` | View built-in help / exit `agy-tui` |

---

## Multi-ACP Worker Orchestration

On startup, `agy-tui` listens on a local loopback control port protected by a random auth token and injects the control environment variables into the host session. A running Agent can use `agy-tui worker` to spawn and manage multiple independent ACP backend processes; the sidebar's dedicated Worker section shows live status and supports click-to-switch interaction.

### Common Subcommands

```bash
# Spawn a default agy Worker and wait synchronously for the first turn
agy-tui worker spawn --name reviewer --wait --prompt "Review the current branch changes for risks"

# Spawn a heterogeneous ACP Worker (supports built-in aliases agy/codex/claude or a full command)
agy-tui worker spawn \
  --name codex-worker \
  --acp "npx -y @agentclientprotocol/codex-acp" \
  --cwd /path/to/repo \
  --permission ask \
  --prompt "Analyze the build configuration"

# Specify model, reasoning effort, and automatic one-shot cleanup
agy-tui worker spawn --acp agy --model hydrogen --effort low --oneshot --wait --prompt "Summarize module responsibilities"

# Send follow-up instructions to a live Worker (reusing the full conversation context)
agy-tui worker send codex-worker --wait "Add corresponding fix suggestions"

# Use a role preset, group, directory allowlist, and isolated Git worktree
agy-tui worker spawn \
  --name fix-auth \
  --role coder \
  --group sprint-1 \
  --worktree \
  --scope ./src/auth \
  --timeout 180 \
  --prompt "Fix the token refresh race and add unit tests"

# Wait for a whole group, inspect backend capabilities, and merge worktree changes
agy-tui worker wait --group sprint-1 --json
agy-tui worker backends --json
agy-tui worker merge fix-auth

# List workers, query the latest reply, cancel or clean up
agy-tui worker list --json
agy-tui worker status codex-worker --last
agy-tui worker cancel codex-worker
agy-tui worker close codex-worker
agy-tui worker close --all
```

### Key Mechanisms

- **Sync, async, and fan-in aggregation**: `--wait` blocks until a single Worker finishes; without `--wait` the Worker runs in the background and injects its result into the parent session as `[Worker reply]` on completion. For parallel Workers, combine `--group` with `worker wait --group` for barrier waits and deduplicated batching.
- **Role presets and strict configuration validation**: Built-in `researcher` / `coder` / `reviewer` / `qa` role presets with support for custom configuration; if `--model` or `--effort` cannot match the target ACP backend, it fails immediately and lists the available choices.
- **Permission, directory, timeout, and worktree guardrails**: Supports `ask` / `readonly` / `auto` / `deny` permission policies, `--scope` write-directory allowlists, `--timeout` per-turn hard limits, and `--worktree` isolated branch work; includes limits on maximum concurrent live Workers (8) and maximum nesting depth (2).
- **Live sidebar observability and hotkeys**: The sidebar Worker section summarizes pending, error, and running states; pending and error entries float to the top, with click or `Alt+1..9` quick switching.

---

## WeChat Two-Way Bridge

`agy-tui` includes a shared multi-instance WeChat bridge daemon that lets multiple terminal windows share one WeChat account for remote conversations, approvals, and file transfer.

### Enabling & CLI Tools

```bash
# 1. Terminal QR code login (or run /wechat login inside the TUI to open the QR overlay)
agy-tui wechat login

# 2. Connect the WeChat daemon at launch (or run /wechat on / /wechat auto on inside the TUI)
agy-tui --wechat

# 3. Send text, images, videos, or files from the CLI (100 MB per-file limit)
agy-tui wechat send-text "Build complete"
agy-tui wechat send-file ./report.pdf --caption "Daily analysis report"
agy-tui wechat send-file ./screenshot.png --kind image

# 4. Check account, daemon, and recent session context status
agy-tui wechat status
```

### WeChat-Side Interactions & Commands

- **Inbound media & multi-image staging**: Supports plain text, images (AES-128-ECB auto-decrypted and sent to the model as multimodal input), and transcribed voice text; stage multiple images with `/end [note]` to submit together, or `/cancel` to clear. File and video attachments are automatically downloaded, decrypted, and cached locally (32 MB limit).
- **Multi-instance routing**: Send `/ls` to list all online instances, `/use <N>` to switch the default target, or use `#N <text>`, `@N <text>`, or `#project <text>` prefixes for one-off directed sends.
- **Remote approvals & forms**: Reply to permission cards with the option number or `y`/`n`/`allow`/`deny`; question forms support single-select, multi-select, free-text additions, and per-question answering.
- **Session & configuration commands** (Chinese aliases also supported):
  - Read-only queries (safe to run while a permission/question card is pending): `/help`, `/now`, `/status`, `/todo`, `/tail [N]`, `/diff [path]`, `/bg`, `/pending`, `/last [N]`
  - Configuration (numbered interactive menus): `/model`, `/effort`, `/mode`, `/queue`
  - Session & control: `/new [dir]`, `/ws [dir]`, `/resume [keyword|all]`, `/stop`, `/cancel`

---

## Themes & Custom Colors

Includes **14 built-in themes**. Run `/theme` to preview and switch with the 5-color palette on the right (`Esc` reverts, `Enter` persists):

- **Dark themes (10)**: `miyu-lavender` (default), `miyu-night`, `catppuccin-mocha`, `rose-pine`, `kanagawa-wave`, `nord`, `everforest-dark`, `gruvbox-dark`, `dracula`, `miyu-forest`
- **Light themes (3)**: `catppuccin-latte`, `miyu-day`, `miyu-paper`
- **Transparent theme (1)**: `terminal` (inherits the host terminal background)

### Custom JSON Colors

Place theme files in the custom theme directory (run `/theme dir` to see the path) and hot-load them via `/theme` or `/theme reload`:

1. **Export a template**: Run `/theme export my-ocean` to export a complete 44-color JSON template for the current theme and copy its file path.
2. **Seed color derivation**: Fill in only `base` and `seed` to automatically generate a harmonious palette via the Material Design 3 HCT algorithm.
3. **Partial or full overrides**: Override any color slot under `colors` as needed (supports `#RRGGBB`, `#RGB`, `transparent`/`reset`, and both `snake_case` and `kebab-case`).

```json
{
  "name": "Deep Ocean (custom)",
  "base": "catppuccin-mocha",
  "seed": "#38bdf8",
  "transparent": false,
  "colors": {
    "background": "#0f172a",
    "accent": "#38bdf8",
    "picked": "#c084fc",
    "code_keyword": "#f472b6"
  }
}
```

---

## Third-Party ACP v1 Backend Compatibility

Besides the default `agy` integration, any Agent implementing standard **ACP v1 (`protocolVersion: 1`, JSON-RPC 2.0 over stdio)** can connect via `--acp` (or the compatible `--cmd` option):

| Backend / Agent | Integration | Example Launch Command |
| --- | --- | --- |
| **Gemini CLI** | Native ACP | `agy-tui --cmd "gemini --acp"` |
| **OpenCode** | Native ACP | `agy-tui --cmd "opencode acp"` |
| **Claude Code** | Official ACP adapter | `agy-tui --cmd "npx -y @agentclientprotocol/claude-agent-acp"` |
| **OpenAI Codex CLI** | Official ACP adapter | `agy-tui --cmd "npx -y @agentclientprotocol/codex-acp"` |
| **GitHub Copilot CLI** | Native ACP | `agy-tui --cmd "copilot --acp"` |
| **Goose** | Native ACP | `agy-tui --cmd "goose acp"` |
| **Kiro CLI** | Native ACP | `agy-tui --cmd "kiro-cli acp"` |
| **Cursor CLI** | Native ACP | `agy-tui --cmd "agent acp"` |
| **Other ACP v1 Agents** | Any stdio ACP server | `agy-tui --cmd "<binary> [args...]"` |

Compatibility notes:

- **Credential reuse**: Log in or configure API keys in the target Agent CLI first; `agy-tui` reuses the local credentials directly.
- **Protocol coverage**: Implements `initialize`, `session/new`, `session/load`, `session/list`, `session/prompt` (text and Base64 images), `session/cancel`, `session/set_config_option`, `session/set_mode`, `session/request_permission`, `elicitation/create`, `fs/read_text_file`, `fs/write_text_file`, and the full set of `session/update` streaming events; `terminal = false` (command execution is handled by the backend). Missing optional extensions degrade gracefully without affecting basic conversations.
- **Using `npx` on Windows**: In PowerShell/CMD, use `npx.cmd` (e.g. `--cmd "npx.cmd -y @agentclientprotocol/codex-acp"`), or install the adapter globally and reference the executable name directly.

---

## Configuration & Data Paths

| Platform | Config directory (preferences, themes, WeChat state) | Cache directory (clipboard screenshots, inbound media) |
| --- | --- | --- |
| Linux / macOS | `$XDG_CONFIG_HOME/agy-tui` (default `~/.config/agy-tui`) | `$XDG_CACHE_HOME/agy-tui` (default `~/.cache/agy-tui`) |
| Windows | `%APPDATA%\agy-tui` | `%LOCALAPPDATA%\agy-tui` |

When upgrading from the older `litemiyu-acp` name, existing preferences are migrated automatically on first launch.

- User preferences, language, reasoning effort, and transcript width are stored in `prefs.json` in the config directory; ACP backend configuration is stored separately in `acp.json` (it also reads the legacy `acp` field from `models.json` and preserves all other fields in that file).
- Note: `agy-tui` has no built-in Agent kernel and does not maintain a built-in model catalog, Bots / Goal / scheduled tasks, Memory / Knowledge / Code Mode, or a remote configuration service.

---

## Changelog & License

- See [CHANGELOG.md](CHANGELOG.md) for detailed release notes.
- Markdown line wrapping, tables, the lexer/highlight table (`resources/code.json`), and color inspiration are based on [miyu-agent/litemiyu](https://github.com/miyu-agent/litemiyu). Released under the `AGPL-3.0-or-later` license.

### Friendly Link

- [LINUX DO](https://linux.do/) — a community for developers.