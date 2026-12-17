//! One session as the window sees it: a replica kept in step with the worker, turned into messages for the page.

use crate::link::{self, Command};
use crate::summary::{self, Summary};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use vcx_model::{Applied, Object, Replica, SessionState, view};
use vcx_proto::{AttachRequest, Attachment, Event};

const CLOSE_WAIT: Duration = Duration::from_secs(3);
const CONNECTING: &str = "Connecting to the session runtime…";
const SWAPPING: &str = "The session runtime is moving to a new build…";
const TAKEN: &str = "This session was opened in another window.";
const DEMO: &str = "This is a saved session: nothing is connected.";

pub enum Source {
    /// A saved session state, shown with no worker behind it.
    Demo(PathBuf),
    Worker { socket: PathBuf, request: AttachRequest },
}

pub enum Message {
    PageReady,
    /// The page is reloading: nothing reaches it until it reports ready again.
    PageGone,
    WatchLinked,
    /// A linked session's chat, shown in the host's popup or no longer: while shown, its views go out as `Output::LinkedChat`.
    WatchChat(bool),
    Act { action: &'static str, params: Value },
    Connecting(u64),
    Worker(u64, Event),
    Attached(u64, Result<Attachment, String>),
    Notice(String),
    /// The menu a command answered, as the composer's text that opens it (`/model `).
    CommandQuery(String),
    /// Ends the session, then says so with `Output::Ended`.
    End,
    /// Why the worker kept the session it was asked to end; none once it ended.
    Ended(Option<String>),
    Close,
}

#[derive(Debug, PartialEq)]
pub enum Output {
    /// A message for the page, numbered so the page can say which one it has drawn.
    Page(Value),
    /// The session reached the state a check waits for, as of this page message.
    Settled(u64),
    /// From this page message on, the session can take a message (the composer's send is no longer held back).
    Open(u64),
    /// Page message `serial`, which comes next, carries a worker revision that reached this frontend `at`.
    Arrived { serial: u64, at: Instant },
    /// What the session list and Fleet show of it changed.
    Summary(Summary),
    Linked(LinkedUpdate),
    /// A `full` or `patch` view of a linked session's chat, the page's own messages.
    LinkedChat(Value),
    Closed(String),
    /// The session asked to end did: none; or why the worker kept it.
    Ended(Option<String>),
}

pub struct Handle {
    sender: Sender<Message>,
    closed: Receiver<()>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkedUpdate {
    pub answer: Option<(String, String)>,
    pub tasks: Vec<Value>,
    pub requests: Vec<Value>,
}

impl LinkedUpdate {
    fn read(state: &SessionState, previous: &Self) -> Self {
        let items = || state.rows.iter().filter(|row| row.kind == "assistant")
            .flat_map(|row| &row.items).filter_map(|id| state.items.get(id))
            .filter(|item| item.get("endedTurn") == Some(&Value::Bool(true)))
            .filter_map(|item| Some((item.get("id")?.as_str()?, item.get("text")?.as_str()?)));
        let requests = vcx_model::requests::views(state.meta.get("permissions"));
        let latest = items().next_back();
        let known = previous.answer.as_ref().map(|(id, text)| (id.as_str(), text.as_str()));
        if latest == known {
            return Self { requests, ..previous.clone() };
        }
        let mut tasks = std::collections::BTreeMap::new();
        for (_, text) in items() {
            if text.contains("```session-tasks") {
                for task in vcx_model::markdown::answer(text).1.unwrap_or_default() {
                    if let Some(id) = task["id"].as_str() {
                        tasks.insert(id.to_owned(), task);
                    }
                }
            }
        }
        let answer = latest.map(|(id, text)| (id.to_owned(), text.to_owned()));
        Self { answer, tasks: tasks.into_values().collect(), requests }
    }
}

impl Handle {
    pub fn send(&self, message: Message) {
        let _ = self.sender.send(message);
    }

    /// Gives the session back to its worker without waiting: its threads end once the worker has answered.
    pub fn release(self) {
        self.send(Message::Close);
    }

