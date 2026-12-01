//! The daemon's HTTP and WebSocket API (docs/api.md), as far as the spike reads it. Runs on Tokio; nothing here
//! touches the UI thread. A native client sends no `Origin`, which the daemon's same-origin check accepts.

use std::time::Duration;

use anyhow::Context as _;
use futures::{StreamExt, channel::mpsc::UnboundedSender};
use serde::Deserialize;
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Debug, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
}

/// A wrapper-workspace session's own work summary (docs/workspaces.md).
#[derive(Clone, Debug, Deserialize)]
pub struct Work {
    pub label: Option<String>,
    #[serde(default)]
    #[expect(dead_code, reason = "reserved for the card's `+N` extra-task badge")]
    pub extra: u32,
    #[serde(default)]
    pub insertions: u32,
    #[serde(default)]
    pub deletions: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Session {
    pub id: String,
    pub project_id: String,
    #[expect(dead_code, reason = "reserved for per-profile badges")]
    pub profile_name: String,
    pub harness: String,
    #[expect(dead_code, reason = "reserved for delegated child rendering")]
    pub kind: String,
    pub parent_session_id: Option<String>,
    pub title: String,
    pub status: String,
    pub git_branch: Option<String>,
    pub git_insertions: Option<u32>,
    pub git_deletions: Option<u32>,
    pub last_activity_at: i64,
    #[serde(default)]
    pub pty_alive: bool,
    #[serde(default)]
    pub work: Option<Work>,
}

/// The daemon's terminal typography preferences, as the UI reads them (`UiPublic`).
#[derive(Clone, Debug, Deserialize)]
pub struct Ui {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
}

#[derive(Debug, Deserialize)]
pub struct Bootstrap {
    pub projects: Vec<Project>,
    pub sessions: Vec<Session>,
    #[serde(default)]
    pub ui: Option<Ui>,
}

/// `WS /ws/events` frames the spike acts on; everything else is ignored.
#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub enum Event {
    #[serde(rename = "session.upsert")]
    SessionUpsert { session: Box<Session> },
    #[serde(rename = "session.removed")]
    SessionRemoved { session_id: String },
    #[serde(rename = "sessions.refresh")]
    SessionsRefresh,
    #[serde(rename = "project.upsert")]
    ProjectUpsert { project: Project },
    #[serde(other)]
    Other,
}

/// What the store hears from the daemon.
#[derive(Debug)]
pub enum Update {
    Snapshot(Bootstrap),
    Event(Event),
    Offline(String),
}

#[derive(Clone, Debug)]
pub struct Daemon {
    http: String,
    ws: String,
    client: reqwest::Client,
}

impl Daemon {
    pub fn new(host: &str, port: u16) -> Self {
        Self {
            http: format!("http://{host}:{port}"),
            ws: format!("ws://{host}:{port}"),
            client: reqwest::Client::new(),
        }
    }

    pub fn pty_url(&self, session_id: &str) -> String {
        format!("{}/ws/pty/{session_id}", self.ws)
    }

    async fn bootstrap(&self) -> anyhow::Result<Bootstrap> {
        let response = self
            .client
            .get(format!("{}/api/bootstrap", self.http))
            .send()
            .await?
            .error_for_status()?;
        response.json().await.context("decode /api/bootstrap")
    }

    /// Keeps the store in sync for as long as it listens: subscribe to events, take a snapshot, then apply events.
    /// Subscribing first means nothing between the snapshot and the subscription is lost; upserts are idempotent.
    /// When the daemon goes away, report it and start over.
    pub async fn sync(self, tx: UnboundedSender<Update>) {
        loop {
            let reason = match self.sync_once(&tx).await {
                Ok(()) => "the daemon closed the event stream".to_string(),
                Err(error) => format!("{error:#}"),
            };
            if tx.unbounded_send(Update::Offline(reason)).is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(750)).await;
        }
    }

    async fn sync_once(&self, tx: &UnboundedSender<Update>) -> anyhow::Result<()> {
        let (mut events, _) = tokio_tungstenite::connect_async(format!("{}/ws/events", self.ws))
            .await
            .context("connect /ws/events")?;
        tx.unbounded_send(Update::Snapshot(self.bootstrap().await?))?;
        while let Some(frame) = events.next().await {
            if let Message::Text(text) = frame? {
                match serde_json::from_str::<Event>(&text) {
                    Ok(Event::SessionsRefresh) => {
                        tx.unbounded_send(Update::Snapshot(self.bootstrap().await?))?
                    }
                    Ok(event) => tx.unbounded_send(Update::Event(event))?,
                    Err(_) => {} // a frame this client doesn't read yet
                }
            }
        }
        Ok(())
    }
}
