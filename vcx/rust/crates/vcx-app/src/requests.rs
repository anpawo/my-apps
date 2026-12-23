//! What the control socket asks of the running app: open a window, pass a message from another window's agent, move a
//! session to another folder, place a window, report, quit, and in a windowless check run a page script.

use crate::app::{App, AppEvent, Open, Queued, handoff};
use crate::control::Request;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::EventLoopWindowTarget;
use vcx_cli::EVERY_WINDOW;
use vcx_config::Provider;
use vcx_shell::session::Message;

/// A message for a window that is not there (closed, or never opened) is dropped after this long; one whose window
/// is there waits for it to be idle, however long that takes.
const QUEUE_LIFE: Duration = Duration::from_secs(3600);
/// An id prefix this long names a window, as `vcx --send` takes them.
pub(crate) const ID_PREFIX_CHARS: usize = 4;
/// The longest stall a windowless check of the freeze watchdog may ask for.
const STALL_LIMIT: Duration = Duration::from_secs(10);
/// Read-only, and fixed here: a page he works in runs no script from outside.
const TASKS_SCRIPT: &str = "window.vcxSessionSteps?.tasks?.() ?? null";

pub(crate) fn handle(app: &mut App, target: &EventLoopWindowTarget<AppEvent>, request: Request) -> Option<i32> {
    let body = &request.body;
    // While its windows move to a new build, new windows open there, a report lists both, a quit ends both, a model
    // change for every window reaches both, and what names a window this app no longer shows goes there.
    let successor = app.successor_socket();
    if let Some(socket) = &successor {
        if body.get("open").is_some() {
            handoff::forward(socket.clone(), body.clone(), request.answer);
            return None;
        }
        if body.get("report").is_some() {
            app.report_both(request.answer, socket.clone());
            return None;
        }
        if body.get("quit").is_some() {
            let code = app.quit_both(socket);
            let _ = request.answer.send(json!({"quit": true}));
            return Some(code);
        }
        if let Some(change) = body.get("setModel").filter(|change| change["to"] == EVERY_WINDOW) {
            let own = set_every_model(app, change);
            handoff::set_models_there_too(own, socket.clone(), body.clone(), request.answer);
            return None;
        }
    }
    let answer = if let Some(hand) = body.get("handOver") {
        app.arrive(target, hand, request.answer);
        return None;
    } else if body.get("primary").is_some() {
        let _ = request.answer.send(json!({"primary": true}));
        app.become_primary(target);
        return None;
    } else if let Some(open) = body.get("open") {
        self::open(app, target, open)
    } else if let Some(send) = body.get("send") {
        self::send(app, send)
    } else if let Some(change) = body.get("setDir") {
        set_dir(app, change)
    } else if let Some(change) = body.get("setModel") {
        set_model(app, change)
    } else if let Some(change) = body.get("setAccount") {
        set_account(app, change)
    } else if let Some(close) = body.get("close") {
        self::close(app, close)
    } else if let Some(link) = body.get("linkSession") {
        link_session(app, link)
    } else if let Some(start) = body.get("startLinked") {
        start_linked(app, start)
    } else if let Some(list) = body.get("linkedSessions") {
        linked_sessions(app, list)
    } else if let Some(list) = body.get("tasks") {
        match addressed(app, &list["to"], list) {
            Ok(key) => {
                read_tasks(&app.windows[&key], request.answer);
                return None;
            }
            Err(problem) => Err(problem),
        }
    } else if let Some(unlink) = body.get("unlinkSession") {
        app.unlink(target, unlink["id"].as_str().unwrap_or_default())
    } else if let Some(place) = body.get("frame") {
        frame(app, place)
    } else if let Some(evaluate) = body.get("evaluate") {
        match page(app, evaluate) {
            Ok(key) => {
                let answer = request.answer;
                app.windows[&key].pane.read(evaluate["script"].as_str().unwrap_or_default(), move |result| drop(answer.send(json!({"result": result}))));
                return None;
            }
            Err(problem) => Err(problem),
        }
    } else if let Some(item) = body.get("menu") {
        press_menu_item(app, item)
    } else if let Some(stall) = body.get("stall") {
        stall_main_thread(app, stall)
    } else if body.get("holdTicks").is_some() {
        hold_ticks(app)
    } else if body.get("report").is_some() {
        app.begin_report(request.answer);
        return None;
    } else if body.get("quit").is_some() {
        let code = app.quit();
        let _ = request.answer.send(json!({"quit": true}));
        return Some(code);
    } else {
        Err(format!("Unknown request {body}."))
    };
    match (answer, successor) {
        (Err(_), Some(socket)) => handoff::forward(socket, body.clone(), request.answer),
        (answer, _) => drop(request.answer.send(answer.unwrap_or_else(|problem| json!({"error": problem})))),
    }
    None
}

