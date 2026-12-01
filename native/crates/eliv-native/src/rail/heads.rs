//! Section heads: the body's Waiting head and the dock's drawer heads.

use gpui::{Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use veil_ui::{
    Icon, VeilStyled,
    components::{BadgeTone, Tone, badge, status_dot},
    icon, palette,
    tokens::{px as size, role},
};

use super::{Drawer, Rail};
/// The body's Waiting head (`.eliv-rail-split-head`): a toned square, its word, and an accent count.
pub(super) fn waiting_head(
    label: &'static str,
    tone: Tone,
    count: usize,
    cx: &mut Context<Rail>,
) -> impl IntoElement + use<> {
    div().w_full().pb(px(size::SPACE_1)).child(
        div()
            .id("rail-waiting")
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(size::SPACE_2))
            .px(px(size::SPACE_2))
            .py(px(size::SPACE_1))
            .rounded(px(size::RADIUS_SM))
            .cursor_pointer()
            .type_role(role::CAPTION)
            .text_color(palette::INK_2.hsla())
            .hover(|style| {
                style
                    .bg(palette::HOVER.hsla())
                    .text_color(palette::INK.hsla())
            })
            .on_click(cx.listener(|rail, _, _, cx| rail.toggle_waiting(cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(size::SPACE_2))
                    .child(status_dot(tone))
                    .child(label),
            )
            .child(badge(count.to_string(), BadgeTone::Accent)),
    )
}

/// A dock drawer's head (`.eliv-rail-drawer-toggle`): chevron, Working's info square, the word and a count.
pub(super) fn drawer_head(
    drawer: Drawer,
    count: usize,
    open: bool,
    cx: &mut Context<Rail>,
) -> impl IntoElement + use<> {
    let label = match drawer {
        Drawer::Working => "Working",
        Drawer::Settled => "Settled",
    };
    div()
        .id(label)
        .group("rail-drawer-head")
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(size::SPACE_2))
        .p(px(size::SPACE_2))
        .bg(palette::GROUND.hsla())
        .cursor_pointer()
        .type_role(role::LABEL_SM)
        .text_color(palette::INK_2.hsla())
        .hover(|style| {
            style
                .bg(palette::HOVER.hsla())
                .text_color(palette::INK.hsla())
        })
        .on_click(cx.listener(move |rail, _, _, cx| rail.toggle(drawer, cx)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(size::SPACE_2))
                .child(
                    icon(
                        if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        palette::INK_2.hsla(),
                    )
                    .group_hover("rail-drawer-head", |s| s.text_color(palette::INK.hsla())),
                )
                .when(drawer == Drawer::Working, |label| {
                    label.child(status_dot(Tone::Info))
                })
                .child(label),
        )
        .child(badge(count.to_string(), BadgeTone::Neutral))
}
