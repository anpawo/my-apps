use super::{App, AppEvent, Saved, Win};
use crate::{requests, tasks, worker};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tao::event_loop::EventLoopWindowTarget;
use vcx_proto::AttachRequest;
use vcx_shell::pane::PaneEvent;
use vcx_shell::session::{self, Handle, LinkedUpdate, Message, Output, Source};
use vcx_shell::summary::Summary;

/// The last lines of a linked session's chat the host's status row shows when its name is hovered.
const PEEK_LINES: usize = 6;
const PEEK_LINE_CHARS: usize = 280;

pub(crate) struct Linked {
    pub entry: Saved,
    pub handle: Handle,
    pub summary: Option<Summary>,
    output: LinkedUpdate,
    /// The answer it had when last seen running: once a newer one comes and nothing runs, its work is over.
    ran_after: Option<Option<(String, String)>>,
    ending: bool,
}

impl Linked {
    fn new(entry: Saved, handle: Handle, summary: Option<Summary>) -> Self {
        handle.send(Message::WatchLinked);
        Self { entry, handle, summary, output: LinkedUpdate::default(), ran_after: None, ending: false }
    }

    pub fn name(&self) -> String {
        self.summary.as_ref().map(tasks::name).unwrap_or_else(|| self.entry.detached.clone().unwrap_or_default())
    }

    /// Ran since it was linked, has answered since, and nothing of it runs or waits: the host keeps its reports.
    fn finished(&self) -> bool {
        let idle = self.summary.as_ref().is_some_and(|summary| summary.state == "ready" && !summary.draft);
        !self.ending && idle && self.output.answer.is_some() && self.ran_after.as_ref().is_some_and(|before| *before != self.output.answer)
    }

    fn reports(&self) -> impl Iterator<Item = Message> {
        let name = self.name();
        let source = &self.entry.session_id;
        let answer = self.output.answer.as_ref().map(|(id, text)| report(source, &format!("answer:{id}"), &name, text));
        [self.tasks_report(self.tasks())].into_iter().chain(answer)
    }

    fn tasks(&self) -> Vec<Value> {
        if self.output.tasks.is_empty() {
            vec![json!({"id": "session", "title": self.name(), "status": "todo"})]
        } else {
            self.output.tasks.clone()
        }
    }

    fn tasks_report(&self, tasks: Vec<Value>) -> Message {
        let text = format!("```session-tasks\n{tasks}\n```", tasks = json!(tasks));
        report(&self.entry.session_id, "tasks", &self.name(), &text)
    }

    /// Takes every task of this session off the host's panel, once it no longer reports there.
    fn removal(&self) -> Message {
        let mut tasks = self.tasks();
        for task in &mut tasks {
            task["status"] = json!("removed");
        }
        self.tasks_report(tasks)
    }
}

fn report(source: &str, id: &str, name: &str, text: &str) -> Message {
    Message::Act { action: "linkedReport", params: json!({"source": source, "report": id, "name": name, "text": text}) }
}

impl App {
    pub(crate) fn link_window(&mut self, source: u64, host: u64) -> Result<Value, String> {
        let win = &self.windows[&source];
        if source == host || self.linked.values().any(|link| link.entry.linked_to.as_deref() == Some(&win.session_id)) {
            return Err("A host window cannot be linked into another session.".into());
        }
        let summary = win.summary.clone().ok_or("Wait for the source session to connect.")?;
        if summary.draft {
            return Err("The source window holds an unsent draft.".into());
        }
        let mut entry = self.saved(win, false);
        entry.detached = Some(tasks::name(&summary));
        entry.linked_to = Some(self.windows[&host].session_id.clone());
        let handle = self.windows.get_mut(&source).and_then(|win| win.pane.take_session()).ok_or("The source session is no longer connected.")?;
        let id = entry.session_id.clone();
        self.linked.insert(source, Linked::new(entry, handle, Some(summary)));
        self.drop_window(source);
        self.sync_linked(&self.windows[&host].session_id);
        Ok(json!({"sessionId": id}))
    }

    pub(crate) fn start_linked(&mut self, host: u64, cwd: &str, prompt: &str) -> Result<Value, String> {
        let id = uuid::Uuid::new_v4().to_string().to_uppercase();
        let socket = worker::socket_for(&self.homes, &id);
        self.start_worker(&socket, cwd, None);
        let entry = Saved {
            session_id: id.clone(), socket, cwd: cwd.into(), frame: None, record_id: None, state_directory: None,
            desktop: None, closing: false, scroll: None, detached: Some(super::opening::title(cwd)),
            linked_to: Some(self.windows[&host].session_id.clone()), opening_prompt: Some(prompt.into()),
        };
        self.connect_linked(entry)?;
        self.save_now();
        self.sync_linked(&self.windows[&host].session_id);
        Ok(json!({"sessionId": id}))
    }

