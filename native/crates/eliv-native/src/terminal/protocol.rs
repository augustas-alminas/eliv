//! The `WS /ws/pty/:id` protocol (docs/api.md) as a state machine with no I/O: frames and requests in, effects out.
//! The socket task (`pty.rs`) drives it; tests drive it directly.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::{Event, WindowSize},
    grid::Dimensions,
    term::TermMode,
    vte::ansi::{NamedColor, Processor},
};
use serde::Deserialize;

use super::{
    colors::Palette,
    hold::{ClearHold, Pass},
    model::{GridSize, Model, Terminal},
};

/// A run of size changes (a window drag) resizes at its first change and once more this long after its last, so a
/// drag costs the program two redraws, not one per frame (web: `RESIZE_SETTLE_MS`).
pub const SETTLE: Duration = Duration::from_millis(100);
/// Long enough for a program to see the shorter size as its own resize; sent back to back, the two sizes cancel
/// out (web: `REPAINT_NUDGE_MS`, measured with Node on ConPTY).
pub const NUDGE: Duration = Duration::from_millis(80);

/// The daemon's text frames.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    ReplayStart {
        cols: u16,
        rows: u16,
        #[serde(default)]
        truncated: bool,
    },
    ReplayEnd,
    Closed {
        #[serde(default)]
        reason: String,
    },
}

pub fn parse_control(text: &str) -> Option<Control> {
    serde_json::from_str(text).ok()
}

/// What the socket task does next.
#[derive(Debug, PartialEq)]
pub enum Effect {
    /// Bytes for the PTY: user input, or the terminal's answers to the program's queries.
    Binary(Vec<u8>),
    /// A control frame for the daemon (a resize).
    Text(String),
    /// The screen changed and the UI hasn't been told yet.
    Redraw,
    /// The program copied text (`OSC 52`).
    Clipboard(String),
    /// The session ended; the reason is the daemon's.
    Closed(String),
}

pub struct Conn {
    model: Arc<Model>,
    palette: Palette,
    parser: Processor,
    hold: ClearHold,
    /// While a snapshot is replayed, whether the daemon cut it short. Nothing replayed answers the program: its
    /// queries are history (web: `#replaying`).
    replay: Option<bool>,
    /// The size the PTY has, as far as this client knows.
    pty_size: Option<GridSize>,
    /// The size the view has room for.
    wanted: Option<GridSize>,
    settle: Option<Instant>,
    settle_pending: bool,
    nudge: Option<Instant>,
    /// `OSC 4` is answered only after `OSC 10;?` or `OSC 11;?` was seen: ConPTY swallows those two and answers DA1
    /// itself, so late `OSC 4` answers would land in the program's input (docs/providers.md §4.3).
    saw_color_query: bool,
    effects: Vec<Effect>,
}

impl Conn {
    pub fn new(model: Arc<Model>, palette: Palette) -> Self {
        Self {
            model,
            palette,
            parser: Processor::new(),
            hold: ClearHold::default(),
            replay: None,
            pty_size: None,
            wanted: None,
            settle: None,
            settle_pending: false,
            nudge: None,
            saw_color_query: false,
            effects: Vec::new(),
        }
    }