    /// Gives the session back to its worker, without waiting long on a worker that stopped answering.
    pub fn close(self) {
        self.send(Message::Close);
        let _ = self.closed.recv_timeout(CLOSE_WAIT);
    }
}

pub fn spawn(source: Source, wait_for_answer: bool, emit: impl Fn(Output) + Send + 'static) -> Result<Handle, String> {
    let (sender, messages) = mpsc::channel();
    let mut session = Session::new(None, wait_for_answer, emit);
    let mut link_thread = None;
    match source {
        Source::Demo(path) => session.show(&saved_state(&path)?),
        Source::Worker { socket, request } => {
            if request.resume.is_none() && !request.existing_only && !request.prompt.trim().is_empty() {
                session.opening_page = Some(opening_page(&request.cwd, &request.prompt));
            }
            let (link, thread) = link::spawn(socket, request, sender.clone());
            let _ = link.send(Command::Connect);
            session.link = Some(link);
            link_thread = Some(thread);
        }
    }
    let (done, closed) = mpsc::channel();
    let run = move || {
        for message in messages {
            if matches!(message, Message::Close) {
                break;
            }
            session.handle(message);
        }
        if let (Some(link), Some(thread)) = (session.link.take(), link_thread) {
            let _ = link.send(Command::Close);
            let _ = thread.join();
        }
        let _ = done.send(());
    };
    thread::Builder::new().name("vcx-session".into()).spawn(run).map_err(|error| error.to_string())?;
    Ok(Handle { sender, closed })
}

fn saved_state(path: &PathBuf) -> Result<Object, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("Cannot read {}: {error}.", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{} is not a session state: {error}.", path.display()))
}

struct Session<E> {
    emit: E,
    replica: Replica,
    link: Option<Sender<Command>>,
    /// The connection in use, as the link numbers them.
    connection: u64,
    attached: bool,
    /// A connection that closed before its attach was known here.
    dropped: Option<u64>,
    page_ready: bool,
    opening_page: Option<Value>,
    serial: u64,
    link_state: Option<Value>,
    wait_for_answer: bool,
    settled: bool,
    open: bool,
    summary: Option<Summary>,
    linked: Option<LinkedUpdate>,
    chat: bool,
}

impl<E: Fn(Output)> Session<E> {
    fn new(link: Option<Sender<Command>>, wait_for_answer: bool, emit: E) -> Self {
        Self { emit, replica: Replica::default(), link, connection: 0, attached: false, dropped: None, page_ready: false, opening_page: None, serial: 0, link_state: None, wait_for_answer, settled: false, open: false, summary: None, linked: None, chat: false }
    }

    fn show(&mut self, state: &Object) {
        self.replica.snapshot(0, state);
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::PageReady => {
                self.page_ready = true;
                self.full();
            }
            // The next page starts empty: once given the whole state it is opened again, and the app sends it the task bar again.
            Message::PageGone => {
                self.page_ready = false;
                self.open = false;
            }
            Message::WatchLinked => {
                self.linked = Some(LinkedUpdate::default());
                self.opening_page = None;
                self.summarize();
            }
            Message::WatchChat(shown) => {
                self.chat = shown;
                self.chat_full();
            }
            Message::Act { action: "send", params } if self.opening_page.is_some() => {
                // Return can reach the bridge while the composer is disabled.
                self.ask(Command::Perform { action: "checkpoint", params });
            }
            Message::Act { action, params } => match &self.link {
                Some(link) => drop(link.send(Command::Perform { action, params })),
                None => self.page(json!({"type": "notice", "text": DEMO})),
            },
            Message::Connecting(connection) => {
                self.connection = connection;
                self.attached = false;
                self.replica.detach();
                self.link_is("reconnecting", CONNECTING);
            }
            Message::Worker(connection, event) if connection == self.connection => self.worker(event),
            Message::Worker(..) => {}
            Message::Attached(connection, _) if connection != self.connection => {}
            Message::Attached(connection, Ok(_)) if self.dropped == Some(connection) => self.ask(Command::Connect),
            Message::Attached(_, Ok(attachment)) => self.attach(&attachment),
            Message::Attached(_, Err(problem)) => self.link_is("lost", &problem),
            Message::Notice(text) => self.page(json!({"type": "notice", "text": text})),
            Message::CommandQuery(query) => self.page(json!({"type": "commandQuery", "text": query})),
            Message::End => match &self.link {
                Some(link) => drop(link.send(Command::End)),
                None => (self.emit)(Output::Ended(None)),
            },
            Message::Ended(problem) => (self.emit)(Output::Ended(problem)),
            Message::Close => {}
        }
    }

