//! One frame copied out of the terminal while its lock is held: backgrounds merged into rectangles, text in runs of
//! one style, and the cursor. Plain data with no GPUI in it, so the lock is held only as long as the copy takes;
//! shaping and painting happen after, in `element.rs`.

use std::ops::Range;

use alacritty_terminal::{
    grid::Dimensions,
    term::cell::{Cell, Flags},
    vte::ansi::{CursorShape, NamedColor, Rgb},
};

use super::{colors::Palette, model::Terminal};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunStyle {
    pub fg: Rgb,
    pub bold: bool,
    pub italic: bool,
    /// The underline's colour, and whether it's curly.
    pub underline: Option<(Rgb, bool)>,
    pub strike: bool,
}

/// Cells of one style on one row, blanks inside included. `marks` index the snapshot's `(byte, column)` starts of
/// its cells, for laying it out a cell at a time when shaping it whole doesn't fit its cells.
#[derive(Debug)]
pub struct Run {
    pub row: usize,
    pub col: usize,
    pub cells: usize,
    pub text: String,
    pub style: RunStyle,
    pub marks: Range<usize>,
    trailing_blanks: usize,
}

/// A rectangle of one background on one row: row, first column, cells, colour.
pub type Background = (usize, usize, usize, Rgb);

/// The cursor: row, column, cells (two on a wide character), shape.
pub type Cursor = (usize, usize, usize, CursorShape);

#[derive(Debug)]
pub struct Snapshot {
    pub background: Rgb,
    pub backgrounds: Vec<Background>,
    pub runs: Vec<Run>,
    pub marks: Vec<(usize, usize)>,
    pub cursor: Option<Cursor>,
    /// The glyph under the cursor, redrawn in the cursor's text colour over a block cursor.
    pub under_cursor: Option<(String, RunStyle)>,
}

impl Snapshot {
    /// Copies the visible screen. An unfocused cursor draws hollow.
    pub fn take(term: &Terminal, palette: &Palette, focused: bool) -> Self {
        let content = term.renderable_content();
        let colors = content.colors;
        let offset = content.display_offset as i32;
        let background = palette.resolve(colors, NamedColor::Background as usize);
        let cursor_point = content.cursor.point;
        let mut snapshot = Snapshot {
            background,
            backgrounds: Vec::new(),
            runs: Vec::new(),
            marks: Vec::new(),
            cursor: None,
            under_cursor: None,
        };
        let mut open: Option<Run> = None;
        for indexed in content.display_iter {
            let cell: &Cell = indexed.cell;
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let row = (indexed.point.line.0 + offset) as usize;
            let col = indexed.point.column.0;
            let cells = if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            };
            let (fg, bg) = palette.cell(colors, cell);
            if bg != background {
                match snapshot.backgrounds.last_mut() {
                    Some(last) if last.0 == row && last.1 + last.2 == col && last.3 == bg => {
                        last.2 += cells
                    }
                    _ => snapshot.backgrounds.push((row, col, cells, bg)),
                }
            }
            let style = RunStyle {
                fg,
                bold: cell.flags.contains(Flags::BOLD),
                italic: cell.flags.contains(Flags::ITALIC),
                underline: cell.flags.intersects(Flags::ALL_UNDERLINES).then(|| {
                    let colour = cell
                        .underline_color()
                        .map_or(fg, |c| palette.color(colors, c));
                    (colour, cell.flags.contains(Flags::UNDERCURL))
                }),
                strike: cell.flags.contains(Flags::STRIKEOUT),
            };
            let blank = matches!(cell.c, ' ' | '\0' | '\t')
                && style.underline.is_none()
                && !style.strike
                && cell.zerowidth().is_none();
            let mut glyph = String::new();
            glyph.push(if blank { ' ' } else { cell.c });
            if let Some(extra) = cell.zerowidth() {
                glyph.extend(extra);
            }
            if indexed.point == cursor_point && !blank {
                snapshot.under_cursor = Some((glyph.clone(), style));
            }
            let continues = open.as_ref().is_some_and(|run| {
                run.row == row && run.col + run.cells == col && (blank || run.style == style)
            });
            if !continues {
                if let Some(run) = open.take() {
                    snapshot.close(run);
                }
                if blank {
                    continue;
                }
                open = Some(Run {
                    row,
                    col,
                    cells: 0,
                    text: String::new(),
                    style,
                    marks: snapshot.marks.len()..snapshot.marks.len(),
                    trailing_blanks: 0,
                });
            }
            let run = open.as_mut().expect("a run is open");
            snapshot.marks.push((run.text.len(), col));
            run.marks.end = snapshot.marks.len();
            run.text.push_str(&glyph);
            run.cells += cells;
            run.trailing_blanks = if blank { run.trailing_blanks + 1 } else { 0 };
        }
        if let Some(run) = open.take() {
            snapshot.close(run);
        }

