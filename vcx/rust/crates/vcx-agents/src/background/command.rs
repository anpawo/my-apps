//! Runs one command of a background turn to its end: its output read line by line as it comes, its whole process
//! group killed when it runs too long or the run is stopped by a signal.

use super::{Environment, Failure};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

const CHUNK: usize = 64 * 1024;
/// A shell's status for a process a signal ended is this plus the signal.
const SIGNAL_STATUS: i32 = 128;
/// How often the end of a command whose pipes closed is looked at.
const REAP_POLL: Duration = Duration::from_millis(5);
/// A leader macOS will not let its group be killed for is already gone; it is reaped within this.
const GONE_WAIT: Duration = Duration::from_millis(100);

/// The exit status a signal asked for during a turn; 0 for none.
static STOPPED: AtomicI32 = AtomicI32::new(0);
static IN_TURN: AtomicBool = AtomicBool::new(false);
/// The end of a pipe a signal writes to, so a wait on a command ends with it.
static WAKE: AtomicI32 = AtomicI32::new(-1);
static WOKEN: AtomicI32 = AtomicI32::new(-1);

extern "C" fn stop(signal: i32) {
    let status = SIGNAL_STATUS + signal;
    if !IN_TURN.load(Ordering::SeqCst) {
        // SAFETY: `_exit` may be called from a signal handler.
        unsafe { libc::_exit(status) };
    }
    STOPPED.store(status, Ordering::SeqCst);
    // SAFETY: `write` may be called from a signal handler, on a descriptor kept for the whole process.
    unsafe { libc::write(WAKE.load(Ordering::SeqCst), [0u8].as_ptr().cast(), 1) };
}

/// SIGTERM and SIGINT end the run from here on: at once outside a turn, and in one once its command is killed and
/// what it did is saved.
pub fn stop_on_signals() {
    let mut pipe = [-1; 2];
    // SAFETY: `pipe` is two writable ints, and the handler only touches atomics, `write` and `_exit`.
    unsafe {
        if libc::pipe(pipe.as_mut_ptr()) == 0 {
            for end in pipe {
                libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            WOKEN.store(pipe[0], Ordering::SeqCst);
            WAKE.store(pipe[1], Ordering::SeqCst);
        }
        for signal in [libc::SIGTERM, libc::SIGINT] {
            libc::signal(signal, stop as *const () as libc::sighandler_t);
        }
    }
}

/// Runs `turn` with a signal kept until what it did is saved: `turn` then ends with `Failure::Cancelled`.
pub fn in_turn<T>(turn: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    IN_TURN.store(true, Ordering::SeqCst);
    let ended = turn();
    match stopped() {
        Some(failure) => Err(failure),
        None => ended,
    }
}

/// Ends what `in_turn` keeps; a signal that came since is obeyed.
pub fn turn_saved() {
    IN_TURN.store(false, Ordering::SeqCst);
}

/// The exit status of a signal that came during the turn.
pub fn stop_status() -> Option<i32> {
    Some(STOPPED.load(Ordering::SeqCst)).filter(|status| *status != 0)
}

fn stopped() -> Option<Failure> {
    stop_status().map(Failure::Cancelled)
}

#[derive(Debug, Default)]
pub struct Output {
    /// As Python counts it: minus the signal for a process one ended.
    pub status: i32,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

pub struct Call<'a> {
    pub command: &'a [String],
    pub input: Option<&'a [u8]>,
    /// None: this process's own.
    pub environment: Option<&'a Environment>,
    pub cwd: Option<&'a Path>,
    pub limit: Option<Duration>,
}

impl<'a> Call<'a> {
    pub fn new(command: &'a [String]) -> Self {
        Self { command, input: None, environment: None, cwd: None, limit: None }
    }

    pub fn run(&self) -> Result<Output, Failure> {
        self.read(&mut |_| Ok(()))
    }

    /// Hands each line to `on_line` with its line break as it comes; an error of it stops the command.
    pub fn read(&self, on_line: &mut dyn FnMut(&[u8]) -> Result<(), Failure>) -> Result<Output, Failure> {
        let deadline = self.limit.map(|limit| Instant::now() + limit);
        let mut child = self.spawn()?;
        let mut reading = Reading::new(&mut child, self.input.unwrap_or_default());
        let ended = reading.finish(deadline, on_line).and_then(|()| wait(&mut child, deadline));
        match ended {
            Ok(status) => Ok(Output { status, out: reading.out, err: reading.err }),
            Err(failure) => {
                kill(&mut child);
                Err(failure)
            }
        }
    }

    fn spawn(&self) -> Result<Child, Failure> {
        let mut command = Command::new(&self.command[0]);
        command.args(&self.command[1..]).stdout(Stdio::piped()).stderr(Stdio::piped());
        command.stdin(if self.input.is_some() { Stdio::piped() } else { Stdio::null() });
        if let Some(environment) = self.environment {
            command.env_clear().envs(environment.iter().map(|(name, value)| (name, value)));
        }
        if let Some(cwd) = self.cwd {
            command.current_dir(cwd);
        }
        // SAFETY: setsid is safe between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        command.spawn().map_err(|error| Failure::file(&error, Path::new(&self.command[0])))
    }
}

/// The three pipes of a running command and what came out of them.
struct Reading<'a> {
    input: Option<ChildStdin>,
    unsent: &'a [u8],
    output: Option<ChildStdout>,
    errors: Option<ChildStderr>,
    out: Vec<u8>,
    err: Vec<u8>,
    /// Where the line being read starts in `out`.
    line: usize,
}

