//! The heaviest programs of his account by RAM and by CPU, an app counted with all its processes.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::CStr;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const SHOWN: usize = 3;
/// The time between the two reads a CPU share is taken from.
const CPU_SAMPLE: Duration = Duration::from_millis(500);
/// Room for processes started while the list is read.
const SPARE_PIDS: usize = 64;
/// Run by a script's name, not their own.
const INTERPRETERS: [&str; 9] = ["node", "bun", "deno", "ruby", "perl", "java", "bash", "sh", "zsh"];

struct Usage {
    bytes: u64,
    /// CPU time since the process started, in nanoseconds.
    cpu: u64,
}

pub(super) fn top() -> (Vec<Value>, Vec<Value>) {
    let (before, at) = (read(), Instant::now());
    thread::sleep(CPU_SAMPLE);
    let (now, elapsed) = (read(), at.elapsed().as_nanos() as f64);
    let (mut ram, mut cpu) = (HashMap::<String, f64>::new(), HashMap::<String, f64>::new());
    for (pid, usage) in &now {
        let name = name(*pid);
        if let Some(earlier) = before.get(pid) {
            *cpu.entry(name.clone()).or_default() += usage.cpu.saturating_sub(earlier.cpu) as f64 / elapsed * 100.0;
        }
        *ram.entry(name).or_default() += usage.bytes as f64;
    }
    (heaviest(ram, "bytes"), heaviest(cpu, "percent"))
}

fn heaviest(totals: HashMap<String, f64>, unit: &str) -> Vec<Value> {
    let mut rows: Vec<_> = totals.into_iter().filter(|(_, value)| *value >= 1.0).collect();
    rows.sort_by(|(a, first), (b, second)| second.total_cmp(first).then_with(|| a.cmp(b)));
    rows.into_iter().take(SHOWN).map(|(name, value)| json!({"name": name, unit: value.round() as u64})).collect()
}

fn read() -> HashMap<i32, Usage> {
    let (numer, denom) = ticks();
    pids().into_iter().filter(|&pid| vcx_config::process::start_time(pid).is_some()).filter_map(|pid| {
        // SAFETY: rusage_info_v4 is plain data, the struct this flavor writes.
        let info = unsafe {
            let mut info: libc::rusage_info_v4 = std::mem::zeroed();
            if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast()) != 0 {
                return None;
            }
            info
        };
        // Mach ticks on Apple silicon, not nanoseconds.
        let cpu = (info.ri_user_time + info.ri_system_time) * numer / denom;
        Some((pid, Usage { bytes: info.ri_phys_footprint, cpu }))
    }).collect()
}

#[allow(deprecated)]
fn ticks() -> (u64, u64) {
    let mut base = libc::mach_timebase_info { numer: 1, denom: 1 };
    // SAFETY: the call fills the struct it is given.
    unsafe { libc::mach_timebase_info(&raw mut base) };
    (u64::from(base.numer), u64::from(base.denom.max(1)))
}

fn pids() -> Vec<i32> {
    // SAFETY: with no buffer the call only counts.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut pids = vec![0_i32; usize::try_from(count).unwrap_or(0) + SPARE_PIDS];
    // SAFETY: the size given is the buffer's, in bytes.
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), std::mem::size_of_val(pids.as_slice()) as i32) };
    pids.truncate(usize::try_from(filled).unwrap_or(0));
    pids
}

fn name(pid: i32) -> String {
    let path = path(pid);
    label(&path, || arguments(pid)).unwrap_or_else(|| format!("pid {pid}"))
}

/// An app for all its processes (every plugin-container is `Firefox`), a script for an interpreter (`python matte.py`),
/// a tool run from its version file by the tool (`claude`), otherwise the executable.
fn label(path: &str, arguments: impl FnOnce() -> Vec<String>) -> Option<String> {
    let base = Path::new(path).file_name()?.to_str()?;
    // An agent's executable can be named after its version: `<tool>/versions/2.1.318`.
    if let Some((tool, _)) = path.rsplit_once("/versions/").filter(|(_, file)| *file == base) {
        return Some(tool.rsplit('/').next().unwrap_or(tool).to_owned());
    }
    let python = base.to_lowercase().starts_with("python");
    if !python && !INTERPRETERS.contains(&base) {
        let app = path.split_once(".app/").and_then(|(app, _)| app.rsplit('/').next());
        return Some(app.unwrap_or(base).to_owned());
    }
    let interpreter = if python { "python" } else { base };
    let arguments = arguments();
    let mut rest = arguments.iter().skip(1).skip_while(|argument| argument.starts_with('-') && !["-m", "-c", "-e"].contains(&argument.as_str()));
    Some(match (rest.next().map(String::as_str), rest.next()) {
        (Some("-m"), Some(module)) => format!("{interpreter} {module}"),
        (Some("-m" | "-c" | "-e") | None, _) => interpreter.to_owned(),
        (Some(script), _) => format!("{interpreter} {}", script.rsplit('/').next().unwrap_or(script)),
    })
}

fn path(pid: i32) -> String {
    let mut buffer = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the size given is the buffer's.
    let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    buffer.truncate(usize::try_from(length).unwrap_or(0));
    String::from_utf8_lossy(&buffer).into_owned()
}

/// The command line of a process of his: the kernel gives the argument count, the executable's path, padding, then
/// each argument, all ended by a zero.
fn arguments(pid: i32) -> Vec<String> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = 0_usize;
    // SAFETY: with no buffer the call only tells the size.
    unsafe { libc::sysctl(name.as_mut_ptr(), 3, std::ptr::null_mut(), &raw mut size, std::ptr::null_mut(), 0) };
    let mut buffer = vec![0_u8; size];
    // SAFETY: `size` is the buffer's.
    if unsafe { libc::sysctl(name.as_mut_ptr(), 3, buffer.as_mut_ptr().cast(), &raw mut size, std::ptr::null_mut(), 0) } != 0 {
        return Vec::new();
    }
    buffer.truncate(size);
    let Some((count, rest)) = buffer.split_first_chunk::<4>() else { return Vec::new() };
    let executable = CStr::from_bytes_until_nul(rest).map_or(0, CStr::count_bytes);
    let rest = &rest[executable..];
    let padding = rest.iter().take_while(|byte| **byte == 0).count();
    rest[padding..].split(|byte| *byte == 0).take(usize::try_from(i32::from_ne_bytes(*count)).unwrap_or(0)).map(|text| String::from_utf8_lossy(text).into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_process_by_its_app_its_script_or_itself() {
        let told = |path: &str, arguments: &[&str]| label(path, || arguments.iter().map(|text| (*text).to_owned()).collect());

        let names = [
            told("/Applications/Firefox.app/Contents/MacOS/plugin-container.app/Contents/MacOS/plugin-container", &[]),
            told("/Users/demo/.local/share/claude/versions/2.1.318", &[]),
            told("/opt/homebrew/bin/python3.13", &["python3", "-u", "/tmp/matte.py", "--fast"]),
            told("/usr/bin/python3", &["python3", "-m", "http.server"]),
            told("/bin/zsh", &["zsh", "-c", "sleep 1"]),
            told("/usr/bin/rsync", &[]),
            told("", &[]),
        ];

        assert_eq!(names.map(|name| name.unwrap_or_default()), ["Firefox", "claude", "python matte.py", "python http.server", "zsh", "rsync", ""]);
    }

    #[test]
    fn reads_the_arguments_of_a_process() {
        let own = std::env::args().collect::<Vec<_>>();

        assert_eq!(arguments(std::process::id() as i32), own);
    }
}
