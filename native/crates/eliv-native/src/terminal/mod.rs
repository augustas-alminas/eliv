//! A live terminal for one session. The socket and the parser run on Tokio (`pty.rs`, `protocol.rs`), the screen lives
//! behind a lock (`model.rs`), and this view draws it (`element.rs`), turns keys, wheel and text into input
//! (`input.rs`) and wakes at most once a frame however fast output arrives.

pub mod colors;
mod element;
mod hold;
mod input;
mod model;
mod protocol;
mod pty;
mod snapshot;
#[cfg(test)]
mod tests;

use std::{cell::Cell, ops::Range, rc::Rc, sync::Arc};

use alacritty_terminal::grid::Scroll;
use futures::{
    StreamExt,
    channel::mpsc::{self, UnboundedSender},
};
use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, Pixels, Render, ScrollDelta, ScrollEvent, SharedString, Subscription, Task,
    UTF16Selection, Window, div, prelude::*, px,
};
use gpui_tokio::Tokio;
use veil_ui::{VeilStyled, palette, tokens::px as space, tokens::role};

pub use element::TerminalFont;
use element::{Geometry, TerminalElement};
use input::{Key, Wheel};
use model::Model;
use protocol::Conn;
use pty::{Notice, Outbound};

use crate::theme;

/// A solo terminal on a very wide window keeps a readable measure, about 200 columns (web: `terminal-pane.css`).
const MAX_WIDTH: f32 = 1680.;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Connecting,
    Live,
    Ended(String),
}

pub struct TerminalView {
    model: Arc<Model>,
    palette: colors::Palette,
    font: TerminalFont,
    harness: SharedString,
    focus: FocusHandle,
    outbound: UnboundedSender<Outbound>,
    geometry: Rc<Cell<Geometry>>,
    status: Status,
    /// An IME composition in progress, drawn at the cursor until it's committed.
    marked: Option<SharedString>,
    /// Wheel travel not yet worth a whole line.
    wheel: f32,
    _pump: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl TerminalView {
    pub fn new(
        url: String,
        harness: SharedString,
        font: TerminalFont,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = Arc::new(Model::new());
        let palette = theme::terminal_palette();
        let (outbound, outbound_rx) = mpsc::unbounded();
        let (notices, mut notice_rx) = mpsc::unbounded();
        let socket = Tokio::spawn(
            cx,
            pty::run(url, Conn::new(model.clone(), palette), outbound_rx, notices),
        );
        let pump = cx.spawn(async move |this, cx| {
            let _socket = socket; // dropping it would cancel the Tokio task
            while let Some(notice) = notice_rx.next().await {
                if this.update(cx, |view, cx| view.notice(notice, cx)).is_err() {
                    break;
                }
            }
        });
        Self::build(model, outbound, pump, harness, font, window, cx)
    }

    /// The view over a model, whatever feeds it: the socket in the app, the test itself in tests.
    fn build(
        model: Arc<Model>,
        outbound: UnboundedSender<Outbound>,
        pump: Task<()>,
        harness: SharedString,
        font: TerminalFont,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.on_focus(&focus, window, |view, _, cx| view.focus_changed(true, cx)),
            cx.on_blur(&focus, window, |view, _, cx| view.focus_changed(false, cx)),
        ];
        Self {
            model,
            palette: theme::terminal_palette(),
            font,
            harness,
            focus,
            outbound,
            geometry: Rc::default(),
            status: Status::Connecting,
            marked: None,
            wheel: 0.,
            _pump: pump,
            _subscriptions: subscriptions,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    fn notice(&mut self, notice: Notice, cx: &mut Context<Self>) {
        match notice {
            Notice::Live => self.status = Status::Live,
            Notice::Redraw => self.model.take_dirty(),
            Notice::Clipboard(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Notice::Ended(reason) => self.status = Status::Ended(reason),
        }
        cx.notify();
    }

    fn mode(&self) -> alacritty_terminal::term::TermMode {
        *self.model.term.lock().mode()
    }

    fn send(&self, bytes: Vec<u8>) {
        self.outbound.unbounded_send(Outbound::Input(bytes)).ok();
    }

    /// Input from the user: the view follows the newest output again, as xterm.js does.
    fn type_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Ended(_)) || bytes.is_empty() {
            return;
        }
        let mut term = self.model.term.lock();
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
            cx.notify();
        }
        drop(term);
        self.send(bytes);
    }

