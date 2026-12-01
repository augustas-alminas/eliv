//! Render tests: the rail drawn headlessly on GPUI's test platform through every state.

use super::*;
use crate::api::{Bootstrap, Project};
use gpui::{TestAppContext, VisualTestContext};

fn session(ix: usize, status: &str) -> Session {
    Session {
        id: format!("S{ix:04}"),
        project_id: format!("P{}", ix % 3),
        profile_name: "claude".into(),
        harness: ["claude", "pi", "agy", "shell"][ix % 4].into(),
        kind: "interactive".into(),
        parent_session_id: None,
        title: format!("Session {ix} with a title long enough to truncate in the rail"),
        status: status.into(),
        git_branch: ix.is_multiple_of(3).then(|| format!("feat-branch-{ix}")),
        git_insertions: Some(ix as u32 * 7),
        git_deletions: Some(ix as u32 % 5),
        last_activity_at: 1_800_000_000_000 - ix as i64 * 60_000,
        pty_alive: ix.is_multiple_of(2),
        work: None,
    }
}

/// `count` sessions per status, in that order of recency.
fn snapshot(statuses: &[(&str, usize)]) -> Bootstrap {
    let mut sessions = Vec::new();
    for (status, count) in statuses {
        for _ in 0..*count {
            sessions.push(session(sessions.len(), status));
        }
    }
    let projects = (0..3)
        .map(|i| Project {
            id: format!("P{i}"),
            name: format!("project-{i}"),
        })
        .collect();
    Bootstrap {
        projects,
        sessions,
        ui: None,
    }
}

fn open<'a>(
    statuses: &[(&str, usize)],
    cx: &'a mut TestAppContext,
) -> (Entity<Rail>, &'a mut VisualTestContext) {
    let store = cx.new(|_| Store::from_snapshot(snapshot(statuses)));
    cx.add_window_view(|_, cx| Rail::new(store, cx))
}

/// Lays out, prepaints and paints a whole frame, list items included: where element-building panics surface.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

#[gpui::test]
fn every_drawer_draws_open_and_closed(cx: &mut TestAppContext) {
    let (rail, cx) = open(
        &[
            ("waiting", 2),
            ("error", 1),
            ("idle", 30),
            ("working", 3),
            ("settled", 400),
        ],
        cx,
    );
    draw(cx);
    for drawer in [Drawer::Working, Drawer::Settled] {
        for _ in 0..2 {
            rail.update(cx, |rail, cx| rail.toggle(drawer, cx));
            draw(cx);
        }
    }
    rail.update(cx, |rail, cx| rail.toggle_waiting(cx));
    draw(cx);

    // Settled open and scrolled: the dock virtualizes and pins Settled's head over it.
    rail.update(cx, |rail, cx| rail.toggle(Drawer::Settled, cx));
    draw(cx);
    rail.update(cx, |rail, cx| {
        rail.dock_list.scroll_by(px(2_000.));
        cx.notify();
    });
    draw(cx);
    draw(cx);
    let top = rail.read_with(cx, |rail, _| rail.dock_list.logical_scroll_top());
    assert!(top.item_ix > 0, "the dock scrolls as one list: {top:?}");
}

#[gpui::test]
fn a_short_dock_draws_at_its_natural_height(cx: &mut TestAppContext) {
    let (rail, cx) = open(&[("idle", 3), ("working", 1), ("settled", 2)], cx);
    draw(cx);
    rail.update(cx, |rail, cx| rail.toggle(Drawer::Settled, cx));
    draw(cx);
}

#[gpui::test]
fn an_empty_rail_draws(cx: &mut TestAppContext) {
    let (_, cx) = open(&[], cx);
    draw(cx);
}