    fn worker(&mut self, event: Event) {
        match event {
            Event::Update { revision, patch, .. } => match self.replica.update(revision, patch) {
                Applied::Changed(changes) => {
                    let arrived = Instant::now();
                    let page = if self.linked.is_some() {
                        if self.chat {
                            let state = self.replica.state().expect("a replica that applied a patch holds a state");
                            let view = view::patch(state, &changes);
                            if view.as_object().is_some_and(|fields| !fields.is_empty()) {
                                (self.emit)(Output::LinkedChat(typed("patch", view)));
                            }
                        }
                        None
                    } else if self.opening_page.is_some() {
                        self.full_page()
                    } else {
                        let state = self.replica.state().expect("a replica that applied a patch holds a state");
                        let view = view::patch(state, &changes);
                        view.as_object().is_some_and(|fields| !fields.is_empty()).then(|| typed("patch", view))
                    };
                    if let Some(page) = page {
                        self.stamped(page, Some(arrived));
                    }
                    self.summarize();
                    self.settle();
                }
                Applied::Gap => self.resync(),
                Applied::Early | Applied::Stale => {}
            },
            Event::LeaseLost { .. } => (self.emit)(Output::Closed(TAKEN.into())),
            Event::Swapping => self.link_is("reconnecting", SWAPPING),
            Event::Disconnected if self.attached => {
                self.attached = false;
                self.replica.detach();
                self.ask(Command::Connect);
            }
            Event::Disconnected => self.dropped = Some(self.connection),
        }
    }

    fn attach(&mut self, attachment: &Attachment) {
        self.attached = true;
        if !self.replica.snapshot(attachment.revision, &attachment.state) {
            return self.resync();
        }
        self.link_is("connected", "");
        self.full();
        self.chat_full();
        self.summarize();
    }

    fn chat_full(&mut self) {
        if let Some(state) = self.replica.state().filter(|_| self.chat) {
            (self.emit)(Output::LinkedChat(typed("full", view::full(state))));
        }
    }

    fn summarize(&mut self) {
        let Some(state) = self.replica.state() else { return };
        let summary = summary::of(state);
        if self.summary.as_ref() != Some(&summary) {
            self.summary = Some(summary.clone());
            (self.emit)(Output::Summary(summary));
        }
        if let Some(previous) = &mut self.linked {
            let update = LinkedUpdate::read(state, previous);
            if update != *previous {
                *previous = update.clone();
                (self.emit)(Output::Linked(update));
            }
        }
    }

    /// The replica missed a revision: only a new snapshot puts it back in step.
    fn resync(&mut self) {
        self.replica.detach();
        self.ask(Command::Attach);
    }

    fn ask(&self, command: Command) {
        if let Some(link) = &self.link {
            let _ = link.send(command);
        }
    }

    fn link_is(&mut self, state: &str, detail: &str) {
        let message = json!({"type": "link", "state": state, "detail": detail});
        self.link_state = (state != "connected").then(|| message.clone());
        self.page(message);
    }

    fn full(&mut self) {
        if let Some(page) = self.full_page() {
            self.page(page);
        }
        if let Some(message) = self.link_state.clone() {
            self.page(message);
        }
        self.settle();
    }

    fn full_page(&mut self) -> Option<Value> {
        let Some(state) = self.replica.state() else { return self.opening_page.clone() };
        let mut page = typed("full", view::full(state));
        let Some(opening) = &self.opening_page else { return Some(page) };
        let has_prompt = state.rows.iter().any(|row| row.kind == "user");
        let pending = state.meta.get("openingPrompt").and_then(Value::as_bool)
            .unwrap_or_else(|| !has_prompt && state.meta.get("ready") != Some(&Value::Bool(true)) && !summary::of(state).stopped);
        if !pending {
            self.opening_page = None;
        } else if !has_prompt {
            page["rows"].as_array_mut().expect("a full page has rows").push(opening["rows"][0].clone());
        }
        Some(page)
    }

    fn page(&mut self, message: Value) {
        self.stamped(message, None);
    }

    fn stamped(&mut self, mut message: Value, arrived: Option<Instant>) {
        if !self.page_ready {
            return;
        }
        self.serial += 1;
        message["serial"] = json!(self.serial);
        if let Some(at) = arrived {
            (self.emit)(Output::Arrived { serial: self.serial, at });
        }
        (self.emit)(Output::Page(message));
        let takes = |meta: &Object| meta.get("ready") == Some(&Value::Bool(true)) && meta.get("changing") != Some(&Value::Bool(true));
        if !self.open && self.replica.state().is_some_and(|state| takes(&state.meta)) {
            self.open = true;
            (self.emit)(Output::Open(self.serial));
        }
    }