impl<'a> Reading<'a> {
    fn new(child: &mut Child, input: &'a [u8]) -> Self {
        let (stdin, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let ends = [stdin.as_ref().map(AsRawFd::as_raw_fd), output.as_ref().map(AsRawFd::as_raw_fd), errors.as_ref().map(AsRawFd::as_raw_fd)];
        for end in ends.into_iter().flatten() {
            // SAFETY: the three descriptors are open, owned by the pipes above.
            unsafe { libc::fcntl(end, libc::F_SETFL, libc::O_NONBLOCK) };
        }
        Self { input: stdin.filter(|_| !input.is_empty()), unsent: input, output, errors, out: Vec::new(), err: Vec::new(), line: 0 }
    }

    /// Until both outputs close and the input is sent.
    fn finish(&mut self, deadline: Option<Instant>, on_line: &mut dyn FnMut(&[u8]) -> Result<(), Failure>) -> Result<(), Failure> {
        while self.input.is_some() || self.output.is_some() || self.errors.is_some() {
            self.ready(deadline)?;
            self.send();
            self.read_errors()?;
            self.read_lines(on_line)?;
        }
        Ok(())
    }

    /// Waits for a pipe to have something to do.
    fn ready(&self, deadline: Option<Instant>) -> Result<(), Failure> {
        if let Some(failure) = stopped() {
            return Err(failure);
        }
        let left = match deadline {
            None => -1,
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Failure::TimedOut);
                }
                // Rounded up, so the last wait is not a run of empty ones.
                i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX)
            }
        };
        let end = |pipe: Option<RawFd>, events: i16| libc::pollfd { fd: pipe.unwrap_or(-1), events, revents: 0 };
        let mut ends = [
            end(self.input.as_ref().map(AsRawFd::as_raw_fd), libc::POLLOUT),
            end(self.output.as_ref().map(AsRawFd::as_raw_fd), libc::POLLIN),
            end(self.errors.as_ref().map(AsRawFd::as_raw_fd), libc::POLLIN),
            end(Some(WOKEN.load(Ordering::SeqCst)), libc::POLLIN),
        ];
        // SAFETY: `ends` is that many entries; a negative descriptor is skipped.
        unsafe { libc::poll(ends.as_mut_ptr(), ends.len() as libc::nfds_t, left) };
        stopped().map_or(Ok(()), Err)
    }

    /// A command that stops reading its input is no error.
    fn send(&mut self) {
        let Some(pipe) = &mut self.input else { return };
        match pipe.write(&self.unsent[..self.unsent.len().min(CHUNK)]) {
            Ok(sent) => self.unsent = &self.unsent[sent..],
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => self.unsent = &[],
        }
        if self.unsent.is_empty() {
            self.input = None;
        }
    }

    fn read_errors(&mut self) -> Result<(), Failure> {
        if !more(self.errors.as_mut(), &mut self.err)? {
            self.errors = None;
        }
        Ok(())
    }

    fn read_lines(&mut self, on_line: &mut dyn FnMut(&[u8]) -> Result<(), Failure>) -> Result<(), Failure> {
        if self.output.is_none() {
            return Ok(());
        }
        let mut seen = self.out.len();
        let open = more(self.output.as_mut(), &mut self.out)?;
        while let Some(found) = self.out[seen..].iter().position(|byte| *byte == b'\n') {
            seen += found + 1;
            let line = std::mem::replace(&mut self.line, seen);
            on_line(&self.out[line..seen])?;
        }
        if !open {
            self.output = None;
            if self.line < self.out.len() {
                on_line(&self.out[self.line..])?;
            }
        }
        Ok(())
    }
}

