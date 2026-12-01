//! Veil's assets: its icons, generated from veil-ui's glyph table. An app serves them through its own `AssetSource`
//! by delegating `veil/` paths here.

use std::borrow::Cow;

use gpui::{SharedString, Styled, Svg, px, svg};

use crate::tokens;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// Serves `veil/icons/<name>.svg`.
pub struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(path
            .strip_prefix("veil/icons/")
            .and_then(|file| file.strip_suffix(".svg"))
            .and_then(Icon::by_name)
            .map(|icon| Cow::Borrowed(icon.svg().as_bytes())))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(
            if "veil/icons/".starts_with(path) || path.starts_with("veil/icons") {
                Icon::ALL
                    .iter()
                    .map(|icon| SharedString::from(icon.path()))
                    .collect()
            } else {
                Vec::new()
            },
        )
    }
}

/// An icon at `--vl-icon` in `colour`. GPUI paints an SVG only in its own text colour and never inherits one, so the
/// colour is part of the call: an icon without it would draw nothing. To follow a parent's hover, give the parent a
/// `.group(..)` and the icon a `.group_hover(..)`.
pub fn icon(icon: Icon, colour: impl Into<gpui::Hsla>) -> Svg {
    svg()
        .path(icon.path())
        .text_color(colour)
        .flex_shrink_0()
        .size(px(tokens::px::ICON))
}