    pub(super) fn restore_linked(&mut self, entry: Saved) {
        if entry.opening_prompt.is_some() && super::restoring::gone(&entry.socket) {
            self.start_worker(&entry.socket, &entry.cwd, entry.state_directory.as_deref());
        }
        if let Err(problem) = self.connect_linked(entry.clone()) {
            eprintln!("vcx-rust: cannot reconnect a linked session: {problem}");
            self.detached.push(entry);
        }
    }

    /// In the new build of a live update: the linked sessions of a host window that came over, from the old app's list,
    /// as they were (`ran_after` unset, as when just linked). The old app lets each go once its lease is taken.
    pub(super) fn adopt_linked(&mut self, host: &str) {
        let entries = crate::windows::read(&self.homes.windows()).into_iter().filter(|entry| entry.linked_to.as_deref() == Some(host) && !entry.closing);
        for entry in entries {
            if self.linked.values().any(|link| link.entry.session_id == entry.session_id) {
                continue;
            }
            self.handoff_windows.insert(entry.session_id.clone());
            match self.connect_linked(entry.clone()) {
                Ok(key) => self.linked.get_mut(&key).expect("just linked").ran_after = None,
                Err(problem) => {
                    eprintln!("vcx-rust: cannot take over a linked session: {problem}");
                    self.detached.push(entry);
                }
            }
        }
    }

    /// In the old app: the new build took a linked session's lease, with its host; its entry stays listed until the new
    /// build writes the list.
    fn moved_to_successor(&mut self, key: u64) {
        let Linked { entry, handle, .. } = self.linked.remove(&key).expect("a matched link exists");
        handle.release();
        if let Some(successor) = self.successor.as_mut() {
            successor.handed.push(entry);
        }
    }

    fn connect_linked(&mut self, entry: Saved) -> Result<u64, String> {
        let key = self.next;
        self.next += 1;
        let request = AttachRequest { session_id: entry.session_id.clone(), cwd: entry.cwd.clone(),
            prompt: entry.opening_prompt.clone().unwrap_or_default(), resume: None, existing_only: entry.opening_prompt.is_none() };
        let proxy = self.proxy.clone();
        let handle = session::spawn(Source::Worker { socket: entry.socket.clone(), request }, false, move |event| {
            let _ = proxy.send_event(AppEvent::Pane(key, PaneEvent::Session(event)));
        })?;
        let mut link = Linked::new(entry, handle, None);
        // Started here, or restored after its run was forgotten: idle with an answer, its work is over.
        link.ran_after = Some(None);
        self.linked.insert(key, link);
        Ok(key)
    }

    pub(crate) fn unlink(&mut self, target: &EventLoopWindowTarget<AppEvent>, id: &str) -> Result<Value, String> {
        let key = self.find_linked(id).ok_or("No linked session matches that ID.")?;
        let link = &self.linked[&key];
        if let Some(host) = self.windows.values().find(|win| Some(&win.session_id) == link.entry.linked_to.as_ref()) {
            host.pane.tell(link.removal());
        }
        let id = self.detach_link(key);
        self.attach(target, &id);
        Ok(json!({"sessionId": id}))
    }

    fn detach_link(&mut self, key: u64) -> String {
        let Linked { mut entry, handle, .. } = self.linked.remove(&key).expect("a matched link exists");
        if let Some(host) = entry.linked_to.take() {
            self.show_linked_requests(&host);
            self.show_agent_counts(&host);
            self.show_linked_sessions(&host);
        }
        handle.release();
        let id = entry.session_id.clone();
        self.detached.push(entry);
        self.show_host_state();
        id
    }

    pub(super) fn detach_links_to(&mut self, host: &str) {
        let keys: Vec<u64> = self.linked.iter().filter(|(_, link)| link.entry.linked_to.as_deref() == Some(host)).map(|(&key, _)| key).collect();
        for key in keys {
            self.detach_link(key);
        }
    }

    pub(crate) fn find_linked(&self, id: &str) -> Option<u64> {
        let id = id.to_ascii_uppercase();
        if id.len() < requests::ID_PREFIX_CHARS {
            return None;
        }
        let mut matches = self.linked.iter().filter(|(_, link)| link.entry.session_id.starts_with(&id));
        let first = *matches.next()?.0;
        matches.next().is_none().then_some(first)
    }

