//! What each tick of the task bar's clock does: the lists, lines and reads every page shows, and the next step of an update.

use super::{App, AppEvent};
use crate::machine::growth;
use crate::{awake, banner, desktops, dock, hold, progress, relaunch, scroll, tasks, update};
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopWindowTarget;
use tao::window::Window;
use vcx_config::Provider;
use vcx_shell::session::Message;

/// How often a window on screen reads its usage and repository again.
const REFRESH_EVERY: Duration = Duration::from_secs(60);

pub(super) fn on_screen(window: &Window) -> bool {
    use objc2_app_kit::{NSWindow, NSWindowOcclusionState};
    use tao::platform::macos::WindowExtMacOS;
    // SAFETY: tao hands the NSWindow it owns for as long as `window` lives, which outlasts this call.
    let Some(ns_window) = (unsafe { (window.ns_window() as *const NSWindow).as_ref() }) else { return false };
    window.is_visible() && ns_window.occlusionState().contains(NSWindowOcclusionState::Visible)
}

impl App {
    /// Every minute, the windows he can see read their usage and repository again; a hidden or covered one waits.
    pub(super) fn refresh_on_screen(&mut self) {
        if self.windowless || self.refreshed_at.elapsed() < REFRESH_EVERY {
            return;
        }
        self.refreshed_at = Instant::now();
        for win in self.windows.values().filter(|win| on_screen(&win.window)) {
            win.pane.tell(Message::Act { action: "refreshUsage", params: json!({"force": false}) });
            win.pane.tell(Message::Act { action: "refreshRepository", params: json!({}) });
        }
    }

    /// Has the folders that fill the disk measured again when due; the old app of an update leaves it to the new one.
    fn follow_growth(&mut self) {
        if self.windowless || self.successor.is_some() || self.growth_asked.is_some_and(|at| at.elapsed() < growth::ASK_EVERY) {
            return;
        }
        self.growth_asked = Some(Instant::now());
        let growth = self.growth.clone();
        std::thread::spawn(move || growth.scan_if_due());
    }

    /// Which sessions wait if the Mac saturates; the old app of an update leaves the choice to the new one.
    fn offer_holds(&self) {
        let Some(hold) = &self.hold else { return };
        let candidates = self.windows.values().filter(|_| self.successor.is_none()).filter_map(|win| {
            let summary = win.summary.as_ref()?;
            let thread = summary.thread_id.as_deref().filter(|thread| Provider::of_thread(thread).facts().features.holds)?;
            Some(hold::Candidate {
                thread: Provider::session_id(thread).to_owned(),
                prompted_at: summary.last_prompt_at.unwrap_or_default(),
                focused: win.window.is_focused(),
                background: summary.background_tasks > 0,
            })
        }).collect::<Vec<_>>();
        hold.offer(hold::held(&candidates));
    }

