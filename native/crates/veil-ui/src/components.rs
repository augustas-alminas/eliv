//! Veil's first components: the small marks a dense list is made of. Each matches its web `veil-ui` counterpart's
//! sizes and colours, taken only from tokens.

use crate::{VeilStyled, palette, tokens};
use gpui::{
    Div, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px,
};

/// The system's tones for status and emphasis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Ok,
    Warn,
    Fail,
    Info,
}

impl Tone {
    /// A tone's mark: dots, rules, progress fills.
    pub fn dot(self) -> crate::Rgba8 {
        match self {
            Tone::Neutral => palette::NEUTRAL_DOT,
            Tone::Accent => palette::ACCENT_EDGE,
            Tone::Ok => palette::OK_DOT,
            Tone::Warn => palette::WARN_DOT,
            Tone::Fail => palette::FAIL_DOT,
            Tone::Info => palette::INFO_DOT,
        }
    }

    /// A tone's soft ground, for chips and badges.
    pub fn soft(self) -> crate::Rgba8 {
        match self {
            Tone::Neutral => palette::SURFACE,
            Tone::Accent => palette::ACCENT_SOFT,
            Tone::Ok => palette::OK_BG,
            Tone::Warn => palette::WARN_BG,
            Tone::Fail => palette::FAIL_BG,
            Tone::Info => palette::INFO_BG,
        }
    }

    /// A tone's text on its soft ground.
    pub fn ink(self) -> crate::Rgba8 {
        match self {
            Tone::Neutral => palette::INK_3,
            Tone::Accent => palette::ACCENT_INK,
            Tone::Ok => palette::OK_INK,
            Tone::Warn => palette::WARN_INK,
            Tone::Fail => palette::FAIL_INK,
            Tone::Info => palette::INFO_INK,
        }
    }

    /// A tone's edge for chips: its mark at reduced strength (the web mixes 35–45% into transparent).
    pub fn edge(self) -> gpui::Hsla {
        match self {
            Tone::Neutral => palette::LINE.hsla(),
            Tone::Accent => self.dot().hsla().opacity(0.45),
            _ => self.dot().hsla().opacity(0.35),
        }
    }
}

/// A square status mark, `--vl-dot` wide.
pub fn status_dot(tone: Tone) -> Div {
    div()
        .flex_shrink_0()
        .size(px(tokens::px::DOT))
        .rounded(px(tokens::px::RADIUS_XS))
        .bg(tone.dot().hsla())
}

/// A two- or three-letter monogram in a small framed chip (a project's mark in a list row).
pub fn monogram(text: impl Into<SharedString>, tone: Tone) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .w(px(20.))
        .h(px(16.))
        .border(px(tokens::px::LINE_WIDTH))
        .border_color(tone.edge())
        .rounded(px(tokens::px::RADIUS_XS))
        .bg(tone.soft().hsla())
        .type_role(tokens::role::MONO_SM)
        .text_size(px(9.))
        .font_weight(gpui::FontWeight(tokens::weight::MONO_STRONG))
        .text_color(tone.ink().hsla())
        .child(text.into())
}

/// A badge's tones (`veil-ui` Badge).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Fail,
}

/// A count beside a place, square (`veil-ui` Badge): `--vl-tag-h` tall, at least as wide.
pub fn badge(value: impl Into<SharedString>, tone: BadgeTone) -> Div {
    let (ground, ink) = match tone {
        BadgeTone::Neutral => (palette::NEUTRAL_BG, palette::NEUTRAL_INK),
        BadgeTone::Accent => (palette::ACCENT_FILL, palette::ON_ACCENT),
        BadgeTone::Fail => (palette::DANGER_FILL, palette::ON_DANGER),
    };
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(tokens::px::TAG_H))
        .h(px(tokens::px::TAG_H))
        .px(px(tokens::px::SPACE_1))
        .rounded(px(tokens::px::RADIUS_SM))
        .bg(ground.hsla())
        .text_color(ink.hsla())
        .font_family(crate::fonts::SANS)
        .text_size(px(tokens::px::TEXT_XS))
        .line_height(px(tokens::px::TEXT_XS))
        .font_weight(gpui::FontWeight(tokens::weight::UI))
        .child(value.into())
}

