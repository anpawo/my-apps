//! What a launch opens again from the saved window list, each window on the desktop it was on.

use super::{App, AppEvent, Spec, Win};
use crate::{desktops, placement};
use crate::windows::{self, Saved};
use crate::worker;
use std::thread;
use std::path::Path;
use tao::event_loop::EventLoopWindowTarget;
use vcx_proto::AttachRequest;

pub(super) struct Reopen {
    pub(super) spec: Spec,
    pub(super) start_worker: bool,
}

/// What a launch reopens: each saved window, on its live worker or, the worker gone, cold from its saved conversation
/// on a new one; then each running session no frontend holds that the list lost.
pub(super) fn plan(saved: &[Saved], running: &[worker::Running]) -> Vec<Reopen> {
    let mut reopened = Vec::new();
    for entry in saved.iter().filter(|entry| !entry.closing && entry.detached.is_none()) {
        let live = running.iter().any(|session| session.session_id == entry.session_id);
        let resume = entry.record_id.as_ref().map(|record| format!("native:{record}"));
        if !live && resume.is_none() {
            eprintln!("vcx-rust: the session of {} ended with its worker and left nothing to reopen.", entry.cwd);
            continue;
        }
        let request = AttachRequest { session_id: entry.session_id.clone(), cwd: entry.cwd.clone(), prompt: String::new(), resume: if live { None } else { resume }, existing_only: live };
        reopened.push(Reopen { spec: Spec { socket: entry.socket.clone(), request, frame: entry.frame, record_id: entry.record_id.clone(), focus: false, desktop: entry.desktop, scroll: entry.scroll.clone(), state_directory: entry.state_directory.clone(), below: None }, start_worker: !live });
    }
    for session in running.iter().filter(|session| !session.attached && !saved.iter().any(|entry| entry.session_id == session.session_id)) {
        let request = AttachRequest { session_id: session.session_id.clone(), cwd: "/".into(), existing_only: true, ..AttachRequest::default() };
        reopened.push(Reopen { spec: Spec { socket: session.socket.clone(), request, frame: None, record_id: None, focus: false, desktop: None, scroll: None, state_directory: None, below: None }, start_worker: false });
    }
    reopened
}

/// Only a socket that is not there, or that nothing listens on, means its worker is gone: a worker slow to answer its
/// hello (mid-turn) still holds the session, and one being started listens in a moment.
pub(super) fn gone(socket: &Path) -> bool {
    match std::os::unix::net::UnixStream::connect(socket) {
        Ok(_) => false,
        Err(error) => matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) && !worker::launching(socket),
    }
}

impl App {
    /// Reopens the windows of the last run, and any session its workers still hold that no frontend shows.
    pub(super) fn restore(&mut self, target: &EventLoopWindowTarget<AppEvent>) {
        let shown = std::mem::take(&mut self.handoff_windows);
        let saved: Vec<Saved> = windows::read(&self.homes.windows()).into_iter().filter(|entry| !shown.contains(&entry.session_id)).collect();
        let running: Vec<_> = worker::running(&self.homes).into_iter().filter(|session| !shown.contains(&session.session_id)).collect();
        self.finish_closes(saved.iter().filter(|entry| entry.closing), &running);
        // A detached session comes back on a click only, while its worker runs or its record can resume it.
        let live = |entry: &Saved| running.iter().any(|session| session.session_id == entry.session_id);
        for entry in saved.iter().filter(|entry| entry.detached.is_some() && !entry.closing) {
            if entry.linked_to.is_some() && (entry.opening_prompt.is_some() || !gone(&entry.socket)) {
                self.restore_linked(entry.clone());
            } else if live(entry) || entry.record_id.is_some() {
                self.detached.push(entry.clone());
            }
        }
        let first = self.next;
        for reopen in plan(&saved, &running) {
            if reopen.start_worker {
                self.start_worker(&reopen.spec.socket, &reopen.spec.request.cwd, reopen.spec.state_directory.as_deref());
            }
            self.open_window(target, reopen.spec);
        }
        if !self.windowless {
            let reopened: Vec<&tao::window::Window> = (first..self.next).filter_map(|key| self.windows.get(&key)).map(|win| &win.window).collect();
            placement::stack(&reopened);
        }
        self.return_to_desktops();
    }

