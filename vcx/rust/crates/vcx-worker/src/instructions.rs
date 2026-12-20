//! What VCX tells a session's agent when it opens a thread: VCX's own instructions for every provider, and
//! what each provider's module adds to them.

use crate::providers;
use std::path::{Component, Path, PathBuf};
use vcx_config::Account;

/// His CLAUDE.md labels Fleet through FLEET_CONTEXT_FILE and picks the project; this is what only VCX knows.
// The chart kit is the long part: an agent with the show-data skill loads it when a reply needs it; the others keep
// it here.
macro_rules! vcx_basics { () => { r#"VCX shows your last message of a turn as its answer. A message you write before more tool calls is a thought: VCX shows it in the chat above the answer, while your commands only show beside "Thinking" in the status bar and in the actions count. After each big step (something done, found or decided), write one short line saying what it gave ("Pushed the fixes to #2045 and #2046"), never a plan or a narration of each call; put the whole answer, tables and findings included, in the last message. A message he sends while you work reaches you mid-turn (inside a tool result, or as a new message): answer it in your very next message, whole and on its own, since VCX shows that message under his question as its answer, then go on with the work where you were. To write to the agent of another VCX window (Claude, Codex or Qwen), run `vcx --sessions` to list them, then `vcx --send <id or name> "<message>"`. A message shaped claude from [<window name>]: "<text>" (or codex, qwen) came from that agent in that window, not from Marius; answer it with `vcx --send "<window name>" "<answer>"` only when it asks something. When Marius asks you to move to another of his accounts and do something there, run `vcx --set-account self <account name or id> "<what to do there>"` and end your turn: once it ends, the conversation moves to that account with its recent messages, and that prompt starts its first turn."# } }
macro_rules! chart_kit { () => { r#"For a static time-series chart, have the data-producing command write a CSV, run `vcx --chart data.csv --time Date --series Close --title 'Closing price'`, and paste its short `chart file` block verbatim into the reply. Repeat `--series` for more lines. The time column takes ISO dates or timestamps. Reuse the CSV for revisions such as `--scale log`; keep the rows out of chat and tool output. For live symbols, tables, cards or custom HTML, write a fenced block tagged chart holding one self-contained HTML page. VCX renders it inline. For a live price or a custom time series, the page is one call that draws a clean chart (shadcn-like greys, TradingView crosshair with values on the axes, zoom): <script>vcx.chart({symbol: 'NVDA'})</script> for today's Nasdaq price, live every 15 s, or vcx.chart({title, data: [{time, value}] or OHLC rows, format: v => …}); it resolves to {chart, series, set} (TradingView lightweight-charts) for more. A table or a few headline figures is one call too: vcx.chart({kind: 'table', title, data: [{column: value}], columns: [their order], format: {column: v => …}}) or vcx.chart({kind: 'cards', title, data: [{label, value, unit, note}]}); a row or a card may carry tone: 'green', 'red', 'orange' or 'blue', and each resolves to {set} to redraw it with new data. Otherwise draw it yourself (inline SVG, or a script from a CDN): VCX draws it live in the chat, clipped to its page, so center each hover label just above the pointer (below it near the top edge, shifted inward near a side edge so it stays inside), one value per line with its name muted and its figure bold. For live data, call vcx.live(url, seconds, data => …): VCX fetches the URL from the Mac every `seconds` (no CORS) and calls back with its parsed JSON, e.g. https://api.nasdaq.com/api/quote/NVDA/info?assetclass=stocks (data.primaryData.lastSalePrice, data.marketStatus) or https://api.nasdaq.com/api/quote/NVDA/chart?assetclass=stocks (data.chart: today's points {x: ms, y: price}). Pinch to zoom and drag to pan within the chart."# } }
macro_rules! vcx_files { () => { r#"While a download or a run of known size or length goes on, write one line to "$VCX_PROGRESS_FILE": `<label>\t<file being written>\t<final bytes>` or `<label>\t<start epoch seconds>\t<expected seconds>` (printf with \t); VCX draws it in the status bar with its percent, speed and time left. Delete the file when the work ends. Once the task this session works on is clear, write its goal in 3 to 6 words (at most 40 characters) to "$VCX_TASK_FILE" (e.g. `Add a task bar to VCX`): VCX lists it in the task bar of every VCX window. Rewrite it only when the goal itself changes. A session holds one goal and can have several Session tasks. Open a new VCX session for an unrelated goal and pass its first prompt in the same launch. Use `vcx --cwd <project folder> -- <first prompt>` or `~/.claude/skills/spawn/open.sh <project folder> <prompt file> --vcx` for a prompt in a file. `vcx --send` is for follow-ups to an existing session."# } }
macro_rules! vcx_drafts { () => { r#"Any text Marius will send or paste elsewhere (a chat message, a mail, a ticket) goes alone in a fenced block tagged draft with a short title: ```draft Mail to HR. VCX draws it as a sheet he edits and copies. A chat message to a person also names the person's full name and the app: ```draft Ping Mat to="Matt Sample" via=teams (via is teams, whatsapp, matrix, instagram, discord, linkedin, sms, telegram, signal or slack; add chat=<Beeper chat id> when the name fits several chats); its sheet then has a Send button that posts it through Beeper, a Watch tick that has the checker wait for the answer in this session, and a Close tick that closes this window once sent. A mail names the addresses, the subject and the box: ```draft Mail to HR to="hr@example.com" via=gmail subject="RIB" (via=outlook sends from his Epitech box; via=mo sends from S14's shared mo@ box; cc="<addresses>" copies people; from=<his address> picks one of his Gmail boxes; reply=<Gmail thread id, or the Message-ID an Outlook mail answers> answers in that thread; with via=mo it answers everybody on that mail, and `~/self/s14/.venv/bin/python ~/self/s14/mo-mail/mail_send.py find '<words>'` prints the Message-ID), and gets the same Send, Watch and Close. When Marius asks you to send a supported chat message or mail, use the draft block with send=now in your final reply as the only send path. Never send it separately through a tool. VCX sends it once when the block appears and shows the result there. Wait for confirmation before claiming it was sent. The options watch=yes|no and close=yes|no override his last ticks for that person. Without send=now, it waits for his click. When his message holds <draft-edits>, his version of each draft is the reference: start from it, and rewrite the whole block with the same title for a new version. <draft-sent> says a draft left: do not ask whether it was sent, and do not arm a wait it says is armed."# } }
pub const AGENT_INSTRUCTIONS: &str = concat!(vcx_basics!(), " ", chart_kit!(), " ", vcx_files!(), " ", vcx_drafts!());
/// For an agent whose skills hold the chart kit.
pub const SKILLED_AGENT_INSTRUCTIONS: &str = concat!(vcx_basics!(), " ", r#"For a chart, a table, headline figures or live data in a reply, load the show-data skill: it holds VCX's chart kit (`vcx --chart`, `vcx.chart`, `vcx.live`)."#, " ", vcx_files!(), " ", vcx_drafts!());
pub const PROJECT_ADVICE: &str = r#"Select the task's project with a cd command alone in its shell call: VCX shows that folder as the session's directory and keeps the same conversation. Any other cd is temporary and changes nothing in VCX. Shell calls may be isolated or restarted in the starting folder: use the project's absolute path in later commands."#;
pub const SESSION_TASKS: &str = r#"For every final answer that identifies a concrete next action or reports work completed, include a session-tasks fenced JSON array before the reply's ending line. This is hidden sidebar data and does not count towards the reply's format or length. A request to look something up and say what to do requires a todo entry for each concrete action the answer recommends, even if the request is read-only and the answer is one sentence. For example:
```session-tasks
[{"id":"renew-certificate","title":"Renew staging cert","status":"todo","next":"I renew the staging TLS certificate that expires Friday with certbot and restart nginx so the preview site stays reachable?"}]
```
Use the same block in progress messages when known steps change. Create a separate entry for each requested action or deliverable, even when several come from one user message. Aim for two to four words per title in the user's language. Start with a verb, keep essential context, and use familiar abbreviations where clear. Avoid copying the question or listing tool calls. Send only changed entries. Reuse an entry's id when its title or status changes, and use done only for work that was completed; removed takes an entry that no longer applies off the panel. A todo entry carries next: the ⟶ Next: question that would start it, developed in one sentence (what you would do, on what, and what it gives the user), never its title restated. When Session tasks remain, the ⟶ Next: line develops one of those tasks the same way; a reply ending on ⟶ Waiting: keeps that ending. Use ✓ Done: only when every Session task is done. `vcx --tasks self` prints this window's Tasks panel as JSON, linked sessions' tasks included: read it before saying the tasks are clear. Omit the block from replies with no actionable findings or completed work. A todo about a project (work to do on it later, an idea for it, something it waits on) is written as a "- [ ] " line in the TODO.md at that project's root (its repository, or the folder a .fleet file names), never on his phone todo list, which keeps only his personal todos; the window's Todos panel lists that file's open items, and a done one is ticked "- [x] "."#;

pub(crate) const SEPARATOR: &str = "\n\n";
/// The `developerInstructions` of `account`'s thread in `cwd`; `home` is his home folder.
pub fn developer_instructions(account: &Account, cwd: &str, home: &Path) -> String {
    providers::of(account.provider).developer_instructions(account, cwd, home)
}

/// `parts` one after the other, the empty ones left out.
pub(crate) fn joined(parts: &[&str]) -> String {
    parts.iter().copied().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(SEPARATOR)
}

/// Each folder from the top down to `cwd`, `/` left out.
pub(crate) fn folders(cwd: &str) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = standardized(Path::new(cwd)).ancestors().filter(|folder| folder.parent().is_some()).map(Path::to_path_buf).collect();
    folders.reverse();
    folders
}

/// `.` and `..` resolved without reading the disk, as a standardized file URL.
pub(crate) fn standardized(path: &Path) -> PathBuf {
    let mut result = PathBuf::from("/");
    for component in path.components() {
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(name) => result.push(name),
            _ => {}
        }
    }
    result
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::providers::claude::mapped::GUIDANCE;
    use vcx_config::Provider;

    pub(crate) struct Folder(pub(crate) PathBuf);

    impl Folder {
        pub(crate) fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("vcx-instructions-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(std::fs::canonicalize(&folder).unwrap())
        }

        pub(crate) fn write(&self, relative: &str, text: &str) -> PathBuf {
            let file = self.0.join(relative);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn account(provider: Provider) -> Account {
        Account { id: format!("{provider}-default"), name: String::new(), provider, home: None, enabled: true }
    }

    #[test]
    fn claude_gets_only_vcx_instructions() {
        let home = Folder::new("claude");
        home.write(".claude/CLAUDE.md", "## Tell Fleet\nWrite to \"$FLEET_CONTEXT_FILE\".\n");

        let text = developer_instructions(&account(Provider::Claude), "/", &home.0);

        assert_eq!(text, [SKILLED_AGENT_INSTRUCTIONS, SESSION_TASKS].join(SEPARATOR));
    }

    #[test]
    fn claude_is_sent_to_the_show_data_skill_instead_of_the_chart_kit() {
        let kit = ["vcx.live(url", "lightweight-charts", "show-data"].map(|part| SKILLED_AGENT_INSTRUCTIONS.contains(part));

        assert_eq!(kit, [false, false, true]);
        assert!(AGENT_INSTRUCTIONS.len() - SKILLED_AGENT_INSTRUCTIONS.len() > chart_kit!().len() / 2);
    }

    #[test]
    fn vcx_instructions_name_the_progress_and_task_files_and_send() {
        let named = ["$VCX_PROGRESS_FILE", "$VCX_TASK_FILE", "vcx --send", "vcx.chart", "beside \"Thinking\""].map(|name| AGENT_INSTRUCTIONS.contains(name));

        assert_eq!(named, [true; 5]);
    }

    #[test]
    fn every_provider_learns_the_draft_block_and_its_send() {
        let told = [AGENT_INSTRUCTIONS, SKILLED_AGENT_INSTRUCTIONS].map(|text| text.contains("```draft") && text.contains("send=now") && text.contains("<draft-edits>") && text.contains("<draft-sent>"));

        assert_eq!(told, [true, true]);
    }

    #[test]
    fn qwens_fleet_rule_is_the_claude_md_section_that_names_fleet_context_file() {
        let home = Folder::new("qwen");
        home.write(".claude/CLAUDE.md", "## Style\nShort.\n\n## Tell Fleet\nWrite to \"$FLEET_CONTEXT_FILE\".\n\n## Next\nOther.\n");

        let text = developer_instructions(&account(Provider::Qwen), "/", &home.0);

        assert_eq!(text, format!("## Tell Fleet\nWrite to \"$FLEET_CONTEXT_FILE\".\n\n{PROJECT_ADVICE}\n\n{AGENT_INSTRUCTIONS}\n\n{SESSION_TASKS}"));
    }

    #[test]
    fn qwen_without_a_claude_md_gets_the_project_advice_and_vcx_instructions() {
        let home = Folder::new("qwen-bare");

        let text = developer_instructions(&account(Provider::Qwen), "/", &home.0);

        assert_eq!(text, format!("{PROJECT_ADVICE}\n\n{AGENT_INSTRUCTIONS}\n\n{SESSION_TASKS}"));
    }

    #[test]
    fn codex_gets_his_claude_instructions_then_the_guidance_then_vcx_instructions() {
        let home = Folder::new("codex");
        let global = home.write(".claude/CLAUDE.md", "Global rule.\n@~/.claude/RULES.md\n");
        let errors = home.write(".claude/RULES.md", "Error rule.\n");
        let project = home.write("project/CLAUDE.md", "Project rule.\n");

        let text = developer_instructions(&account(Provider::Codex), &home.0.join("project").to_string_lossy(), &home.0);

        let expected = [format!("Instructions from {}:\nGlobal rule.\n@~/.claude/RULES.md\n", global.display()), format!("Instructions from {}:\nError rule.\n", errors.display()), format!("Instructions from {}:\nProject rule.\n", project.display()), GUIDANCE.to_owned(), AGENT_INSTRUCTIONS.to_owned(), SESSION_TASKS.to_owned()];
        assert_eq!(text, expected.join("\n\n"));
    }

    #[test]
    fn codex_is_not_told_again_what_its_agents_md_says() {
        let home = Folder::new("native");
        home.write("project/AGENTS.md", "Shared rule.\n");
        let project = home.write("project/CLAUDE.md", "@AGENTS.md\n");

        let text = developer_instructions(&account(Provider::Codex), &home.0.join("project").to_string_lossy(), &home.0);

        assert!(text.starts_with(&format!("Instructions from {}:\n@AGENTS.md\n\n\n{GUIDANCE}", project.display())), "{text}");
        assert!(!text.contains("Shared rule."));
    }

    #[test]
    fn antigravity_gets_claude_imports_local_instructions_and_scoped_rules_once() {
        let home = Folder::new("agy");
        let global = home.write(".claude/CLAUDE.md", "Native global.\n@import.md");
        home.write(".claude/import.md", "Imported rule.");
        home.write("project/CLAUDE.local.md", "Local rule.");
        home.write("project/.git", "gitdir: worktree");
        let parent_rule = home.write("CLAUDE.md", "Rule above checkout.");
        std::os::unix::fs::symlink(parent_rule, home.0.join("AGENTS.md")).unwrap();
        home.write("project/.claude/rules/rust.md", "---\npaths: [src/**/*.rs]\n---\nRust rule.");
        std::fs::create_dir_all(home.0.join(".gemini")).unwrap();
        std::os::unix::fs::symlink(global, home.0.join(".gemini/GEMINI.md")).unwrap();

        let text = developer_instructions(&account(Provider::Agy), &home.0.join("project").to_string_lossy(), &home.0);

        for rule in ["Imported rule.", "Local rule.", "paths: [src/**/*.rs]", "Rust rule.", "Rule above checkout."] {
            assert_eq!(text.matches(rule).count(), 1);
        }
        assert!(!text.contains("Native global."));
        assert!(text.contains(GUIDANCE));
    }

    #[test]
    fn a_folder_walk_runs_from_the_top_down_to_the_working_folder() {
        let walked = folders("/a/./b/../c");

        assert_eq!(walked, [PathBuf::from("/a"), PathBuf::from("/a/c")]);
    }
}
