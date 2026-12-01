//! The two card shapes (`rail/SessionCard.svelte`): the flat card the body and Working list, and the compact one-line
//! card Settled lists. Both share one frame for hover, selection and click.

use gpui::{Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, svg};
use veil_ui::{
    Icon, VeilStyled,
    components::{diff_counts, monogram, status_dot},
    icon, palette,
    tokens::{px as size, role},
};

use super::{Rail, RailEvent};
use crate::{
    api::Session,
    assets::harness_mark_path,
    theme::{compact_age, harness_colour, project_monogram, project_tone, status_tone},
};

/// Branch names a repo's main line goes by: they say nothing on a card (`DEFAULT_BRANCHES`).
const DEFAULT_BRANCHES: [&str; 2] = ["main", "master"];
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn harness_mark(harness: &str) -> impl IntoElement {
    svg()
        .path(harness_mark_path(harness))
        .flex_shrink_0()
        .size(px(14.))
        .text_color(harness_colour(harness).hsla())
}

/// `sessionWorkLine` plus the card's branch rules: the label it shows, and the totals.
pub(super) fn work_line(session: &Session) -> (Option<String>, u32, u32) {
    match &session.work {
        Some(work) => (work.label.clone(), work.insertions, work.deletions),
        None => {
            let branch = session
                .git_branch
                .clone()
                .filter(|b| !DEFAULT_BRANCHES.contains(&b.to_lowercase().as_str()));
            (
                branch,
                session.git_insertions.unwrap_or(0),
                session.git_deletions.unwrap_or(0),
            )
        }
    }
}

/// Hover, selection and click, shared by both card shapes (`.eliv-card`). GPUI takes one hover style per element, so
/// the compact card's brighter title on hover (`ink_on_hover`) is part of this one.
fn card_frame(
    id: &str,
    selected: bool,
    ink_on_hover: bool,
    cx: &mut Context<Rail>,
) -> gpui::Stateful<gpui::Div> {
    let select = id.to_string();
    div()
        .id(SharedString::from(id.to_string()))
        .relative()
        .w_full()
        .rounded(px(size::RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| {
            let style = style.bg(palette::HOVER.hsla());
            if ink_on_hover {
                style.text_color(palette::INK.hsla())
            } else {
                style
            }
        })
        .when(selected, |card| {
            card.bg(palette::SELECTED.hsla()).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(size::RULE_WIDTH))
                    .bg(palette::ACCENT_EDGE.hsla()),
            )
        })
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(RailEvent::Select(select.clone()))))
}

/// The flat card: project row, title row, and the work row under it.
pub(super) fn flat_card(
    session: &Session,
    project: String,
    selected: bool,
    cx: &mut Context<Rail>,
) -> impl IntoElement + use<> {
    let (branch, insertions, deletions) = work_line(session);
    let has_diff = insertions > 0 || deletions > 0;
    let has_sub = branch.is_some() || has_diff;

    let project_row = div()
        .flex()
        .items_center()
        .gap(px(size::SPACE_1))
        .min_w_0()
        .type_role(role::META)
        .text_color(palette::INK_3.hsla())
        .child(monogram(
            project_monogram(&project),
            project_tone(&session.project_id),
        ))
        .child(div().flex_1().min_w_0().truncate().child(project))
        .child(
            div()
                .flex_shrink_0()
                .child(compact_age(session.last_activity_at, now_ms())),
        );

    let title_row = div()
        .flex()
        .items_center()
        .gap(px(size::SPACE_2))
        .min_w_0()
        .min_h(px(22.))
        .child(status_dot(status_tone(&session.status, session.pty_alive)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .type_role(role::LABEL_SM)
                .text_color(palette::INK.hsla())
                .child(session.title.clone()),
        )
        .when(!has_sub, |row| row.child(harness_mark(&session.harness)));

    let work_row = div()
        .flex()
        .items_center()
        .gap(px(size::SPACE_2))
        .min_w_0()
        .pl(px(size::DOT + size::SPACE_2))
        .type_role(role::META)
        .text_color(palette::INK_3.hsla())
        .when_some(branch, |row, branch| {
            row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(size::SPACE_HALF))
                    .min_w_0()
                    .max_w(px(130.)) // 18ch of the mono face
                    .type_role(role::MONO_SM)
                    .child(icon(Icon::Branch, palette::INK_3.hsla()))
                    .child(div().min_w_0().truncate().child(branch)),
            )
        })
        .when(has_diff, |row| {
            row.child(diff_counts(insertions, deletions))
        })
        .child(div().ml_auto().child(harness_mark(&session.harness)));

    let card = card_frame(&session.id, selected, false, cx)
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(size::SPACE_2))
        .child(project_row)
        .child(title_row)
        .when(has_sub, |card| card.child(work_row));
    // `.eliv-rail-flat-list { gap: 2px }`: a list item can't see its neighbours, so each card carries the gap below.
    div().w_full().pb(px(2.)).child(card)
}

/// The compact card the Settled drawer lists: monogram, title, age on one line (`.eliv-card[data-compact]`).
pub(super) fn compact_card(
    session: &Session,
    project: String,
    selected: bool,
    cx: &mut Context<Rail>,
) -> impl IntoElement + use<> {
    let card = card_frame(&session.id, selected, true, cx)
        .flex()
        .items_center()
        .gap(px(size::SPACE_2))
        .min_h(px(20.) + px(size::SPACE_HALF * 2.))
        .px(px(size::SPACE_2))
        .py(px(size::SPACE_HALF))
        .text_color(
            if selected {
                palette::INK
            } else {
                palette::INK_2
            }
            .hsla(),
        )
        .child(monogram(
            project_monogram(&project),
            project_tone(&session.project_id),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .type_role(role::LABEL_SM)
                .font_weight(gpui::FontWeight(400.))
                .child(session.title.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .type_role(role::META)
                .text_color(palette::INK_3.hsla())
                .child(compact_age(session.last_activity_at, now_ms())),
        );
    // `.eliv-rail-drawer-list { gap: var(--vl-space-half) }`.
    div().w_full().pb(px(size::SPACE_HALF)).child(card)
}