    fn focus_changed(&mut self, focused: bool, cx: &mut Context<Self>) {
        if let Some(report) = input::focus(focused, self.mode()) {
            self.send(report.to_vec());
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode();
        match input::key(event, mode, &self.harness) {
            Key::Send(bytes) => self.type_bytes(bytes, cx),
            Key::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.type_bytes(input::paste(&text, mode), cx);
                }
            }
            Key::Page(up) => {
                let page = if up { Scroll::PageUp } else { Scroll::PageDown };
                self.model.term.lock().scroll_display(page);
                cx.notify();
            }
            Key::Pass => return,
        }
        cx.stop_propagation();
    }

    fn scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let geometry = self.geometry.get();
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => delta.y / geometry.cell.height.max(px(1.)),
        };
        let mode = self.mode();
        self.wheel += lines / input::wheel_unit(mode, &self.harness);
        let whole = self.wheel.trunc();
        self.wheel -= whole;
        if whole == 0. {
            return;
        }
        let grid = geometry.grid.unwrap_or(model::GridSize::INITIAL);
        let offset = event.position - geometry.origin;
        let cell = (
            ((offset.x / geometry.cell.width.max(px(1.))) as u16 + 1).clamp(1, grid.cols),
            ((offset.y / geometry.cell.height.max(px(1.))) as u16 + 1).clamp(1, grid.rows),
        );
        match input::wheel(whole as i32, mode, &self.harness, cell, event.modifiers) {
            Wheel::Send(bytes) => self.send(bytes),
            Wheel::Scroll(lines) => {
                self.model.term.lock().scroll_display(Scroll::Delta(lines));
                cx.notify();
            }
        }
        cx.stop_propagation();
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = match &self.status {
            Status::Ended(reason) => Some(format!("The terminal closed: {reason}")),
            _ => None,
        };
        div()
            .id("terminal")
            .track_focus(&self.focus)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| window.focus(&view.focus, cx)),
            )
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(theme::terminal_colour(self.palette.background))
            .children(note.map(|note| {
                div()
                    .px(px(space::SPACE_4))
                    .py(px(space::SPACE_2))
                    .border_b(px(space::LINE_WIDTH))
                    .border_color(palette::LINE.hsla())
                    .type_role(role::BODY_SM)
                    .text_color(palette::INK_3.hsla())
                    .child(note)
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(px(MAX_WIDTH))
                    .mx_auto()
                    .py(px(space::SPACE_3))
                    .px(px(space::SPACE_4))
                    .child(TerminalElement {
                        view: cx.entity(),
                        model: self.model.clone(),
                        focus: self.focus.clone(),
                        font: self.font.clone(),
                        palette: self.palette,
                        geometry: self.geometry.clone(),
                        outbound: self.outbound.clone(),
                        marked: self.marked.clone(),
                    }),
            )
    }
}

/// Text input through the platform: typed characters, AltGr, dead keys, and IME compositions and commits. The
/// terminal holds no editable text of its own, so only a composition in progress has a range.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.marked.as_ref()?;
        let units: Vec<u16> = marked.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        String::from_utf16(&units[range]).ok()
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked.as_ref().map_or(0, |m| m.encode_utf16().count());
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked.as_ref().map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = None;
        self.type_bytes(text.as_bytes().to_vec(), cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _selected: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = (!text.is_empty()).then(|| SharedString::from(text.to_string()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let geometry = self.geometry.get();
        Some(Bounds::new(geometry.cursor, geometry.cell))
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        !matches!(self.status, Status::Ended(_))
    }
}
