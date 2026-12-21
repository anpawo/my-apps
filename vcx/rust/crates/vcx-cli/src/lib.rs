//! The command line of the app. `vcx-rust` is its only binary (built by `vcx-app`): it parses here, opens
//! windows itself (`Command::App`) and hands every other command to [`run`].
//! `~/.local/bin/vcx` is a link to it, which opens the app through `open` (`launcher`).
//!
//! - Here, against the running app: `--cwd`/`-C <folder>`, `--resume`/`-r [id]`, `--focus`, `--` and bare
//!   words (the first prompt), `--sessions`, `--send <window> [--from <window>] <text…|->`, `--set-dir <window|self>
//!   <folder>`, `--set-model <window|self|all> [provider] [model] [effort]`, `--set-account <window|self> <account> [prompt]`, `--close <window>`, `--version`, `--help`,
//!   `--runtime-protocol`; and `--windowless` (the app with no window shown, for checks).
//! - A background run (`vcx_headless::run`): `-p`/`--print`/`--headless`, `--ensure-qwen`, `--check-denied-tools` and
//!   `--check-tools` (what a run's own permission hooks call), and with `-p`
//!   `--provider`, `--codex`, `--output-format`, `--input-format`, `--model`, `--resume`, `--fork-session`,
//!   `--session-id`, `--session-id-format`, `--system-prompt`, `--append-system-prompt`,
//!   `--append-system-prompt-file`, `--json-schema`, `--tools`, `--allowedTools`, `--disallowedTools`,
//!   `--setting-sources`, `--settings`, `--mcp-config`, `--permission-mode`, `--effort`, `--max-turns`, `--add-dir`,
//!   `--strict-mcp-config`, `--disable-slash-commands`, `--no-session-persistence`, `--dangerously-skip-permissions`,
//!   `--restricted`, `--verbose`, `--include-partial-messages`, `--cwd`.

pub mod chart;
pub mod commands;
pub mod control;
pub mod fleet;
pub mod launcher;
pub mod parse;

pub use commands::{Context, run};
pub use parse::{Command, EVERY_WINDOW, Open, USAGE, parse};
