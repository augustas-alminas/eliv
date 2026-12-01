//! The session rail, as `rail/SessionRail.svelte` lays it out: a scrolling body (Waiting, then idle sessions as flat
//! cards), a dock under it holding the Working and Settled drawers in one scroll with pinned heads, and a footer.
//! Long lists are virtualized, so the Settled drawer scrolls through every settled session instead of paging 25 at a
//! time.
//!
//! `mod.rs` holds the rail's state and layout; `cards`, `heads` and `dock` draw its parts.

mod cards;
mod dock;
mod heads;
#[cfg(test)]
mod tests;

use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, EventEmitter, IntoElement, ListAlignment, ListState,
    ParentElement, Render, Styled, Subscription, Task, Window, div, list, prelude::*, px,
};
use veil_ui::{
    Icon,
    components::{ButtonSize, ButtonVariant, Tone, button, status},
    palette,
    scrollbar::{GUTTER, ListScrollbar},
    tokens::px as size,
};

use crate::{
    api::Session,
    store::{Connection, Store},
};
use cards::{compact_card, flat_card};
use heads::{drawer_head, waiting_head};

/// The rail's default width on a standard screen (`defaultRailWidthForViewport`).
const RAIL_WIDTH: f32 = 268.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawer {
    Working,
    Settled,
}

/// A row in the body list.
#[derive(Clone, Debug)]
enum BodyItem {
    WaitingHead {
        count: usize,
        tone: Tone,
        label: &'static str,
    },
    Card(String),
}

/// A row in the dock list.
#[derive(Clone, Debug)]
enum DockItem {
    Head(Drawer, usize),
    Card { id: String, compact: bool },
}

pub enum RailEvent {
    Select(String),
}

pub struct Rail {
    store: Entity<Store>,
    body: Vec<BodyItem>,
    body_list: ListState,
    body_scrollbar: ListScrollbar,
    body_hovered: bool,
    dock: Vec<DockItem>,
    dock_list: ListState,
    dock_scrollbar: ListScrollbar,
    dock_hovered: bool,
    selected: Option<String>,
    waiting_open: bool,
    working_open: bool,
    settled_open: bool,
    _observe: Subscription,
    _clock: Task<()>,
}

impl EventEmitter<RailEvent> for Rail {}