fn open(app: &mut App, target: &EventLoopWindowTarget<AppEvent>, open: &Value) -> Result<Value, String> {
    let cwd = open["cwd"].as_str().ok_or("An open request needs a cwd.")?;
    if !Path::new(cwd).is_dir() {
        return Err(format!("{cwd} is not a folder."));
    }
    // A conversation a window already shows takes the message there, once idle, rather than in a second window on it.
    if let Some(id) = open["resume"].as_str().and_then(|session| app.show(target, session)) {
        if let Some(prompt) = open["prompt"].as_str().map(str::trim).filter(|prompt| !prompt.is_empty()) {
            app.queue.push(Queued { session_id: id.clone(), text: prompt.to_owned(), at: Instant::now() });
            deliver_queue(app);
        }
        return Ok(opened(&id));
    }
    let request = Open { cwd: cwd.to_owned(), prompt: open["prompt"].as_str().unwrap_or_default().to_owned(), resume: open["resume"].as_str().map(str::to_owned), focus: open["focus"].as_bool().unwrap_or(false) };
    Ok(opened(&app.new_session(target, request)))
}

/// Names this process, which the launcher gives the focus to: during an update it is not the app it asked.
fn opened(session_id: &str) -> Value {
    json!({"sessionId": session_id, "pid": std::process::id()})
}

/// A check of a menu item's action: windowless only, as a click in the menu bar is his.
fn press_menu_item(app: &App, item: &Value) -> Result<Value, String> {
    if !app.windowless {
        return Err("Only a windowless VCX Rust presses its menu items on request.".into());
    }
    let title = item["title"].as_str().ok_or("menu takes the title of an item.")?;
    let mtm = objc2_foundation::MainThreadMarker::new().ok_or("Menus live on the main thread.")?;
    if crate::menus::perform(mtm, title) { Ok(json!({"pressed": title})) } else { Err(format!("No menu holds {title}.")) }
}

/// A check of the freeze watchdog: the main thread spins, as in a freeze, for at most `STALL_LIMIT`.
fn stall_main_thread(app: &App, stall: &Value) -> Result<Value, String> {
    if !app.windowless {
        return Err("Only a windowless VCX Rust stalls on purpose.".into());
    }
    let seconds = stall["seconds"].as_f64().filter(|seconds| (0.0..=STALL_LIMIT.as_secs_f64()).contains(seconds)).ok_or("stall takes seconds, at most 10.")?;
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < until {
        std::hint::spin_loop();
    }
    Ok(json!({"stalled": seconds}))
}

/// A check that something redraws on its own: from here on no tick can be what redrew it.
fn hold_ticks(app: &mut App) -> Result<Value, String> {
    if !app.windowless {
        return Err("Only a windowless VCX Rust holds its ticks.".into());
    }
    app.ticks_held = true;
    Ok(json!({"held": true}))
}

/// Only a windowless app, a check's, runs a script it is handed: a page he works in takes none from outside.
fn page(app: &App, evaluate: &Value) -> Result<u64, String> {
    if !app.windowless {
        return Err("Only a windowless VCX Rust runs a page script.".into());
    }
    if !evaluate["script"].is_string() {
        return Err("evaluate takes a script.".into());
    }
    find(app, evaluate["to"].as_str().unwrap_or_default())
}

/// The window `key` names: an id, an id prefix, or a name, matching one window only.
fn find(app: &App, key: &str) -> Result<u64, String> {
    let key = key.to_lowercase();
    let by_id: Vec<u64> = app.windows.iter().filter(|(_, win)| {
        let id = win.session_id.to_lowercase();
        id == key || (key.len() >= ID_PREFIX_CHARS && id.starts_with(&key))
    }).map(|(&window, _)| window).collect();
    if let [window] = by_id[..] {
        return Ok(window);
    }
    let by_name: Vec<u64> = app.windows.iter().filter(|(_, win)| name(win).to_lowercase() == key).map(|(&window, _)| window).collect();
    match by_name[..] {
        [window] => Ok(window),
        _ => Err(format!("No single open window matches {key}.")),
    }
}

/// The window a request names, `self` being the caller's own, found by the agent thread it runs in.
fn addressed(app: &App, key: &Value, request: &Value) -> Result<u64, String> {
    match key.as_str().unwrap_or_default() {
        "self" => caller(app, request).ok_or_else(|| "The caller runs in no VCX Rust window.".into()),
        key => find(app, key),
    }
}

