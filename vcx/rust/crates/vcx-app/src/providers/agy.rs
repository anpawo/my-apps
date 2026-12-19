use crate::quota::{Line, NO_WINDOW, Quota, READING, Sources, quota};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use vcx_config::Provider;

const TIMEOUT: Duration = Duration::from_secs(30);
/// `agy usage`'s last output, in the worker's state folder: it takes seconds to run.
pub(crate) const LAST_OUTPUT: &str = "antigravity-quota.txt";
const LABEL: &str = Provider::Agy.label();
/// The id his settings give the built-in connection.
const ACCOUNT: &str = Provider::Agy.name();
/// What `agy usage` prints on stderr when no account is signed in.
const SIGNED_OUT_ERROR: &str = "sign in";
const FIXED_PATH: [&str; 6] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];

pub(crate) struct Own;

/// `agy usage`'s stdout then stderr, empty when it cannot run or outlives its timeout. Not `agy -p /quota`: signed
/// out or offline with an expired token, print mode opens a Google login tab in his browser and hangs.
fn run(home: &Path) -> String {
    let inherited = std::env::var("PATH").unwrap_or_default();
    let local = home.join(".local/bin").to_string_lossy().into_owned();
    let path: Vec<&str> = inherited.split(':').chain([local.as_str()]).chain(FIXED_PATH).filter(|entry| !entry.is_empty()).collect();
    let mut command = Command::new("/usr/bin/env");
    command.args(["agy", "usage"]).env("PATH", path.join(":")).current_dir(std::env::temp_dir()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let Ok(mut child) = command.spawn() else { return String::new() };
    let (finished, timed_out) = mpsc::channel::<()>();
    let pid = child.id() as i32;
    let watchdog = thread::spawn(move || {
        if timed_out.recv_timeout(TIMEOUT) == Err(mpsc::RecvTimeoutError::Timeout) {
            // SAFETY: kill has no memory preconditions; the child is not reaped before the wait below.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    });
    let mut output = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut output);
    }
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut output);
    }
    let _ = finished.send(());
    let _ = watchdog.join();
    let _ = child.wait();
    output
}

/// One tab-separated row per model group: name, window, percent remaining, reset (ISO 8601). Only Gemini's: the
/// Claude and GPT models it also serves have their own lines.
fn gemini_lines(output: &str, now: f64) -> Vec<Line> {
    let lines: Vec<Line> = output.lines().filter_map(|row| {
        let fields: Vec<&str> = row.split('\t').map(str::trim).collect();
        if !fields[0].to_lowercase().starts_with("gemini") {
            return None;
        }
        let remaining: f64 = fields.get(2)?.replace('%', "").parse().ok()?;
        let reset = fields.get(3)?.parse::<jiff::Timestamp>().ok().map(|at| at.as_second() as f64);
        let text = quota(100.0 - remaining, reset, true, now);
        let weekly = fields[1].to_lowercase().contains("week");
        let agent = format!("{LABEL} · {}", fields[0].replace(" models", "").replace(" Models", ""));
        Some(if weekly { Line::new(agent, NO_WINDOW, text) } else { Line::new(agent, text, NO_WINDOW) }.of(ACCOUNT))
    }).collect();
    if !lines.is_empty() {
        return lines;
    }
    let status = if output.to_lowercase().contains(SIGNED_OUT_ERROR) { "Signed out" } else { "Not reported" };
    vec![Line::new(LABEL, status, "").of(ACCOUNT)]
}

impl Quota for Own {
    /// The last run.
    fn quick(&self, sources: &Sources) -> Vec<Line> {
        fs::read_to_string(sources.state.join(LAST_OUTPUT)).map_or_else(|_| vec![Line::new(LABEL, READING, "")], |output| gemini_lines(&output, sources.now))
    }

    fn read(&self, sources: &Sources) -> Vec<Line> {
        let output = run(sources.home);
        let lines = gemini_lines(&output, sources.now);
        // A run that reported nothing leaves the last good one for the next quick read.
        if lines.iter().any(|line| line.agent != LABEL) {
            let _ = vcx_config::write_private(&sources.state.join(LAST_OUTPUT), output.as_bytes());
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 4_102_444_800.0; // 2100-01-01T00:00:00Z

    #[test]
    fn reads_only_its_gemini_groups_and_says_when_it_reported_nothing() {
        let output = "Gemini Models\tWeekly Limit Remaining\t12%\t2100-01-03T08:05:00Z\nClaude and GPT models\t5 Hour Limit\t40%\t2100-01-01T02:00:00Z\nnoise\n";

        let lines = gemini_lines(output, NOW);

        assert_eq!(lines, [Line::new("Antigravity · Gemini", NO_WINDOW, "88% - reset Sun 09h05").of(ACCOUNT)]);
        assert_eq!(gemini_lines("", NOW), [Line::new("Antigravity", "Not reported", "").of(ACCOUNT)]);
    }

    #[test]
    fn says_signed_out_when_agy_asks_to_sign_in() {
        let output = "Error: Please sign in to view account usage. Launch the CLI without arguments to sign in.\n";

        let lines = gemini_lines(output, NOW);

        assert_eq!(lines, [Line::new("Antigravity", "Signed out", "").of(ACCOUNT)]);
    }
}
