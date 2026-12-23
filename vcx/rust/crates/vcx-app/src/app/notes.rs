//! What a pane tells its window: a new title or summary, a drawn revision, a panel or a list its page asks for.

use super::{App, AppEvent};
use super::opening::title;
use crate::{folder, local, machine, menus, quota, requests, scroll, sheet};
use serde_json::{Value, json};
use std::thread;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};
use vcx_shell::pane::Note;
use vcx_shell::summary::Summary;

/// No shortcut's id, keys or name is longer.
const SHORTCUT_TEXT_MAX_BYTES: usize = 120;

/// The shortcuts he changed, for every page's `keys.js`.
fn shortcuts_message(shortcuts: &Value) -> Value {
    json!({"type": "shortcuts", "shortcuts": shortcuts})
}

impl App {
    pub(super) fn noted(&mut self, key: u64, note: Note) {
        match note {
            Note::Rendered(serial) => {
                if self.arrivals.contains_key(&key) {
                    self.arrival_drawn(key);
                }
                return self.noted_render(key, serial);
            }
            Note::Closed(_) if self.taken_by_successor(key) => return,
            Note::Focus(id, _) if self.focus_elsewhere(&id) => return,
            _ => {}
        }
        let Some(win) = self.windows.get_mut(&key) else { return };
        match note {
            Note::Arrived { serial, at } => drop(win.arrived.insert(serial, at)),
            Note::Rendered(_) => {}
            Note::Summary(summary) => self.summarized(key, summary),
            Note::Closed(reason) => {
                eprintln!("vcx-rust: {reason}");
                self.drop_window(key);
            }
            Note::Shown(_) => self.shown(key),
            Note::Title(text) => win.window.set_title(&text),
            Note::Focus(id, scroll) => self.bring(&id, Some(scroll)),
            // A check never opens a panel.
            Note::ChooseDirectory if self.windowless => {}
            Note::ChooseDirectory => {
                let proxy = self.proxy.clone();
                folder::choose(&win.cwd, move |path| drop(proxy.send_event(AppEvent::Chosen(key, path))));
            }
            Note::DragWindow if self.windowless => {}
            Note::DragWindow => drop(win.window.drag_window()),
            Note::Settings => match self.homes.shared_settings().load() {
                Ok(settings) => {
                    let (home, now) = (std::env::var("HOME").unwrap_or_else(|_| "/".into()), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64()));
                    win.pane.to_page(&sheet::message(&settings, win.summary.as_ref().and_then(|summary| summary.account.as_ref()), &home, now));
                }
                Err(problem) => win.pane.note(problem),
            },
            Note::Shortcut { id, keys, name } => self.change_shortcut(key, &id, keys.as_deref(), name.as_deref()),
            // A check reads none of his accounts: the popover stays empty.
            Note::Quota if self.windowless => win.pane.to_page(&quota::message(&[])),
            Note::Quota => self.show_quota(key),
            // A check reads nothing of his Mac.
            Note::Machine { .. } if self.windowless => {}
            Note::Machine { open } => {
                let (proxy, growth) = (self.proxy.clone(), self.growth.clone());
                thread::spawn(move || drop(proxy.send_event(AppEvent::Machine(key, machine::message(open, &growth)))));
            }
            Note::LinkedAnswer { session, params } => {
                let host = win.session_id.clone();
                self.answer_linked(&host, &session, params);
            }
            Note::LinkedChat { session, open } => {
                let host = win.session_id.clone();
                self.watch_linked_chat(&host, &session, open);
            }
            Note::LinkedSend { session, text } => {
                let host = win.session_id.clone();
                self.send_linked(&host, &session, text);
            }
            Note::Settled(_) | Note::Sent | Note::Edited | Note::Reloading | Note::Local(_) | Note::Reopen { .. } | Note::Peer(_) | Note::Ended(_) => {}
        }
    }

    pub(crate) fn show_login(&mut self, message: Value) {
        for win in self.windows.values() {
            win.pane.to_page(&message);
        }
        self.login_message = message;
    }

    fn summarized(&mut self, key: u64, summary: Summary) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        let moved = !summary.cwd.is_empty() && summary.cwd != win.cwd;
        if moved {
            win.cwd = summary.cwd.clone();
            win.window.set_title(&title(&win.cwd));
        }
        let recorded = summary.record_id.is_some() && summary.record_id != win.record_id;
        if recorded {
            win.record_id = summary.record_id.clone();
        }
        let folder = summary.state_directory.as_ref().map(PathBuf::from);
        let filed = folder.is_some() && folder != win.state_directory;
        if filed {
            win.state_directory = folder;
        }
        let ended = summary.ended;
        let state_changed = win.summary.as_ref().map(|old| old.state) != Some(summary.state);
        let agents_changed = win.summary.as_ref().and_then(Summary::agents) != summary.agents();
        win.summary = Some(summary);
        let host = agents_changed.then(|| win.session_id.clone());
        if ended {
            let _ = self.close_window(key);
            return;
        }
        // The task bar's colour follows the state at once, not at the next task-file tick.
        if state_changed {
            self.show_tasks();
        }
        if let Some(host) = host {
            self.show_agent_counts(&host);
        }
        // Rare and needed to reopen the conversation after a crash: written at once, not after the save delay.
        if moved || recorded || filed {
            self.save_now();
        }
        self.schedule_publish();
        requests::deliver_queue(self);
        requests::close_when_idle(self);
    }

    fn noted_render(&mut self, key: u64, serial: u64) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        // Tried after each render until the anchor's row is drawn with room enough below it to sit as it did.
        if let Some(anchor) = &win.scroll {
            let proxy = self.proxy.clone();
            win.pane.read(&scroll::restore(anchor), move |done| {
                if done == "true" {
                    let _ = proxy.send_event(AppEvent::Scrolled(key));
                }
            });
        }
        let drawn = Instant::now();
        let later = win.arrived.split_off(&(serial + 1));
        self.delays.extend(std::mem::replace(&mut win.arrived, later).into_values().map(|at| drawn - at));
    }

    /// The quota read for the windows waiting on it.
    pub(super) fn quota_arrived(&mut self, message: Value) {
        for key in self.quota_waiting.take().unwrap_or_default() {
            if let Some(win) = self.windows.get(&key) {
                win.pane.to_page(&quota::for_window(&message, win.summary.as_ref().and_then(|summary| summary.account.as_ref())));
            }
        }
        self.quota = Some((Instant::now(), message));
    }

    /// The page has just been given the whole state: it gets the task bar and the progress line again.
    fn shown(&mut self, key: u64) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        win.tasks_shown = Value::Null;
        win.progress_shown = Value::Null;
        let host = win.session_id.clone();
        if local::shown(&self.login_message) {
            win.pane.to_page(&self.login_message);
        }
        if let Ok(settings) = self.homes.shared_settings().load() {
            win.pane.to_page(&shortcuts_message(&settings.shortcuts()));
        }
        self.show_progress();
        self.show_tasks();
        self.sync_linked(&host);
        if let Some(win) = self.windows.get(&key).filter(|win| win.update_shown["words"].as_str().is_some_and(|words| !words.is_empty())) {
            win.pane.to_page(&win.update_shown);
        }
    }

    /// One page checked the change; it is kept as told, short of anything that is no shortcut's id, keys or name.
    fn change_shortcut(&mut self, key: u64, id: &str, keys: Option<&str>, name: Option<&str>) {
        let Some(win) = self.windows.get_mut(&key) else { return };
        let fits = |text: &str| text.len() <= SHORTCUT_TEXT_MAX_BYTES;
        if !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) || ![Some(id), keys, name].into_iter().flatten().all(|text| fits(text)) {
            return;
        }
        match self.homes.shared_settings().update(|settings| settings.set_shortcut(id, keys, name)) {
            Ok(settings) => {
                let shortcuts = settings.shortcuts();
                if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
                    menus::bind(mtm, &shortcuts);
                }
                let message = shortcuts_message(&shortcuts);
                self.windows.values().for_each(|win| win.pane.to_page(&message));
            }
            Err(problem) => win.pane.note(problem),
        }
    }

    /// The quota popover: what is known at once, then a fresh read for every window that asked meanwhile.
    fn show_quota(&mut self, key: u64) {
        let Some(win) = self.windows.get(&key) else { return };
        let account = win.summary.as_ref().and_then(|summary| summary.account.as_ref());
        // A stale read shows until the new one arrives; with none yet, what
        // reads at once (the sessions' shared reads, the last Antigravity read) does.
        match &self.quota {
            Some((at, message)) => {
                win.pane.to_page(&quota::for_window(message, account));
                if at.elapsed() < quota::CACHE_LIFE {
                    return;
                }
            }
            None => {
                let (settings, state) = (self.homes.shared_settings().load().unwrap_or_default(), self.homes.worker_state());
                let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
                win.pane.to_page(&quota::for_window(&quota::message(&quota::quick(&settings, &home, &state, now)), account));
            }
        }
        if let Some(waiting) = &mut self.quota_waiting {
            return waiting.push(key);
        }
        self.quota_waiting = Some(vec![key]);
        let (settings, proxy, state) = (self.homes.shared_settings().load().unwrap_or_default(), self.proxy.clone(), self.homes.worker_state());
        thread::spawn(move || {
            let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64());
            drop(proxy.send_event(AppEvent::Quota(quota::message(&quota::read(&settings, &home, &state, now)))));
        });
    }
}