    /// Ends the sessions whose close a crash cut short, on their worker if it still runs; one gone has nothing to end.
    fn finish_closes<'a>(&mut self, closing: impl Iterator<Item = &'a Saved>, running: &[worker::Running]) {
        for entry in closing {
            if !running.iter().any(|session| session.session_id == entry.session_id) && gone(&entry.socket) {
                continue;
            }
            self.closes.push(entry.clone());
            let (entry, proxy) = (entry.clone(), self.proxy.clone());
            thread::spawn(move || match worker::end(&entry.socket, &entry.session_id, &entry.cwd) {
                Ok(()) => drop(proxy.send_event(AppEvent::CloseFinished(entry.session_id))),
                Err(problem) => eprintln!("vcx-rust: the close of {} left by the last run did not finish: {problem}", entry.cwd),
            });
        }
    }

    /// Every window just reopened goes back to the desktop it was saved on; one whose desktop is gone stays in front.
    /// The move is asynchronous and a save may read the desktop in front meanwhile: the window's last read desktop
    /// stays unknown, so the next tick reads where it landed and saves it.
    pub(crate) fn return_to_desktops(&mut self) {
        for (key, desktop) in std::mem::take(&mut self.restore_desktops) {
            if let Some(win) = self.windows.get(&key) {
                desktops::put_back(&desktops::System, desktops::window_number(&win.window), desktop);
            }
        }
    }

    pub(super) fn desktop_of(&self, win: &Win) -> Option<usize> {
        if self.windowless {
            return None;
        }
        desktops::index(&desktops::System, desktops::window_number(&win.window))
    }

    /// A window moved to another desktop sends no event: each tick reads where every window is and saves a change.
    pub(super) fn follow_desktops(&mut self) {
        if self.windowless {
            return;
        }
        let mut moved = false;
        let keys: Vec<u64> = self.windows.keys().copied().collect();
        for key in keys {
            let desktop = self.windows.get(&key).and_then(|win| self.desktop_of(win));
            if let Some(win) = self.windows.get_mut(&key).filter(|win| desktop.is_some() && win.desktop != desktop) {
                win.desktop = desktop;
                moved = true;
            }
        }
        if moved {
            self.schedule_save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::os::fd::AsRawFd;
    use std::path::PathBuf;
    use worker::Running;

    fn saved(id: &str, record: Option<&str>) -> Saved {
        Saved { session_id: id.into(), socket: format!("/r/{id}.sock").into(), cwd: format!("/work/{id}"), frame: None, record_id: record.map(str::to_owned), state_directory: None, desktop: None, closing: false, scroll: None, detached: None, linked_to: None, opening_prompt: None }
    }

    fn running(id: &str, attached: bool) -> Running {
        Running { socket: format!("/r/{id}.sock").into(), session_id: id.into(), attached }
    }

    #[test]
    fn takes_a_worker_slow_to_answer_or_being_started_for_alive_and_a_socket_nothing_listens_on_for_gone() {
        let folder = PathBuf::from(format!("/tmp/vcx-app-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder).unwrap();
        let (slow, left, starting, missing) = (folder.join("slow.sock"), folder.join("left.sock"), folder.join("starting.sock"), folder.join("missing.sock"));
        // Bound and never accepted: a worker that does not answer its hello.
        let _slow = std::os::unix::net::UnixListener::bind(&slow).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&left).unwrap());
        drop(std::os::unix::net::UnixListener::bind(&starting).unwrap());
        let lock = File::create(format!("{}.launch.lock", starting.display())).unwrap();
        // SAFETY: the descriptor is open for as long as `lock` lives.
        assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);

        let seen = (gone(&slow), gone(&left), gone(&starting), gone(&missing));

        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(seen, (false, true, false, true));
    }

    #[test]
    fn reattaches_live_sessions_and_reopens_dead_ones_cold_from_their_record() {
        let list = [saved("LIVE", Some("R1")), saved("DEAD", Some("R2")), saved("LOST", None)];

        let plan = plan(&list, &[running("LIVE", false), running("UNLISTED", false), running("ELSEWHERE", true)]);

        let shown: Vec<(&str, Option<&str>, bool, bool)> = plan.iter().map(|reopen| (reopen.spec.request.session_id.as_str(), reopen.spec.request.resume.as_deref(), reopen.spec.request.existing_only, reopen.start_worker)).collect();
        assert_eq!(shown, [("LIVE", None, true, false), ("DEAD", Some("native:R2"), false, true), ("UNLISTED", None, true, false)]);
        assert_eq!(plan[1].spec.request.cwd, "/work/DEAD");
    }

    #[test]
    fn reopens_neither_a_window_whose_close_was_cut_short_nor_its_running_session() {
        let list = [Saved { closing: true, ..saved("CLOSING", Some("R1")) }, saved("OPEN", None)];

        let plan = plan(&list, &[running("CLOSING", false), running("OPEN", false)]);

        let shown: Vec<&str> = plan.iter().map(|reopen| reopen.spec.request.session_id.as_str()).collect();
        assert_eq!(shown, ["OPEN"]);
    }

    #[test]
    fn reopens_a_saved_window_toward_the_desktop_it_was_saved_on() {
        let list = [Saved { desktop: Some(3), ..saved("LIVE", Some("R1")) }, saved("DEAD", Some("R2"))];

        let plan = plan(&list, &[running("LIVE", false)]);

        assert_eq!(plan.iter().map(|reopen| reopen.spec.desktop).collect::<Vec<_>>(), [Some(3), None]);
    }
}
