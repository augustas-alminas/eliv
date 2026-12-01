//! Sessions and projects as the daemon reports them, kept in sync off the UI thread: Tokio runs the daemon client,
//! and updates reach this entity over a channel.

use std::collections::HashMap;

use futures::StreamExt;
use gpui::{Context, Task};
use gpui_tokio::Tokio;

use crate::{
    api::{Daemon, Event, Project, Session, Ui, Update},
    terminal::TerminalFont,
};

/// `TerminalPrefsStore`'s defaults in the web app: Cascadia Mono 14px, line height 1.0.
fn terminal_font(ui: Option<&Ui>) -> TerminalFont {
    let family = ui
        .map(|ui| ui.font_family.trim())
        .filter(|family| !family.is_empty())
        .unwrap_or("Cascadia Mono");
    TerminalFont {
        family: family.to_string().into(),
        size: ui.map_or(14., |ui| ui.font_size.clamp(11., 22.)),
        line_height: ui.map_or(1., |ui| ui.line_height.clamp(1., 1.4)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Connection {
    Connecting,
    Online,
    Offline(String),
}

pub struct Store {
    pub daemon: Daemon,
    pub connection: Connection,
    /// The terminal's face from the daemon's config; the web's defaults until the first snapshot.
    pub terminal_font: TerminalFont,
    projects: HashMap<String, Project>,
    /// Most recent activity first.
    sessions: Vec<Session>,
    _sync: Task<()>,
}

impl Store {
    pub fn new(daemon: Daemon, cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let client = daemon.clone();
        let pump = Tokio::spawn(cx, client.sync(tx));
        let sync = cx.spawn(async move |this, cx| {
            let _pump = pump; // dropping it would cancel the Tokio task
            while let Some(update) = rx.next().await {
                if this
                    .update(cx, |store, cx| store.apply(update, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            daemon,
            connection: Connection::Connecting,
            terminal_font: terminal_font(None),
            projects: HashMap::new(),
            sessions: Vec::new(),
            _sync: sync,
        }
    }

    /// A store over a fixed snapshot with no daemon behind it, for render tests.
    #[cfg(test)]
    pub fn from_snapshot(snapshot: crate::api::Bootstrap) -> Self {
        let mut store = Self {
            daemon: Daemon::new("127.0.0.1", 0),
            connection: Connection::Online,
            terminal_font: terminal_font(snapshot.ui.as_ref()),
            projects: snapshot
                .projects
                .into_iter()
                .map(|p| (p.id.clone(), p))
                .collect(),
            sessions: snapshot.sessions,
            _sync: Task::ready(()),
        };
        store.sort();
        store
    }

    fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Snapshot(snapshot) => {
                self.terminal_font = terminal_font(snapshot.ui.as_ref());
                self.projects = snapshot
                    .projects
                    .into_iter()
                    .map(|p| (p.id.clone(), p))
                    .collect();
                self.sessions = snapshot.sessions;
                self.sort();
                self.connection = Connection::Online;
            }
            Update::Event(Event::SessionUpsert { session }) => {
                match self.sessions.iter_mut().find(|s| s.id == session.id) {
                    Some(existing) => *existing = *session,
                    None => self.sessions.push(*session),
                }
                self.sort();
            }
            Update::Event(Event::SessionRemoved { session_id }) => {
                self.sessions.retain(|s| s.id != session_id)
            }
            Update::Event(Event::ProjectUpsert { project }) => {
                self.projects.insert(project.id.clone(), project);
            }
            Update::Event(Event::SessionsRefresh | Event::Other) => return,
            Update::Offline(reason) => self.connection = Connection::Offline(reason),
        }
        cx.notify();
    }

    fn sort(&mut self) {
        self.sessions
            .sort_by_key(|a| std::cmp::Reverse(a.last_activity_at));
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn project_name(&self, id: &str) -> &str {
        self.projects
            .get(id)
            .map_or("Unknown project", |p| p.name.as_str())
    }
}
