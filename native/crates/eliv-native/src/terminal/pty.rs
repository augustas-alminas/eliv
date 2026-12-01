//! The terminal's socket, `WS /ws/pty/:id`, on Tokio. It feeds the protocol (`protocol.rs`), which parses into the
//! model off the UI thread, and carries out what the protocol asks: frames to the daemon, wakeups and clipboard writes
//! to the UI.

use std::time::Instant;

use anyhow::Context as _;
use futures::{
    SinkExt, StreamExt,
    channel::mpsc::{UnboundedReceiver, UnboundedSender},
};
use tokio_tungstenite::tungstenite::Message;

use super::{
    model::GridSize,
    protocol::{Conn, Effect},
};

/// From the view to the socket.
#[derive(Debug)]
pub enum Outbound {
    /// Bytes for the PTY, already encoded.
    Input(Vec<u8>),
    /// The view has room for this size.
    Resize(GridSize),
}

/// From the socket to the view.
#[derive(Debug)]
pub enum Notice {
    Live,
    Redraw,
    Clipboard(String),
    /// The session or the connection ended, and why.
    Ended(String),
}

pub async fn run(
    url: String,
    mut conn: Conn,
    mut outbound: UnboundedReceiver<Outbound>,
    ui: UnboundedSender<Notice>,
) {
    let reason = match serve(&url, &mut conn, &mut outbound, &ui).await {
        Ok(reason) => reason,
        Err(error) => format!("{error:#}"),
    };
    ui.unbounded_send(Notice::Ended(reason)).ok();
}

async fn serve(
    url: &str,
    conn: &mut Conn,
    outbound: &mut UnboundedReceiver<Outbound>,
    ui: &UnboundedSender<Notice>,
) -> anyhow::Result<String> {
    let (socket, _) = tokio_tungstenite::connect_async(url)
        .await
        .context("connect to the terminal")?;
    let (mut sink, mut stream) = socket.split();
    ui.unbounded_send(Notice::Live)?;
    loop {
        let deadline = conn.deadline();
        let wake = tokio::time::Instant::from_std(deadline.unwrap_or_else(Instant::now));
        tokio::select! {
            frame = stream.next() => match frame.transpose()? {
                Some(Message::Binary(bytes)) => conn.on_binary(&bytes, Instant::now()),
                Some(Message::Text(text)) => conn.on_text(&text, Instant::now()),
                Some(Message::Close(_)) | None => return Ok("the daemon closed the terminal".into()),
                Some(_) => {}
            },
            command = outbound.next() => match command {
                Some(Outbound::Input(bytes)) => conn.on_input(bytes),
                Some(Outbound::Resize(size)) => conn.on_resize(size, Instant::now()),
                None => return Ok("the view closed".into()),
            },
            () = tokio::time::sleep_until(wake), if deadline.is_some() => conn.on_timer(Instant::now()),
        }
        let mut wrote = false;
        for effect in conn.take_effects() {
            match effect {
                Effect::Binary(bytes) => {
                    sink.feed(Message::Binary(bytes.into())).await?;
                    wrote = true;
                }
                Effect::Text(text) => {
                    sink.feed(Message::Text(text.into())).await?;
                    wrote = true;
                }
                Effect::Redraw => ui.unbounded_send(Notice::Redraw)?,
                Effect::Clipboard(text) => ui.unbounded_send(Notice::Clipboard(text))?,
                Effect::Closed(reason) => return Ok(reason),
            }
        }
        if wrote {
            sink.flush().await?;
        }
    }
}