    pub(super) fn linked_event(&mut self, key: u64, event: PaneEvent) {
        let Some(link) = self.linked.get_mut(&key) else { return };
        match event {
            PaneEvent::Session(Output::Summary(summary)) => {
                let before = link.entry.clone();
                let state_changed = link.summary.as_ref().map(|old| old.state) != Some(summary.state);
                let first = link.summary.is_none();
                let agents_changed = link.summary.as_ref().and_then(Summary::agents) != summary.agents();
                link.entry.opening_prompt = None;
                if !summary.cwd.is_empty() {
                    link.entry.cwd = summary.cwd.clone();
                }
                link.entry.record_id = summary.record_id.clone().or_else(|| link.entry.record_id.clone());
                link.entry.state_directory = summary.state_directory.as_ref().map(Into::into).or_else(|| link.entry.state_directory.clone());
                // A turn short enough to come and go in one update shows only as a new prompt.
                let prompted = link.summary.as_ref().is_some_and(|old| old.last_prompt_at != summary.last_prompt_at);
                if prompted || matches!(summary.state, "working" | "pending" | "waiting") {
                    link.ran_after = Some(link.output.answer.clone());
                }
                link.summary = Some(summary);
                if link.entry != before {
                    self.save_now();
                }
                if let Some(host) = self.linked[&key].entry.linked_to.as_deref() {
                    self.show_linked_sessions(host);
                    if first {
                        self.sync_linked(host);
                    } else if agents_changed {
                        self.show_agent_counts(host);
                    }
                }
                // The host's card and Fleet record show its linked sessions' work (`tasks::shown_state`).
                if state_changed {
                    self.show_host_state();
                }
                requests::deliver_queue(self);
                self.end_if_finished(key);
            }
            PaneEvent::Session(Output::Ended(problem)) => self.linked_ended(key, problem),
            PaneEvent::Session(Output::Closed(_)) if self.successor.is_some() => self.moved_to_successor(key),
            PaneEvent::Session(Output::LinkedChat(view)) => {
                let Some(host) = link.entry.linked_to.as_deref() else { return };
                if let Some(win) = self.windows.values().find(|win| win.session_id == host) {
                    win.pane.to_page(&json!({"type": "linkedChat", "session": link.entry.session_id, "view": view}));
                }
            }
            PaneEvent::Session(Output::Linked(output)) if link.output != output => {
                link.output = output;
                let Some(host) = link.entry.linked_to.clone() else { return };
                if let Some(win) = self.windows.values().find(|win| win.session_id == host) {
                    for report in link.reports() {
                        win.pane.tell(report);
                    }
                }
                self.show_linked_requests(&host);
                self.end_if_finished(key);
            }
            _ => {}
        }
    }

    /// A linked session is kept only while it works: once its work ends it closes, its last reply and tasks left on
    /// the host, and `--resume native:<recordId>` brings it back.
    fn end_if_finished(&mut self, key: u64) {
        let Some(link) = self.linked.get_mut(&key).filter(|link| link.finished()) else { return };
        link.ending = true;
        link.handle.send(Message::End);
    }

    fn linked_ended(&mut self, key: u64, problem: Option<String>) {
        let Some(link) = self.linked.get_mut(&key) else { return };
        if let Some(problem) = problem {
            eprintln!("vcx-rust: a finished linked session stays open: {problem}");
            (link.ending, link.ran_after) = (false, None);
            return;
        }
        let Linked { entry, handle, .. } = self.linked.remove(&key).expect("a matched link exists");
        handle.release();
        if let Some(host) = entry.linked_to.as_deref() {
            self.show_linked_requests(host);
            self.show_agent_counts(host);
            self.show_linked_sessions(host);
        }
        self.show_host_state();
        self.save_now();
    }