        let cursor_row = cursor_point.line.0 + offset;
        if (0..term.screen_lines() as i32).contains(&cursor_row) {
            let wide = term.grid()[cursor_point].flags.contains(Flags::WIDE_CHAR);
            let shape = match content.cursor.shape {
                CursorShape::Hidden => CursorShape::Hidden,
                _ if !focused => CursorShape::HollowBlock,
                shape => shape,
            };
            snapshot.cursor = Some((
                cursor_row as usize,
                cursor_point.column.0,
                if wide { 2 } else { 1 },
                shape,
            ));
        }
        snapshot
    }

    /// Ends a run: drops its trailing blanks, and the run itself if nothing is left.
    fn close(&mut self, mut run: Run) {
        if run.trailing_blanks > 0 {
            run.text.truncate(run.text.len() - run.trailing_blanks);
            run.cells -= run.trailing_blanks;
            run.marks.end -= run.trailing_blanks;
        }
        if !run.text.is_empty() {
            self.runs.push(run);
        }
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::{
        terminal::model::{GridSize, Model},
        theme::terminal_palette,
    };

    fn snapshot(bytes: &str, focused: bool) -> Snapshot {
        let model = Model::new();
        let mut term = model.fresh_term(GridSize { cols: 20, rows: 4 });
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut term, bytes.as_bytes());
        Snapshot::take(&term, &terminal_palette(), focused)
    }

    fn texts(snapshot: &Snapshot) -> Vec<(usize, usize, usize, &str)> {
        snapshot
            .runs
            .iter()
            .map(|r| (r.row, r.col, r.cells, r.text.as_str()))
            .collect()
    }

    #[test]
    fn runs_keep_inner_blanks_and_drop_trailing_ones() {
        let snapshot = snapshot("hello world   \x1b[31mred\x1b[0m", true);
        assert_eq!(
            texts(&snapshot),
            vec![(0, 0, 11, "hello world"), (0, 14, 3, "red")]
        );
    }

    #[test]
    fn a_wide_character_takes_two_cells() {
        let snapshot = snapshot("a漢b", true);
        assert_eq!(texts(&snapshot), vec![(0, 0, 4, "a漢b")]);
        let marks: Vec<usize> = snapshot.marks[snapshot.runs[0].marks.clone()]
            .iter()
            .map(|&(_, col)| col)
            .collect();
        assert_eq!(marks, vec![0, 1, 3]);
    }

    #[test]
    fn backgrounds_merge_along_a_row() {
        let snapshot = snapshot("\x1b[44m   \x1b[0m x", true);
        assert_eq!(snapshot.backgrounds.len(), 1);
        assert_eq!(snapshot.backgrounds[0].0..snapshot.backgrounds[0].2, 0..3);
    }

    #[test]
    fn the_cursor_draws_hollow_without_focus() {
        let focused = snapshot("ab", true);
        assert_eq!(focused.cursor, Some((0, 2, 1, CursorShape::Block)));
        let unfocused = snapshot("ab", false);
        assert_eq!(unfocused.cursor, Some((0, 2, 1, CursorShape::HollowBlock)));
        let hidden = snapshot("ab\x1b[?25l", true);
        assert_eq!(hidden.cursor.map(|c| c.3), Some(CursorShape::Hidden));
    }
}