    fn settle(&mut self) {
        let Some(state) = self.replica.state() else { return };
        let answered = state.meta.get("busy") != Some(&Value::Bool(true)) && state.rows.iter().any(|row| row.kind == "assistant");
        if self.settled || !self.page_ready || (self.wait_for_answer && !answered) {
            return;
        }
        self.settled = true;
        (self.emit)(Output::Settled(self.serial));
    }
}

fn opening_page(cwd: &str, prompt: &str) -> Value {
    let snapshot = json!({
        "cwd": cwd, "ready": false, "status": "Connecting…",
        "rows": [{"id": "opening-prompt", "kind": "user", "items": [{
            "id": "opening-prompt", "type": "userMessage", "content": [{"type": "text", "text": prompt}],
        }]}],
    });
    typed("full", view::full(&SessionState::from_snapshot(snapshot.as_object().expect("an object literal"))))
}

fn typed(kind: &str, mut view: Value) -> Value {
    view["type"] = json!(kind);
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    type Outputs = Receiver<Output>;

    fn session(wait_for_answer: bool) -> (Session<impl Fn(Output)>, Outputs, Receiver<Command>) {
        let (outputs, emitted) = mpsc::channel();
        let (link, commands) = mpsc::channel();
        (Session::new(Some(link), wait_for_answer, move |output| drop(outputs.send(output))), emitted, commands)
    }

    fn object(value: Value) -> Object {
        value.as_object().unwrap().clone()
    }

    fn attachment(revision: u64) -> Attachment {
        let state = object(json!({"busy": true, "rows": [{"id": "R1", "kind": "user", "items": [{"id": "u1", "type": "userMessage", "content": [{"type": "text", "text": "hi"}]}]}]}));
        Attachment { session_id: "S".into(), lease: "L".into(), revision, last_sequence: 0, state }
    }

    fn answer(revision: u64, busy: bool) -> Message {
        let patch = object(json!({
            "meta": {"busy": busy},
            "items": [{"id": "a1", "type": "agentMessage", "text": "yes"}],
            "rowUpdates": [{"id": "R2", "kind": "assistant", "itemIDs": ["a1"]}],
            "rowOrder": ["R1", "R2"]
        }));
        Message::Worker(1, Event::Update { session_id: "S".into(), revision, patch })
    }

    fn attached(session: &mut Session<impl Fn(Output)>, revision: u64) {
        session.handle(Message::Connecting(1));
        session.handle(Message::Attached(1, Ok(attachment(revision))));
        session.handle(Message::PageReady);
    }

    fn pages(outputs: &Outputs) -> Vec<Value> {
        outputs.try_iter().filter_map(|output| if let Output::Page(page) = output { Some(page) } else { None }).collect()
    }

    #[test]
    fn sends_the_whole_session_once_the_page_is_ready() {
        let (mut session, outputs, _commands) = session(false);
        session.handle(Message::Connecting(1));
        session.handle(Message::Attached(1, Ok(attachment(4))));
        let before_ready = pages(&outputs);

        session.handle(Message::PageReady);

        let sent = pages(&outputs);
        assert_eq!(before_ready, Vec::<Value>::new());
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["type"], "full");
        assert_eq!(sent[0]["serial"], 1);
        assert_eq!(sent[0]["rows"][0]["items"][0]["text"], "hi");
    }

    #[test]
    fn shows_the_opening_prompt_before_the_worker_connects() {
        const PAGE_WAIT: Duration = Duration::from_secs(1);
        let (output, received) = mpsc::channel();
        let request = AttachRequest { prompt: "start here".into(), ..AttachRequest::default() };
        let socket = PathBuf::from(format!("/tmp/vcx-startup-test-{}.sock", std::process::id()));
        let session = spawn(Source::Worker { socket, request }, false, move |event| drop(output.send(event))).unwrap();

        session.send(Message::PageReady);

        assert!(matches!(received.recv_timeout(PAGE_WAIT), Ok(Output::Page(page))
            if page["type"] == "full" && page["rows"][0]["items"][0]["text"] == "start here" && page["meta"]["ready"] == false));
        session.release();
    }

    #[test]
    fn opens_a_reloaded_page_again_once_it_holds_the_whole_state() {
        let (mut session, outputs, _commands) = session(false);
        let mut ready = attachment(4);
        ready.state.insert("ready".into(), json!(true));
        session.handle(Message::Connecting(1));
        session.handle(Message::Attached(1, Ok(ready)));
        session.handle(Message::PageReady);
        let opens = |outputs: &Outputs| outputs.try_iter().filter(|output| matches!(output, Output::Open(_))).count();
        let first = opens(&outputs);

        session.handle(Message::PageGone);
        session.handle(Message::PageReady);

        assert_eq!((first, opens(&outputs)), (1, 1));
    }

