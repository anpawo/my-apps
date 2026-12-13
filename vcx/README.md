# vcx

Vibe Code X: a native macOS window for Claude Code, Codex and Qwen sessions, one window per session.

![A prompt typed into an empty Vibe Code X window and sent with ↵: it flies into the chat, Claude's actions fold into one block that counts them as they run, a question card asks which button style to use and 1 picks the first option, then the answer comes back with its green summary, the orange Done line and the blue Next line; / opens the command palette, /model lists Claude, Codex and Qwen, and esc closes it](docs/demo.gif)

`vcx` in a terminal opens a window on the current folder; `vcx --resume` picks a past conversation back up. Each
window drives the agent's own CLI (`claude -p` in stream-json, `codex app-server`, `agy acp`), so its hooks, skills, MCP servers
and instruction files apply as they do in the terminal; the sidebar lists them.

- **Work stays folded.** An answer's actions and notes fold into one block above its last message; a click opens it.
- **Questions in the composer.** A question card replaces the input; a number key picks an option, or type your own.
- **Every provider, one palette.** `/model` switches between Claude, Codex, Qwen and Antigravity, then the model and effort; `/codex`, `/fable` and `/opus` set provider and model in one go. Only each model's newest version is listed.
  When an account hits its usage limit, the turn carries on with the next enabled account, context included.
- **Images and pastes as chips.** A pasted picture stays a compact card that previews on click; a long paste folds
  into a `[Paste #N]` chip.
- **Sessions outlive updates.** Installing a new build moves the running windows to it, each once its turn ends, without
  restarting its agent.
- **Past mistakes come with the prompt.** GateGuard hands each agent the `ERRORS.tools.md` sections whose trigger
  matches the prompt, once per session. Qwen runs no hooks, so VCX asks GateGuard for it and adds them to the prompt.
- **Fleet sees it.** Each window reports its state to [Fleet](../fleet), which shows when it needs you.

`vcx -p "<prompt>"` runs a background job with no window and the same fallback (`--provider auto|claude|codex|qwen`,
`--output-format text|json|stream-json`).

## Install

In `rust/`, `cargo bundle --install` builds the app into `~/Applications/VCX Rust.app` (shown as "Vibe Code X") and puts the
`vcx` command in `~/.local/bin`. Run again, it upgrades what changed and leaves the rest alone; name a part to upgrade
only that one:

| Part | What it replaces | What restarts |
|---|---|---|
| `page` | the page the windows draw (`rust/template`) | nothing: open windows reload it |
| `worker` | `vcx-worker`, which holds the sessions | the workers, their sessions and agents kept |
| `app` | the app, its resources and the `vcx` command | the app, once none of its windows is in sight |

## Checking it without a window

In `rust/`, `cargo test --workspace` drives the app, its pages and its workers in windows that are never shown, on
made-up agents; `cargo test -p vcx-bundle -- --ignored` upgrades each part of an install in a
scratch folder.