/// Adds what a pipe holds now; false once it is closed.
fn more(pipe: Option<&mut impl Read>, into: &mut Vec<u8>) -> Result<bool, Failure> {
    let Some(pipe) = pipe else { return Ok(false) };
    let mut chunk = [0; CHUNK];
    match pipe.read(&mut chunk) {
        Ok(0) => Ok(false),
        Ok(count) => {
            into.extend_from_slice(&chunk[..count]);
            Ok(true)
        }
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(true),
        Err(error) => Err(Failure::Failed(super::worded(&error))),
    }
}

fn wait(child: &mut Child, deadline: Option<Instant>) -> Result<i32, Failure> {
    loop {
        if let Some(status) = child.try_wait().map_err(|error| Failure::Failed(super::worded(&error)))? {
            return Ok(status.code().unwrap_or_else(|| -status.signal().unwrap_or_default()));
        }
        if let Some(failure) = stopped() {
            return Err(failure);
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Failure::TimedOut);
        }
        std::thread::sleep(REAP_POLL);
    }
}

/// Stops the descendants before reaping the leader, while its pid still reserves the process group.
fn kill(child: &mut Child) {
    let Ok(group) = i32::try_from(child.id()) else { return };
    // SAFETY: the leader is not reaped yet, so the group is still this command's.
    if unsafe { libc::killpg(group, libc::SIGKILL) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) {
        let until = Instant::now() + GONE_WAIT;
        while Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(REAP_POLL);
        }
        return;
    }
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_millis(200);
    const SOON: Duration = Duration::from_secs(1);

    fn shell(script: &str) -> Vec<String> {
        ["/bin/sh", "-c", script].map(str::to_owned).to_vec()
    }

    #[test]
    fn hands_out_each_line_as_it_comes_and_the_last_without_its_break() {
        let (command, mut lines) = (shell("read line; echo \"$line\"; echo err >&2; printf end; exit 3"), Vec::new());

        let output = Call { input: Some(b"hello\n"), ..Call::new(&command) }.read(&mut |line| {
            lines.push(String::from_utf8_lossy(line).into_owned());
            Ok(())
        }).unwrap();

        assert_eq!(lines, ["hello\n", "end"]);
        assert_eq!((output.status, output.out.as_slice(), output.err.as_slice()), (3, &b"hello\nend"[..], &b"err\n"[..]));
    }

    #[test]
    fn a_limit_stops_a_command_that_keeps_its_output_open() {
        let (command, started) = (shell("echo ready; sleep 5"), Instant::now());

        let ended = Call { limit: Some(LIMIT), ..Call::new(&command) }.run();

        assert!(matches!(ended, Err(Failure::TimedOut)));
        assert!(started.elapsed() < SOON);
    }

    #[test]
    fn a_limit_stops_the_descendant_of_a_leader_that_already_left() {
        let (command, mut descendant) = (shell("sleep 5 & echo $!"), 0);

        let ended = Call { limit: Some(LIMIT), ..Call::new(&command) }.read(&mut |line| {
            descendant = String::from_utf8_lossy(line).trim().parse().unwrap();
            Ok(())
        });

        assert!(matches!(ended, Err(Failure::TimedOut)));
        let until = Instant::now() + SOON;
        // SAFETY: signal 0 only asks whether the process exists.
        while unsafe { libc::kill(descendant, 0) } == 0 {
            assert!(Instant::now() < until, "the descendant survived");
            std::thread::sleep(REAP_POLL);
        }
    }

    #[test]
    fn a_command_that_is_not_installed_is_missing() {
        let command = ["vcx-no-such-command".to_owned()];

        assert!(matches!(Call::new(&command).run(), Err(Failure::Missing(_))));
    }

    #[test]
    fn a_command_that_never_reads_a_long_input_ends_as_it_would() {
        let (command, input) = (shell("exit 0"), vec![b'x'; 4 * 1024 * 1024]);

        let output = Call { input: Some(&input), ..Call::new(&command) }.run().unwrap();

        assert_eq!(output.status, 0);
    }
}