    /// The state a window shows on its card, its status line and in Fleet: its own, or its linked sessions' work.
    pub(super) fn shown_state(&self, win: &Win) -> &'static str {
        let Some(summary) = win.summary.as_ref() else { return "fresh" };
        let linked = self.linked.values().filter(|link| link.entry.linked_to.as_deref() == Some(win.session_id.as_str()))
            .map(|link| link.summary.as_ref().map_or("fresh", |summary| summary.state));
        tasks::shown_state(summary.state, linked)
    }

    fn show_host_state(&mut self) {
        self.show_tasks();
        self.schedule_publish();
    }

    pub(super) fn sync_linked(&self, host: &str) {
        let Some(win) = self.windows.values().find(|win| win.session_id == host) else { return };
        for link in self.linked.values().filter(|link| link.entry.linked_to.as_deref() == Some(host)) {
            for report in link.reports() {
                win.pane.tell(report);
            }
        }
        self.show_linked_requests(host);
        self.show_agent_counts(host);
        self.show_linked_sessions(host);
    }

    /// Each linked session's name, state and last lines, which the host's status row shows on its right.
    fn show_linked_sessions(&self, host: &str) {
        let Some(win) = self.windows.values().find(|win| win.session_id == host) else { return };
        let sessions: Vec<Value> = self.linked.values().filter(|link| link.entry.linked_to.as_deref() == Some(host)).map(|link| {
            let summary = link.summary.as_ref();
            let preview = summary.map(|summary| summary.preview.as_slice()).unwrap_or_default();
            let lines: Vec<Value> = preview[preview.len().saturating_sub(PEEK_LINES)..].iter()
                .map(|(kind, text)| json!({"kind": kind, "text": text.chars().take(PEEK_LINE_CHARS).collect::<String>()}))
                .collect();
            json!({"id": link.entry.session_id, "name": link.name(), "state": summary.map_or("fresh", |summary| summary.state), "lines": lines})
        }).collect();
        win.pane.to_page(&json!({"type": "linkedSessions", "sessions": sessions}));
    }

    /// The status bar's agents chip: this window's session and its linked ones, counted per provider (17/12: "12 fucking
    /// claude"), and each one's sub-agents, which the chip lists on hover.
    pub(super) fn show_agent_counts(&self, host: &str) {
        let Some(win) = self.windows.values().find(|win| win.session_id == host) else { return };
        let linked = self.linked.values().filter(|link| link.entry.linked_to.as_deref() == Some(host))
            .filter_map(|link| Some((link.name(), link.summary.as_ref()?)));
        let own = win.summary.as_ref().map(|summary| (tasks::name(summary), summary));
        let mut counts = BTreeMap::new();
        let mut agents = Vec::new();
        for (name, summary) in own.into_iter().chain(linked) {
            let Some((provider, subagents)) = summary.agents() else { continue };
            *counts.entry(provider).or_insert(0) += 1;
            agents.push(json!({"name": name, "provider": provider, "subagents": subagents}));
        }
        win.pane.to_page(&json!({"type": "agentCounts", "counts": counts, "agents": agents}));
    }

    fn show_linked_requests(&self, host: &str) {
        let Some(win) = self.windows.values().find(|win| win.session_id == host) else { return };
        let mut requests = Vec::new();
        for link in self.linked.values().filter(|link| link.entry.linked_to.as_deref() == Some(host)) {
            for mut request in link.output.requests.clone() {
                request["id"] = json!(format!("{}:{}", link.entry.session_id, request["id"].as_str().unwrap_or_default()));
                request["session"] = json!(link.entry.session_id);
                request["agent"] = json!(link.name());
                requests.push(request);
            }
        }
        win.pane.to_page(&json!({"type": "linkedRequests", "requests": requests}));
    }

    fn linked_of(&self, host: &str, source: &str) -> Option<&Linked> {
        self.linked.values().find(|link| link.entry.session_id == source && link.entry.linked_to.as_deref() == Some(host))
    }

    pub(super) fn watch_linked_chat(&self, host: &str, source: &str, open: bool) {
        if let Some(link) = self.linked_of(host, source) {
            link.handle.send(Message::WatchChat(open));
        }
    }

    /// What he typed in the popup of a linked session's chat, sent as if typed in its own window.
    pub(super) fn send_linked(&self, host: &str, source: &str, text: String) {
        if let Some(link) = self.linked_of(host, source) {
            link.handle.send(Message::Act { action: "send", params: json!({"text": text, "images": []}) });
        }
    }

    pub(super) fn answer_linked(&self, host: &str, source: &str, params: Value) {
        let link = self.linked.values().find(|link| link.entry.session_id == source && link.entry.linked_to.as_deref() == Some(host));
        if let Some(link) = link.filter(|link| link.output.requests.iter().any(|request| {
            request["rpcID"] == params["rpcID"] && request["method"] == params["method"]
                && request["id"].as_str().is_some_and(|id| params["requestId"].as_str() == Some(&format!("{source}:{id}")))
        })) {
            link.handle.send(Message::Act { action: "answer", params });
        }
    }
}
