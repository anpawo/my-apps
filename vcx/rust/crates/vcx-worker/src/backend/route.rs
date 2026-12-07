//! Project routing by his word table (`project::table`): a window opened at `/` or `~` starts its first task in the
//! project its prompt names, else the one the text of its pictures names, `/` when neither does. The prompt is
//! already in the chat; the agent starts in the project behind it. At `/`, the words of the agent's first answer are
//! the second and last try: a project found there is told to the agent with the next prompt; with none, the window
//! stays at `/` and says so in the chat.

use super::SessionBackend;
use crate::session::Outgoing;
use crate::{picture, project};
use serde_json::json;
use std::path::Path;
use std::rc::Rc;

const ROOT: &str = "/";
const READING: &str = "Reading the picture…";
const WORKING: &str = "Working…";
const NO_PROJECT: &str = "No project found for this chat: it stays at /.";

impl SessionBackend {
    /// His word table, when `text` and `images` are the first prompt of a window at `/` or `~`.
    pub(super) fn routing(&self, text: &str, images: &[String], retry: bool) -> Option<project::Routes> {
        let home = vcx_config::homes::home_directory();
        let first = {
            let session = self.session.borrow();
            !retry && !session.busy && !(text.trim().is_empty() && images.is_empty()) && session.routable(&home.to_string_lossy())
        };
        first.then(|| project::table(&self.config.settings)).flatten()
    }

    /// Starts a new agent in the project the prompt names before `outgoing` goes, at `/` when it names none.
    pub(super) async fn route(self: &Rc<Self>, outgoing: &mut Outgoing, routes: &project::Routes, text: &str, images: &[String]) -> Result<(), String> {
        let home = vcx_config::homes::home_directory();
        let mut project = project::folder(routes, &home, text);
        if project.is_none() && !images.is_empty() {
            self.session.borrow_mut().status = READING.into();
            self.schedule();
            let pictures = images.to_vec();
            let read = tokio::task::spawn_blocking(move || pictures.iter().map(|path| picture::text(Path::new(path))).collect::<Vec<_>>().join("\n"));
            project = project::folder(routes, &home, &read.await.unwrap_or_default());
            self.session.borrow_mut().status = WORKING.into();
        }
        self.session.borrow().trace("route", json!({"try": "prompt", "project": project}));
        let found = project.is_some();
        let project = project.unwrap_or_else(|| ROOT.into());
        if project != self.session.borrow().cwd {
            self.reopen_in(outgoing, &project).await?;
        }
        self.session.borrow_mut().answer_route = !found;
        Ok(())
    }

    /// The second and last try, once the first answer is in. The agent holds the chat where it stands, so it is told
    /// to cd with the next prompt, as a session that found its project itself.
    pub(super) fn route_by_answer(self: &Rc<Self>) {
        let Some(routes) = project::table(&self.config.settings) else { return };
        let answer = self.session.borrow().answer_text();
        let project = project::folder(&routes, &vcx_config::homes::home_directory(), &answer);
        self.session.borrow().trace("route", json!({"try": "answer", "project": project}));
        let Some(project) = project else { return self.session.borrow_mut().notice(NO_PROJECT) };
        let moved = self.session.borrow_mut().follow_project(&project);
        self.run_effects(vec![moved]);
    }

    async fn reopen_in(self: &Rc<Self>, outgoing: &mut Outgoing, project: &str) -> Result<(), String> {
        let (previous, stopping) = {
            let mut session = self.session.borrow_mut();
            let previous = (session.cwd.clone(), session.conversation_directory.clone());
            session.cwd = project.to_owned();
            session.conversation_directory = project.to_owned();
            session.clear_repository();
            (previous, session.stop_requested)
        };
        if let Err(error) = self.activate(&self.current_account(), None, None).await {
            let mut session = self.session.borrow_mut();
            (session.cwd, session.conversation_directory) = previous;
            return Err(error);
        }
        {
            let mut session = self.session.borrow_mut();
            session.injected_context.clear();
            session.busy = true;
            session.stop_requested = stopping;
            session.status = WORKING.into();
            outgoing.params["threadId"] = json!(session.thread_id.clone().unwrap_or_default());
            outgoing.params["cwd"] = json!(session.cwd);
        }
        let backend = Rc::clone(self);
        self.detach(async move { backend.refresh_catalog().await });
        Ok(())
    }
}