    #[test]
    fn sends_only_what_an_update_changed() {
        let (mut session, outputs, _commands) = session(false);
        attached(&mut session, 4);
        pages(&outputs);

        session.handle(answer(5, true));

        let sent = pages(&outputs);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["type"], "patch");
        assert_eq!(sent[0]["order"], json!(["R1", "R2"]));
        assert_eq!(sent[0]["rows"].as_array().unwrap().len(), 1);
        assert_eq!(sent[0]["rows"][0]["items"][0]["html"], "<p>yes</p>\n");
    }

    #[test]
    fn asks_for_a_fresh_snapshot_when_a_revision_is_missing() {
        let (mut session, _outputs, commands) = session(false);
        attached(&mut session, 4);

        session.handle(answer(6, true));

        assert!(matches!(commands.try_recv(), Ok(Command::Attach)));
    }

    #[test]
    fn reconnects_when_the_connection_in_use_closes() {
        let (mut session, _outputs, commands) = session(false);
        attached(&mut session, 4);

        session.handle(Message::Worker(1, Event::Disconnected));

        assert!(matches!(commands.try_recv(), Ok(Command::Connect)));
    }

    #[test]
    fn ignores_the_closing_of_a_connection_already_replaced() {
        let (mut session, _outputs, commands) = session(false);
        attached(&mut session, 4);
        session.handle(Message::Connecting(2));

        session.handle(Message::Worker(1, Event::Disconnected));

        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn reconnects_when_the_connection_closed_before_its_attach_arrived() {
        let (mut session, _outputs, commands) = session(false);
        session.handle(Message::Connecting(1));
        session.handle(Message::Worker(1, Event::Disconnected));

        session.handle(Message::Attached(1, Ok(attachment(4))));

        assert!(matches!(commands.try_recv(), Ok(Command::Connect)));
    }

    #[test]
    fn reports_the_answer_only_once_the_turn_is_over() {
        let (mut session, outputs, _commands) = session(true);
        attached(&mut session, 4);
        session.handle(answer(5, true));
        let while_busy: Vec<Output> = outputs.try_iter().filter(|output| matches!(output, Output::Settled(_))).collect();

        session.handle(answer(6, false));

        let after: Vec<Output> = outputs.try_iter().filter(|output| matches!(output, Output::Settled(_))).collect();
        assert_eq!(while_busy, []);
        assert_eq!(after, [Output::Settled(3)]);
    }

    #[test]
    fn stamps_each_patch_with_when_its_revision_arrived_and_tells_what_the_list_shows() {
        let (mut session, outputs, _commands) = session(false);
        attached(&mut session, 4);
        let attached_outputs: Vec<Output> = outputs.try_iter().collect();

        session.handle(answer(5, false));

        let after: Vec<Output> = outputs.try_iter().collect();
        assert!(attached_outputs.iter().any(|output| matches!(output, Output::Summary(summary) if summary.state == "working")));
        let arrived = after.iter().position(|output| matches!(output, Output::Arrived { serial: 2, .. })).expect("the patch is stamped");
        assert!(matches!(&after[arrived + 1], Output::Page(page) if page["serial"] == 2 && page["type"] == "patch"));
        assert!(after.iter().any(|output| matches!(output, Output::Summary(summary) if summary.state == "ready" && summary.prompt.as_deref() == Some("hi"))));
    }

    #[test]
    fn closes_when_another_window_takes_the_session() {
        let (mut session, outputs, _commands) = session(false);
        attached(&mut session, 4);

        session.handle(Message::Worker(1, Event::LeaseLost { session_id: "S".into() }));

        assert!(outputs.try_iter().any(|output| output == Output::Closed(TAKEN.into())));
    }

    #[test]
    fn tells_the_page_when_an_action_has_no_worker_behind_it() {
        let (outputs, emitted) = mpsc::channel();
        let mut session = Session::new(None, false, move |output| drop(outputs.send(output)));
        session.show(&attachment(0).state);
        session.handle(Message::PageReady);
        pages(&emitted);

        session.handle(Message::Act { action: "send", params: json!({"text": "hi", "images": []}) });

        assert_eq!(pages(&emitted)[0]["text"], DEMO);
    }
}