/// A button's weight (`veil-ui` Button `variant`). The default is the raised secondary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Secondary,
    Primary,
    Ghost,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonSize {
    #[default]
    Md,
    Sm,
}

/// A square button with an optional leading icon (`veil-ui` Button). The caller adds `.on_click(..)`.
pub fn button(
    id: impl Into<gpui::ElementId>,
    label: Option<SharedString>,
    leading: Option<crate::Icon>,
    variant: ButtonVariant,
    size: ButtonSize,
) -> gpui::Stateful<Div> {
    use gpui::InteractiveElement;
    let (height, pad, gap, text) = match size {
        ButtonSize::Md => (
            tokens::px::CONTROL_H,
            tokens::px::SPACE_3,
            tokens::px::SPACE_2,
            tokens::px::TEXT_MD,
        ),
        ButtonSize::Sm => (
            tokens::px::CONTROL_H_SM,
            tokens::px::SPACE_2,
            tokens::px::SPACE_1,
            tokens::px::TEXT_SM,
        ),
    };
    let (ground, ink, edge) = match variant {
        ButtonVariant::Secondary => (
            Some(palette::SURFACE),
            palette::INK,
            Some(palette::LINE_RAISED),
        ),
        ButtonVariant::Primary => (Some(palette::ACCENT_FILL), palette::ON_ACCENT, None),
        ButtonVariant::Ghost => (None, palette::INK_2, None),
        ButtonVariant::Danger => (Some(palette::FAIL_BG), palette::FAIL_INK, None),
    };
    let icon_only = label.is_none();
    div()
        .id(id)
        .group("veil-button")
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(gap))
        .h(px(height))
        .when(icon_only, |b| b.w(px(height)))
        .when(!icon_only, |b| b.px(px(pad)))
        .rounded(px(tokens::px::RADIUS))
        .border(px(tokens::px::LINE_WIDTH))
        .border_color(edge.map_or(gpui::transparent_black(), |e| e.hsla()))
        .when_some(ground, |b, g| b.bg(g.hsla()))
        .text_color(ink.hsla())
        .font_family(crate::fonts::SANS)
        .text_size(px(text))
        .line_height(px(text))
        .font_weight(gpui::FontWeight(tokens::weight::UI))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |style| match variant {
            ButtonVariant::Ghost => style
                .bg(palette::HOVER.hsla())
                .text_color(palette::INK.hsla()),
            ButtonVariant::Primary => style.bg(palette::ACCENT_FILL_HOVER.hsla()),
            ButtonVariant::Danger => style.border_color(palette::FAIL_DOT.hsla()),
            ButtonVariant::Secondary => style.border_color(palette::LINE_STRONG.hsla()),
        })
        .when_some(leading, |b, i| {
            b.child(
                crate::icon(i, ink.hsla()).group_hover("veil-button", move |s| match variant {
                    ButtonVariant::Ghost => s.text_color(palette::INK.hsla()),
                    _ => s,
                }),
            )
        })
        .when_some(label, |b, l| b.child(l))
}

/// A state: a square and a word, never a colour alone (`veil-ui` Status).
pub fn status(tone: Tone, label: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(tokens::px::SPACE_2))
        .h(px(tokens::px::CHIP_H))
        .whitespace_nowrap()
        .type_role(tokens::role::BODY_SM)
        .text_color(palette::INK.hsla())
        .child(status_dot(tone))
        .child(label.into())
}

/// Lines added and removed: `+N -N` in the mono face, green and red.
pub fn diff_counts(insertions: u32, deletions: u32) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(tokens::px::SPACE_1))
        .type_role(tokens::role::MONO_SM)
        .child(
            div()
                .text_color(palette::OK_INK.hsla())
                .child(format!("+{insertions}")),
        )
        .child(
            div()
                .text_color(palette::FAIL_INK.hsla())
                .child(format!("-{deletions}")),
        )
}