fn caller(app: &App, request: &Value) -> Option<u64> {
    let threads: Vec<&str> = request["threads"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    app.windows.iter().find(|(_, win)| win.summary.as_ref().and_then(|summary| summary.thread_id.as_deref()).is_some_and(|thread| threads.contains(&thread))).map(|(&key, _)| key)
}

fn name(win: &crate::app::Win) -> String {
    win.summary.as_ref().map_or_else(|| vcx_cli::fleet::name(None, None, None), crate::tasks::name)
}

fn provider(win: &crate::app::Win) -> &'static str {
    let summary = win.summary.as_ref();
    // A window whose conversation has not started has no thread yet, only its account.
    let account = summary.and_then(|summary| Provider::named(summary.account.as_ref()?["provider"].as_str()?));
    account.map_or_else(|| thread_provider(summary.and_then(|summary| summary.thread_id.as_deref()).unwrap_or_default()), Provider::name)
}

fn thread_provider(thread: &str) -> &'static str {
    Provider::of_thread(thread).name()
}

fn link_session(app: &mut App, request: &Value) -> Result<Value, String> {
    let host = addressed(app, &request["host"], request)?;
    let source = addressed(app, &request["source"], request)?;
    app.link_window(source, host)
}

fn start_linked(app: &mut App, request: &Value) -> Result<Value, String> {
    let host = addressed(app, &request["host"], request)?;
    let cwd = request["cwd"].as_str().filter(|cwd| Path::new(cwd).is_dir()).ok_or("A linked session needs an existing folder.")?;
    let prompt = request["prompt"].as_str().filter(|prompt| !prompt.trim().is_empty()).ok_or("A linked session needs a prompt.")?;
    app.start_linked(host, cwd, prompt)
}

fn linked_sessions(app: &App, request: &Value) -> Result<Value, String> {
    let host = &app.windows[&addressed(app, &request["host"], request)?].session_id;
    let sessions: Vec<Value> = app.linked.values().filter(|link| link.entry.linked_to.as_ref() == Some(host)).map(|link| {
        let summary = link.summary.as_ref();
        json!({"sessionId": link.entry.session_id, "name": link.name(), "cwd": link.entry.cwd, "recordId": link.entry.record_id,
            "state": summary.map_or("connecting", |summary| if summary.ended { "ended" } else { summary.state })})
    }).collect();
    Ok(json!({"sessions": sessions}))
}

/// The window's Tasks panel as its page draws it; a task of the window's own takes the window as its source.
fn read_tasks(win: &crate::app::Win, answer: std::sync::mpsc::Sender<Value>) {
    let own = json!({"sessionId": win.session_id, "name": name(win)});
    win.pane.read(TASKS_SCRIPT, move |result| {
        let reply = match serde_json::from_str::<Value>(&result) {
            Ok(Value::Array(mut tasks)) => {
                for task in &mut tasks {
                    let linked = !task["source"].is_null();
                    if !linked {
                        task["source"] = own.clone();
                    }
                    task["source"]["linked"] = json!(linked);
                }
                json!({"sessionId": own["sessionId"], "name": own["name"], "tasks": tasks})
            }
            _ => json!({"error": "This window's page does not list its tasks: it has not loaded, or runs an older template."}),
        };
        let _ = answer.send(reply);
    });
}

/// Queues a message worded `<provider> from [<window name>]: "<text>"`, so the agent that reads it does not take it
/// for him; it goes once that window is idle.
fn send(app: &mut App, send: &Value) -> Result<Value, String> {
    let text = send["text"].as_str().map(str::trim).filter(|text| !text.is_empty()).ok_or("Empty message.")?;
    let target = addressed(app, &send["to"], send).map(|key| {
        let win = &app.windows[&key];
        (win.session_id.clone(), name(win))
    }).or_else(|error| {
        let key = app.find_linked(send["to"].as_str().unwrap_or_default()).ok_or(error)?;
        let link = &app.linked[&key];
        Ok::<_, String>((link.entry.session_id.clone(), link.name()))
    })?;
    let sender = match send["from"].as_str() {
        Some(_) => addressed(app, &send["from"], send).ok(),
        None => caller(app, send),
    };
    let (provider, from) = sender.and_then(|key| app.windows.get(&key)).map(|win| (provider(win), name(win)))
        .or_else(|| linked_sender(app, send)).unwrap_or_else(|| ("agent", "unknown".to_owned()));
    let (id, to) = target;
    app.queue.push(Queued { session_id: id.clone(), text: format!("{provider} from [{from}]: \"{text}\""), at: Instant::now() });
    deliver_queue(app);
    let sent = !app.queue.iter().any(|queued| queued.session_id == id);
    Ok(json!({"sessionId": id, "name": to, "sent": sent}))
}