    pub fn take_effects(&mut self) -> std::vec::Drain<'_, Effect> {
        self.effects.drain(..)
    }

    /// The next moment `on_timer` has work.
    pub fn deadline(&self) -> Option<Instant> {
        [
            self.settle,
            self.nudge,
            self.hold.deadline(),
            self.parser.sync_timeout().sync_timeout(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub fn on_binary(&mut self, chunk: &[u8], now: Instant) {
        match self.hold.push(chunk, now) {
            Pass::Now(bytes) => self.parse(bytes),
            Pass::Flush(bytes) => self.parse(&bytes),
            Pass::Held => {}
        }
    }

    pub fn on_text(&mut self, text: &str, now: Instant) {
        match parse_control(text) {
            Some(Control::ReplayStart {
                cols,
                rows,
                truncated,
            }) => self.start_replay(GridSize { cols, rows }, truncated),
            Some(Control::ReplayEnd) => self.end_replay(now),
            Some(Control::Closed { reason }) => self.effects.push(Effect::Closed(reason)),
            None => {}
        }
    }

    pub fn on_input(&mut self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.effects.push(Effect::Binary(bytes));
        }
    }

    pub fn on_resize(&mut self, size: GridSize, now: Instant) {
        if size.cols == 0 || size.rows == 0 || self.wanted == Some(size) {
            return;
        }
        self.wanted = Some(size);
        if self.settle.is_none() {
            self.apply_size();
        } else {
            self.settle_pending = true;
        }
        self.settle = Some(now + SETTLE);
    }

    pub fn on_timer(&mut self, now: Instant) {
        let due = |at: Option<Instant>| at.is_some_and(|at| at <= now);
        if due(self.settle) {
            self.settle = None;
            if std::mem::take(&mut self.settle_pending) {
                self.apply_size();
            }
        }
        if due(self.nudge) {
            self.nudge = None;
            self.apply_size();
        }
        if due(self.hold.deadline()) {
            let held = self.hold.take();
            self.parse(&held);
        }
        if due(self.parser.sync_timeout().sync_timeout()) {
            let model = self.model.clone();
            let mut term = model.term.lock_unfair();
            self.parser.stop_sync(&mut *term);
            self.answer(&term);
            drop(term);
            self.redraw();
        }
    }

    fn parse(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let model = self.model.clone();
        let mut term = model.term.lock_unfair();
        self.parser.advance(&mut *term, bytes);
        self.answer(&term);
        drop(term);
        // Bytes that all went into a synchronized update change nothing on screen yet.
        if self.parser.sync_bytes_count() < bytes.len() {
            self.redraw();
        }
    }

    fn redraw(&mut self) {
        if self.model.mark_dirty() {
            self.effects.push(Effect::Redraw);
        }
    }

    /// Answers what the parser was asked while it ran.
    fn answer(&mut self, term: &Terminal) {
        let events = self.model.listener.drain();
        if self.replay.is_some() {
            return;
        }
        for event in events {
            match event {
                Event::PtyWrite(text) => self.effects.push(Effect::Binary(text.into_bytes())),
                Event::ColorRequest(index, format) => {
                    let dynamic = index == NamedColor::Foreground as usize
                        || index == NamedColor::Background as usize;
                    self.saw_color_query |= dynamic;
                    if dynamic || self.saw_color_query {
                        let rgb = self.palette.resolve(term.colors(), index);
                        self.effects.push(Effect::Binary(format(rgb).into_bytes()));
                    }
                }
                Event::TextAreaSizeRequest(format) => {
                    let (cell_width, cell_height) = self.model.cell_px();
                    let size = GridSize::of(term);
                    let window = WindowSize {
                        num_lines: size.rows,
                        num_cols: size.cols,
                        cell_width,
                        cell_height,
                    };
                    self.effects
                        .push(Effect::Binary(format(window).into_bytes()));
                }
                Event::ClipboardStore(_, text) => self.effects.push(Effect::Clipboard(text)),
                _ => {}
            }
        }
    }

    /// `replay_start` can come at any time: the client fell behind, or it just connected. Start from a blank
    /// terminal at the PTY's size, so the snapshot lays out as the program wrote it.
    fn start_replay(&mut self, size: GridSize, truncated: bool) {
        let size = if size.cols == 0 || size.rows == 0 {
            GridSize::INITIAL
        } else {
            size
        };
        self.hold = ClearHold::default();
        self.parser = Processor::new();
        *self.model.term.lock() = self.model.fresh_term(size);
        self.model.listener.drain();
        self.pty_size = Some(size);
        self.replay = Some(truncated);
        self.redraw();
    }

    fn end_replay(&mut self, now: Instant) {
        let Some(truncated) = self.replay else {
            return;
        };
        let held = self.hold.take();
        self.parse(&held);
        {
            let model = self.model.clone();
            let mut term = model.term.lock_unfair();
            self.parser.stop_sync(&mut *term);
            self.answer(&term);
        }
        self.replay = None;
        let drift = self
            .wanted
            .is_some_and(|wanted| Some(wanted) != self.pty_size);
        // The snapshot was laid out at the PTY's size; reflow it to the view's, and tell the PTY if they differ.
        self.apply_size();
        let alternate = self.model.term.lock().mode().contains(TermMode::ALT_SCREEN);
        if truncated && !drift && alternate {
            self.nudge_repaint(now);
        }
        self.redraw();
    }

    /// A replay cut short by the daemon's ring restores a full-screen program's modes but only what it painted
    /// last; one that repaints by diff leaves the rest blank. A row less, then the size back, makes it paint the
    /// whole screen. The size sent back is read when the timer fires, so a real resize in between wins.
    fn nudge_repaint(&mut self, now: Instant) {
        let Some(size) = self.wanted.or(self.pty_size) else {
            return;
        };
        if size.rows < 3 {
            return;
        }
        self.send_resize(GridSize {
            rows: size.rows - 1,
            ..size
        });
        self.nudge = Some(now + NUDGE);
    }

    /// Brings the terminal and the PTY to the view's size; each only when it differs.
    fn apply_size(&mut self) {
        let Some(size) = self.wanted else {
            return;
        };
        if self.replay.is_some() {
            return;
        }
        let resized = {
            let mut term = self.model.term.lock();
            let differs =
                term.columns() != size.columns() || term.screen_lines() != size.screen_lines();
            if differs {
                term.resize(size);
            }
            differs
        };
        if resized {
            self.redraw();
        }
        if self.pty_size != Some(size) {
            self.send_resize(size);
        }
    }

    fn send_resize(&mut self, size: GridSize) {
        self.pty_size = Some(size);
        let frame = format!(
            r#"{{"type":"resize","cols":{},"rows":{}}}"#,
            size.cols, size.rows
        );
        self.effects.push(Effect::Text(frame));
    }
}