impl Rail {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&store, |rail, _, cx| rail.rebuild(cx));
        // Card ages ("4m", "2h") move on their own; repaint twice a minute.
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        let body_list = ListState::new(0, ListAlignment::Top, px(600.));
        let dock_list = ListState::new(0, ListAlignment::Top, px(400.));
        let mut rail = Self {
            store,
            body: Vec::new(),
            body_scrollbar: ListScrollbar::new(body_list.clone()),
            body_list,
            body_hovered: false,
            dock: Vec::new(),
            dock_scrollbar: ListScrollbar::new(dock_list.clone()),
            dock_list,
            dock_hovered: false,
            selected: None,
            waiting_open: true,
            working_open: true,
            settled_open: false,
            _observe: observe,
            _clock: clock,
        };
        rail.rebuild(cx);
        rail
    }

    pub fn set_selected(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected = id;
        cx.notify();
    }

    /// Sorts root sessions into the rail's places, as the web store does: waiting (or failed), idle, working, settled.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let roots: Vec<&Session> = store
            .sessions()
            .iter()
            .filter(|s| s.parent_session_id.is_none())
            .collect();
        let ids = |keep: &dyn Fn(&Session) -> bool| -> Vec<String> {
            roots
                .iter()
                .filter(|s| keep(s))
                .map(|s| s.id.clone())
                .collect()
        };
        let waiting = ids(&|s| matches!(s.status.as_str(), "waiting" | "error"));
        let idle = ids(&|s| {
            !matches!(
                s.status.as_str(),
                "waiting" | "error" | "working" | "starting" | "settled"
            )
        });
        let working = ids(&|s| matches!(s.status.as_str(), "working" | "starting"));
        let settled = ids(&|s| s.status == "settled");

        let mut body = Vec::new();
        if !waiting.is_empty() {
            let any_waiting = roots.iter().any(|s| s.status == "waiting");
            let any_error = roots.iter().any(|s| s.status == "error");
            let label = match (any_waiting, any_error) {
                (true, true) => "Needs attention",
                (false, true) => "Errors",
                _ => "Waiting",
            };
            let tone = if any_waiting { Tone::Warn } else { Tone::Fail };
            body.push(BodyItem::WaitingHead {
                count: waiting.len(),
                tone,
                label,
            });
            if self.waiting_open {
                body.extend(waiting.into_iter().map(BodyItem::Card));
            }
        }
        body.extend(idle.into_iter().map(BodyItem::Card));

        // The Working drawer shows only while something works; Settled only once something has settled.
        let mut dock = Vec::new();
        if !working.is_empty() {
            dock.push(DockItem::Head(Drawer::Working, working.len()));
            if self.working_open {
                dock.extend(
                    working
                        .into_iter()
                        .map(|id| DockItem::Card { id, compact: false }),
                );
            }
        }
        if !settled.is_empty() {
            dock.push(DockItem::Head(Drawer::Settled, settled.len()));
            if self.settled_open {
                dock.extend(
                    settled
                        .into_iter()
                        .map(|id| DockItem::Card { id, compact: true }),
                );
            }
        }

        let (old_body, old_dock) = (self.body.len(), self.dock.len());
        self.body = body;
        self.dock = dock;
        self.body_list.splice(0..old_body, self.body.len());
        self.dock_list.splice(0..old_dock, self.dock.len());
        cx.notify();
    }

    fn toggle(&mut self, drawer: Drawer, cx: &mut Context<Self>) {
        match drawer {
            Drawer::Working => self.working_open = !self.working_open,
            Drawer::Settled => self.settled_open = !self.settled_open,
        }
        self.rebuild(cx);
    }

    fn toggle_waiting(&mut self, cx: &mut Context<Self>) {
        self.waiting_open = !self.waiting_open;
        self.rebuild(cx);
    }

    fn is_open(&self, drawer: Drawer) -> bool {
        match drawer {
            Drawer::Working => self.working_open,
            Drawer::Settled => self.settled_open,
        }
    }

    fn session_card(&self, id: &str, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let Some(session) = store.session(id).cloned() else {
            return div().into_any_element();
        };
        let project = store.project_name(&session.project_id).to_string();
        let selected = self.selected.as_deref() == Some(id);
        if compact {
            compact_card(&session, project, selected, cx).into_any_element()
        } else {
            flat_card(&session, project, selected, cx).into_any_element()
        }
    }

    fn render_body_item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.body.get(ix).cloned() {
            Some(BodyItem::WaitingHead { count, tone, label }) => {
                waiting_head(label, tone, count, cx).into_any_element()
            }
            Some(BodyItem::Card(id)) => self.session_card(&id, false, cx),
            None => div().into_any_element(),
        }
    }

    fn render_dock_item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.dock.get(ix).cloned() {
            Some(DockItem::Head(drawer, count)) => {
                drawer_head(drawer, count, self.is_open(drawer), cx).into_any_element()
            }
            Some(DockItem::Card { id, compact }) => self.session_card(&id, compact, cx),
            None => div().into_any_element(),
        }
    }
}

impl Render for Rail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let online = self.store.read(cx).connection == Connection::Online;
        let dock = self.render_dock(window, cx);
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .h_full()
            .w(px(RAIL_WIDTH))
            .bg(palette::NAV.hsla())
            .border_r(px(size::LINE_WIDTH))
            .border_color(palette::LINE.hsla())
            .child(
                div()
                    .id("rail-body")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .on_hover(cx.listener(|rail, hovered: &bool, _, cx| {
                        rail.body_hovered = *hovered;
                        cx.notify();
                    }))
                    .child(
                        list(self.body_list.clone(), move |ix, _window, cx| {
                            this.update(cx, |rail, cx| rail.render_body_item(ix, cx))
                                .unwrap_or_else(|_| div().into_any_element())
                        })
                        .size_full()
                        .pl(px(size::SPACE_2))
                        .pr(px(GUTTER))
                        .pt(px(size::SPACE_1))
                        .pb(px(size::SPACE_3)),
                    )
                    .child(self.body_scrollbar.render(self.body_hovered)),
            )
            .children(dock)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap(px(size::SPACE_2))
                    .px(px(size::SPACE_3))
                    .py(px(size::SPACE_2))
                    .border_t(px(size::LINE_WIDTH))
                    .border_color(palette::LINE.hsla())
                    .bg(palette::NAV.hsla())
                    .child(if online {
                        status(Tone::Ok, "Online")
                    } else {
                        status(Tone::Fail, "Offline")
                    })
                    // Settings arrives with the shell (Phase 4); the button is here so the rail reads as the web's.
                    .child(button(
                        "rail-settings",
                        Some("Settings".into()),
                        Some(Icon::Sliders),
                        ButtonVariant::Ghost,
                        ButtonSize::Sm,
                    )),
            )
    }
}