fn linked_sender(app: &App, send: &Value) -> Option<(&'static str, String)> {
    let link = if let Some(id) = send["from"].as_str() {
        app.linked.get(&app.find_linked(id)?)?
    } else {
        let threads = send["threads"].as_array()?;
        app.linked.values().find(|link| link.summary.as_ref().and_then(|summary| summary.thread_id.as_ref())
            .is_some_and(|thread| threads.iter().any(|candidate| candidate.as_str() == Some(thread))))?
    };
    let thread = link.summary.as_ref()?.thread_id.as_deref()?;
    Some((thread_provider(thread), link.name()))
}

/// Sends each queued message whose window is idle; drops those whose window has been missing past their life.
pub(crate) fn deliver_queue(app: &mut App) {
    let now = Instant::now();
    let windows = &app.windows;
    app.queue.retain(|queued| {
        if let Some(win) = windows.values().find(|win| win.session_id == queued.session_id) {
            if !win.summary.as_ref().is_some_and(|summary| summary.idle) {
                return true;
            }
            win.pane.tell(queued_message(&queued.text));
            return false;
        }
        let Some(link) = app.linked.values().find(|link| link.entry.session_id == queued.session_id) else {
            return now.duration_since(queued.at) <= QUEUE_LIFE;
        };
        if !link.summary.as_ref().is_some_and(|summary| summary.idle && !summary.deciding && !summary.ended) {
            return true;
        }
        link.handle.send(queued_message(&queued.text));
        false
    });
}

fn queued_message(text: &str) -> Message {
    Message::Act { action: "send", params: json!({"text": text, "images": []}) }
}

fn set_dir(app: &mut App, change: &Value) -> Result<Value, String> {
    let path = change["path"].as_str().ok_or("A folder change needs a path.")?;
    if !Path::new(path).is_dir() {
        return Err(format!("{path} is not a folder."));
    }
    let key = addressed(app, &change["to"], change)?;
    let win = &app.windows[&key];
    win.pane.tell(Message::Act { action: "moveDirectory", params: json!({"path": path}) });
    Ok(json!({"sessionId": win.session_id, "name": name(win), "requested": path}))
}

/// Asks for `/model <provider> [model] [effort]`: the worker checks the catalog, and a busy
/// session keeps it for the end of its turn.
fn set_model(app: &mut App, change: &Value) -> Result<Value, String> {
    if change["to"] == EVERY_WINDOW {
        return set_every_model(app, change);
    }
    let key = addressed(app, &change["to"], change)?;
    let win = &app.windows[&key];
    let provider = change["provider"].as_str().unwrap_or_else(|| provider(win));
    if provider != "auto" && Provider::named(provider).is_none() {
        return Err(format!("Unknown provider {provider}."));
    }
    let words: Vec<&str> = ["/model", provider].into_iter().chain(["model", "effort"].iter().filter_map(|key| change[key].as_str())).collect();
    win.pane.tell(Message::Act { action: "command", params: json!({"text": words.join(" ")}) });
    Ok(json!({"sessionId": win.session_id, "name": name(win), "requested": words.join(" ")}))
}

/// The same for every window that runs `provider`, each on its own effort unless one is named. A window that cannot
/// keep its effort is left as it is and listed: without one, the worker opens the effort menu in it.
fn set_every_model(app: &App, change: &Value) -> Result<Value, String> {
    let (Some(wanted), Some(model)) = (change["provider"].as_str(), change["model"].as_str()) else {
        return Err("Every window at once needs a provider and a model.".into());
    };
    let (mut set, mut skipped) = (Vec::new(), Vec::new());
    for win in app.windows.values().filter(|win| provider(win) == wanted) {
        let effort = change["effort"].as_str().map(Some).or_else(|| win.summary.as_ref()?.kept_effort(model));
        let Some(effort) = effort else {
            skipped.push(name(win));
            continue;
        };
        let words: Vec<&str> = ["/model", wanted, model].into_iter().chain(effort).collect();
        win.pane.tell(Message::Act { action: "command", params: json!({"text": words.join(" ")}) });
        set.push(name(win));
    }
    if set.is_empty() && skipped.is_empty() {
        return Err(format!("No open window runs {wanted}."));
    }
    set.sort();
    skipped.sort();
    Ok(json!({"set": set, "skipped": skipped}))
}

