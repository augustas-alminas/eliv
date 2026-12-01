//! A cell's colours: the theme's 16 ANSI colours, the xterm 256-colour cube and greys, the theme's foreground,
//! background and cursor, with the program's own changes (`OSC 4`, `OSC 10`, `OSC 11`) on top. The theme's values
//! live in `theme.rs`.

use alacritty_terminal::{
    term::{
        cell::{Cell, Flags},
        color::Colors,
    },
    vte::ansi::{Color, NamedColor, Rgb},
};

/// How much a dim (`SGR 2`) colour keeps of its normal one, as in Alacritty.
const DIM: f32 = 0.66;
/// The xterm colour cube's levels per channel (indices 16–231).
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// The glyph under a block cursor.
    pub cursor_text: Rgb,
}

impl Palette {
    /// The colour at one of `alacritty_terminal`'s colour indices (`term::color::COUNT`), before the program's
    /// changes.
    pub fn base(&self, index: usize) -> Rgb {
        const BACKGROUND: usize = NamedColor::Background as usize;
        const CURSOR: usize = NamedColor::Cursor as usize;
        const DIM_BLACK: usize = NamedColor::DimBlack as usize;
        const DIM_WHITE: usize = NamedColor::DimWhite as usize;
        const DIM_FOREGROUND: usize = NamedColor::DimForeground as usize;
        match index {
            0..16 => self.ansi[index],
            16..232 => {
                let cube = index - 16;
                Rgb {
                    r: CUBE[cube / 36],
                    g: CUBE[cube / 6 % 6],
                    b: CUBE[cube % 6],
                }
            }
            232..=255 => {
                let level = 8 + 10 * (index - 232) as u8;
                Rgb {
                    r: level,
                    g: level,
                    b: level,
                }
            }
            BACKGROUND => self.background,
            CURSOR => self.cursor,
            DIM_BLACK..=DIM_WHITE => dim(self.ansi[index - DIM_BLACK]),
            DIM_FOREGROUND => dim(self.foreground),
            // Foreground and BrightForeground: bold keeps its colour (see `cell`).
            _ => self.foreground,
        }
    }

    /// The colour at an index as the program set it, else the theme's.
    pub fn resolve(&self, colors: &Colors, index: usize) -> Rgb {
        colors[index].unwrap_or_else(|| self.base(index))
    }

    pub fn color(&self, colors: &Colors, color: Color) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Named(named) => self.resolve(colors, named as usize),
            Color::Indexed(index) => self.resolve(colors, usize::from(index)),
        }
    }

    /// A cell's foreground and background as drawn: dim, inverse and hidden applied. Bold keeps its colour, as the
    /// web terminal does (`drawBoldTextInBrightColors: false`, docs/providers.md §4.7).
    pub fn cell(&self, colors: &Colors, cell: &Cell) -> (Rgb, Rgb) {
        let mut fg = match cell.fg {
            Color::Named(named) if cell.flags.contains(Flags::DIM) => {
                self.resolve(colors, named.to_dim() as usize)
            }
            color if cell.flags.contains(Flags::DIM) => dim(self.color(colors, color)),
            color => self.color(colors, color),
        };
        let mut bg = self.color(colors, cell.bg);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags.contains(Flags::HIDDEN) {
            fg = bg;
        }
        (fg, bg)
    }
}

fn dim(rgb: Rgb) -> Rgb {
    let scale = |channel: u8| (f32::from(channel) * DIM).round() as u8;
    Rgb {
        r: scale(rgb.r),
        g: scale(rgb.g),
        b: scale(rgb.b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        let grey = |v| Rgb { r: v, g: v, b: v };
        Palette {
            ansi: std::array::from_fn(|i| grey(i as u8)),
            foreground: grey(200),
            background: grey(10),
            cursor: grey(150),
            cursor_text: grey(10),
        }
    }

    #[test]
    fn indices_follow_xterm() {
        let palette = palette();
        assert_eq!(palette.base(3), palette.ansi[3]);
        assert_eq!(palette.base(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(palette.base(196), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(
            palette.base(255),
            Rgb {
                r: 238,
                g: 238,
                b: 238
            }
        );
        assert_eq!(
            palette.base(NamedColor::Background as usize),
            palette.background
        );
    }

    #[test]
    fn the_program_overrides_the_theme() {
        let palette = palette();
        let mut colors = Colors::default();
        let set = Rgb { r: 1, g: 2, b: 3 };
        colors[NamedColor::Foreground] = Some(set);
        assert_eq!(
            palette.resolve(&colors, NamedColor::Foreground as usize),
            set
        );
    }

    #[test]
    fn inverse_and_hidden_cells() {
        let palette = palette();
        let colors = Colors::default();
        let mut cell = Cell {
            flags: Flags::INVERSE,
            ..Cell::default()
        };
        assert_eq!(
            palette.cell(&colors, &cell),
            (palette.background, palette.foreground)
        );
        cell.flags = Flags::HIDDEN;
        let (fg, bg) = palette.cell(&colors, &cell);
        assert_eq!(fg, bg);
    }
}