    /// What the sessions' states ask of the Mac: to stay awake for one at work, a banner for one that stops on a question.
    fn follow_states(&mut self) {
        let Some(awake) = &self.awake else { return };
        let states: Vec<(u64, &'static str)> = self.windows.iter().map(|(&key, win)| (key, self.shown_state(win))).collect();
        awake.wish_for(match self.successor {
            Some(_) => awake::Wish::Leaving,
            None if awake::working(states.iter().map(|(_, state)| *state)) => awake::Wish::Working,
            None => awake::Wish::Resting,
        });
        let news = self.waits.follow(states.iter().map(|(key, state)| (self.windows[key].session_id.as_str(), *state)));
        for id in &news.answered {
            banner::remove(id);
        }
        for win in self.windows.values().filter(|win| news.asking.contains(&win.session_id) && !win.window.is_focused()) {
            let project = tasks::placement(&win.cwd).0;
            let project = project.rsplit('/').find(|part| !part.is_empty()).unwrap_or("VCX");
            banner::show(&win.session_id, project, &win.summary.as_ref().map(tasks::name).unwrap_or_default());
        }
    }

    /// Reads what each window's agent waits on ($VCX_PROGRESS_FILE) and gives the page the line that changed.
    pub(super) fn show_progress(&mut self) {
        let now = progress::now();
        for win in self.windows.values_mut() {
            let file = win.summary.as_ref().and_then(|summary| summary.progress_file.clone());
            let read = file.and_then(|file| progress::read(std::path::Path::new(&file), now, &mut win.progress_samples));
            if read.is_none() {
                win.progress_samples.clear();
            }
            let message = progress::message(read.as_ref());
            if message != win.progress_shown {
                win.pane.to_page(&message);
                win.progress_shown = message;
            }
        }
    }

    /// The updating chip, on the windows something keeps on this build while a newer one is installed.
    pub(super) fn show_update(&mut self) {
        let pending = self.update_ready || self.successor.is_some();
        let held: Vec<u64> = if pending { self.windows.iter().filter(|(_, win)| self.held(win)).map(|(&key, _)| key).collect() } else { Vec::new() };
        for (key, win) in &mut self.windows {
            let message = update::message(held.contains(key).then_some(held.len()));
            if message != win.update_shown {
                win.pane.to_page(&message);
                win.update_shown = message;
            }
        }
    }

    /// Reads every window's task file and gives each page the list that changed for it, each window under the one name
    /// Fleet and `--sessions` give it too.
    pub(super) fn show_tasks(&mut self) {
        let own: Vec<tasks::Entry> = self.windows.values().filter_map(|win| {
            let summary = win.summary.as_ref()?;
            let (group, sub, loose) = tasks::placement(&win.cwd);
            Some(tasks::Entry { id: win.session_id.clone(), group, sub, task: tasks::name(summary), state: self.shown_state(win), loose, progress: win.progress_shown["fraction"].as_f64() })
        }).chain(self.detached.iter().map(|entry| {
            let (group, sub, loose) = tasks::placement(&entry.cwd);
            tasks::Entry { id: entry.session_id.clone(), group, sub, task: entry.detached.clone().unwrap_or_default(), state: tasks::DETACHED, loose, progress: None }
        })).collect();
        let peers = self.peer_tasks();
        let desks = self.desks(&peers);
        let held = self.task_places.clone();
        let (older, newer): (Vec<_>, Vec<_>) = peers.iter().map(|(entry, _, older)| (entry.clone(), *older)).partition(|(_, older)| *older);
        let merged = tasks::refile(tasks::merge(older.into_iter().map(|(entry, _)| entry).collect(), own, newer.into_iter().map(|(entry, _)| entry).collect()));
        let updating = self.successor.is_some() || self.predecessor.is_some();
        let entries = tasks::arrange(tasks::hold(merged, &mut self.task_seen, Instant::now(), updating), &mut self.task_places);
        if self.task_places != held && let Err(problem) = tasks::write_places(&self.homes.task_places(), &self.task_places) {
            eprintln!("vcx-rust: {problem}");
        }
        let desk_of = |id: &str| desks.get(id).map_or(&[][..], Vec::as_slice);
        for win in self.windows.values_mut() {
            let desk = desk_of(&win.session_id);
            let message = tasks::message(&entries, &win.session_id, |id| tasks::same_desk(desk_of(id), desk));
            if message != win.tasks_shown {
                win.pane.to_page(&message);
                win.tasks_shown = message;
            }
        }
    }

    /// Each card's desktops (macOS Spaces): its window's, the one a detached session was closed on, the other app's
    /// window's. A card left out is listed on every desktop.
    fn desks(&self, peers: &[(tasks::Entry, Option<isize>, bool)]) -> HashMap<String, Vec<u64>> {
        use desktops::Spaces;
        if self.windowless {
            return HashMap::new();
        }
        let system = desktops::System;
        let all = if self.detached.is_empty() { Vec::new() } else { system.desktops() };
        let own = self.windows.values().map(|win| (win.session_id.clone(), system.of(desktops::window_number(&win.window))));
        let detached = self.detached.iter().filter_map(|entry| Some((entry.session_id.clone(), vec![*all.get(entry.desktop?)?])));
        let peers = peers.iter().filter_map(|(entry, window, _)| Some((entry.id.clone(), system.of((*window)?))));
        own.chain(detached).chain(peers).collect()
    }

    /// A page edit reaches each window on its own once its agent's turn is over and he is not typing in it, so no
    /// window goes blank while it works or under his hands; one out of sight (another desk, covered, minimised) takes
    /// it at once, mid-turn too, since no one sees it blank. Its scroll is read first and put back once drawn.
    pub(super) fn load_due_pages(&self) {
        for (&key, win) in &self.windows {
            let settled = win.summary.as_ref().is_some_and(|summary| summary.idle && !summary.deciding);
            let away = !self.windowless && !on_screen(&win.window);
            if win.pane.page_due() && (away || settled && !win.window.is_focused()) {
                let proxy = self.proxy.clone();
                win.pane.read(scroll::READ, move |answer| drop(proxy.send_event(AppEvent::PageAnchor(key, answer))));
            }
        }
    }

    pub(super) fn tick(&mut self, target: &EventLoopWindowTarget<AppEvent>) -> Option<i32> {
        if self.ticks_held {
            return None;
        }
        // The cards show what each window's progress line was just read at.
        self.show_progress();
        self.show_tasks();
        self.show_update();
        self.refresh_on_screen();
        self.follow_growth();
        self.follow_states();
        self.offer_holds();
        self.follow_desktops();
        self.load_due_pages();
        self.rest_covered();
        self.update_ready |= relaunch::requested();
        if self.predecessor.is_some_and(|pid| !relaunch::alive(pid)) {
            self.become_primary(target);
        }
        if self.dock.as_mut().is_some_and(dock::Claim::advance) {
            self.dock = None;
        }
        self.show_arrivals();
        self.keep_focus();
        if self.update_ready && self.successor.is_none() {
            self.update_ready = false;
            self.start_handoff();
        }
        self.hand_over_next(target)
    }
}