/// Asks a window or a linked session for `/account <account>`, the prompt on the lines after it: the worker sends it
/// once on that account, and a busy session moves when its turn ends.
fn set_account(app: &mut App, change: &Value) -> Result<Value, String> {
    let account = change["account"].as_str().filter(|account| !account.is_empty()).ok_or("An account change needs an account.")?;
    let prompt = change["prompt"].as_str().filter(|prompt| !prompt.trim().is_empty());
    let text = prompt.map_or_else(|| format!("/account {account}"), |prompt| format!("/account {account}\n{prompt}"));
    let command = Message::Act { action: "command", params: json!({"text": text}) };
    match addressed(app, &change["to"], change) {
        Ok(key) => {
            let win = &app.windows[&key];
            win.pane.tell(command);
            Ok(json!({"sessionId": win.session_id, "name": name(win), "waits": !win.summary.as_ref().is_some_and(|summary| summary.idle)}))
        }
        Err(error) => {
            let key = app.find_linked(change["to"].as_str().unwrap_or_default()).ok_or(error)?;
            let link = &app.linked[&key];
            link.handle.send(command);
            Ok(json!({"sessionId": link.entry.session_id, "name": link.name(), "waits": !link.summary.as_ref().is_some_and(|summary| summary.idle)}))
        }
    }
}

/// Closes an idle window, its conversation saved by the worker; one with something to lose stays. The caller's own is mid-turn while it asks, so it closes once that turn is over.
fn close(app: &mut App, close: &Value) -> Result<Value, String> {
    let key = addressed(app, &close["to"], close)?;
    let win = &app.windows[&key];
    let closed = name(win);
    if caller(app, close) == Some(key) {
        let id = win.session_id.clone();
        app.closing.retain(|(asked, _)| *asked != id);
        app.closing.push((id, Instant::now()));
        close_when_idle(app);
        let closing = app.windows.contains_key(&key);
        return Ok(json!({"closed": !closing, "closing": closing, "name": closed}));
    }
    if let Some(reason) = keeps_open(win) {
        return Err(format!("{closed} stays open: {reason}."));
    }
    let _ = app.close_window(key);
    Ok(json!({"closed": true, "name": closed}))
}

/// Closes each window that asked to close itself once its turn is over, no message waits for it and nothing else
/// keeps it open; one still held after the queue's life stays.
pub(crate) fn close_when_idle(app: &mut App) {
    let now = Instant::now();
    let windows = &app.windows;
    app.closing.retain(|(id, at)| now.duration_since(*at) <= QUEUE_LIFE && windows.values().any(|win| win.session_id == *id));
    let ready: Vec<u64> = app.windows.iter().filter(|(_, win)| {
        app.closing.iter().any(|(id, _)| *id == win.session_id) && !app.queue.iter().any(|queued| queued.session_id == win.session_id) && keeps_open(win).is_none()
    }).map(|(&key, _)| key).collect();
    for key in ready {
        let id = app.windows[&key].session_id.clone();
        app.closing.retain(|(asked, _)| *asked != id);
        let _ = app.close_window(key);
    }
}

fn keeps_open(win: &crate::app::Win) -> Option<&'static str> {
    let summary = win.summary.as_ref();
    if !summary.is_some_and(|summary| summary.idle || summary.stopped) {
        Some("its turn is not over, or it is reconnecting")
    } else if summary.is_some_and(|summary| summary.background_tasks > 0) {
        Some("background work is running")
    } else if summary.is_some_and(|summary| summary.draft) {
        Some("the composer holds a draft")
    } else if summary.is_some_and(|summary| summary.deciding) || crate::confirm::asking(&win.window) {
        Some("a decision is pending")
    } else {
        None
    }
}

fn frame(app: &mut App, place: &Value) -> Result<Value, String> {
    let key = find(app, place["to"].as_str().unwrap_or_default())?;
    let number = |index: usize| place["frame"][index].as_f64().ok_or("A frame is [x, y, width, height].");
    let (x, y, width, height) = (number(0)?, number(1)?, number(2)?, number(3)?);
    let win = &app.windows[&key];
    win.window.set_outer_position(LogicalPosition::new(x, y));
    // The page runs under the title bar, so tao's inner size is the whole frame: a frame's height is the content's.
    win.window.set_inner_size(LogicalSize::new(width, height + win.titlebar));
    // tao applies both on a later turn of the run loop, and a window never shown sends no Moved or Resized: the list
    // is saved after the save delay.
    app.schedule_save();
    Ok(json!({"frame": [x, y, width, height]}))
}
