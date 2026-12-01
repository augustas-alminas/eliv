//! Veil: Visual Elements & Interaction Layer.
//!
//! The layer screens take their looks from: tokens, type roles and components. Screens never style with raw GPUI
//! colours or pixel values, and Veil never depends on an `eliv-*` crate.

pub mod assets;
pub mod components;
pub mod fonts;
pub mod scrollbar;

pub use assets::{Icon, icon};

/// Token constants generated from `web/packages/veil-tokens/src/tokens.css` by `build.rs`.
pub mod tokens {
    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));
}

/// The dark theme's colours, the only theme the spike draws.
pub use tokens::dark as palette;

use gpui::{FontWeight, Styled, px};

/// An sRGB colour with straight alpha, as `tokens.css` writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba8 {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn hsla(self) -> gpui::Hsla {
        gpui::Rgba {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: self.a,
        }
        .into()
    }
}

impl From<Rgba8> for gpui::Hsla {
    fn from(c: Rgba8) -> Self {
        c.hsla()
    }
}

/// Which of the system's two faces a type role uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Ui,
    Mono,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Ui => fonts::SANS,
            Family::Mono => fonts::MONO,
        }
    }
}

/// A type role from `tokens.css`: `--vl-type-*`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeSpec {
    pub weight: f32,
    pub size: f32,
    pub line: f32,
    pub family: Family,
}

/// Veil's styling vocabulary on any GPUI element.
pub trait VeilStyled: Styled + Sized {
    /// Sets family, size, line height and weight from a type role, e.g. `tokens::role::LABEL_SM`. Named apart from
    /// GPUI's own `.role()`, which is the accessibility role.
    fn type_role(self, spec: TypeSpec) -> Self {
        self.font_family(spec.family.name())
            .text_size(px(spec.size))
            .line_height(px(spec.line))
            .font_weight(FontWeight(spec.weight))
    }
}

impl<T: Styled> VeilStyled for T {}
