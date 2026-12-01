//! Paints a terminal from one locked frame of its model: cell backgrounds, text in style runs, the cursor, and an IME
//! composition inline at the cursor. The lock is held only to copy the frame out; shaping and painting run after.
//!
//! Text is shaped a run at a time (cells of one style, blanks inside a run included). A run whose shaped width isn't
//! its cells' width (a fallback font, an emoji) is laid out a cell at a time instead, so columns never drift.

use std::{cell::Cell, rc::Rc, sync::Arc};

use alacritty_terminal::vte::ansi::CursorShape;
use futures::channel::mpsc::UnboundedSender;
use gpui::{
    App, BorderStyle, Bounds, ElementId, ElementInputHandler, Entity, FocusHandle, Font, FontStyle,
    FontWeight, GlobalElementId, InspectorElementId, LayoutId, PaintQuad, Pixels, Point,
    ShapedLine, SharedString, Size, StrikethroughStyle, Style, TextAlign, TextRun, UnderlineStyle,
    Window, fill, font, outline, point, px, relative, size,
};

use super::{
    TerminalView,
    colors::Palette,
    model::{GridSize, Model},
    pty::Outbound,
    snapshot::{RunStyle, Snapshot},
};
use crate::theme::terminal_colour;

/// The terminal's face, from the daemon's `[terminal]` config.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalFont {
    pub family: SharedString,
    pub size: f32,
    pub line_height: f32,
}

/// Where the last frame put the grid, for the view's wheel and IME handling.
#[derive(Clone, Copy, Debug, Default)]
pub struct Geometry {
    pub origin: Point<Pixels>,
    pub cell: Size<Pixels>,
    pub grid: Option<GridSize>,
    /// The cursor cell's top-left corner.
    pub cursor: Point<Pixels>,
}

pub struct TerminalElement {
    pub view: Entity<TerminalView>,
    pub model: Arc<Model>,
    pub focus: FocusHandle,
    pub font: TerminalFont,
    pub palette: Palette,
    pub geometry: Rc<Cell<Geometry>>,
    pub outbound: UnboundedSender<Outbound>,
    pub marked: Option<SharedString>,
}

pub struct Frame {
    quads: Vec<PaintQuad>,
    lines: Vec<(Point<Pixels>, ShapedLine)>,
    row_height: Pixels,
}

impl gpui::Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> Frame {
        let font_size = px(self.font.size);
        let cell = self.cell_size(font_size, window);
        let grid = GridSize {
            cols: ((bounds.size.width / cell.width).floor() as u16).max(2),
            rows: ((bounds.size.height / cell.height).floor() as u16).max(1),
        };
        let mut geometry = self.geometry.get();
        if geometry.grid != Some(grid) {
            self.outbound.unbounded_send(Outbound::Resize(grid)).ok();
            let scale = window.scale_factor();
            self.model.set_cell_px(
                (f32::from(cell.width) * scale).round() as u16,
                (f32::from(cell.height) * scale).round() as u16,
            );
        }
        let focused = self.focus.is_focused(window);
        let snapshot = Snapshot::take(&self.model.term.lock(), &self.palette, focused);
        let at = |row: usize, col: usize| {
            point(
                bounds.origin.x + cell.width * col as f32,
                bounds.origin.y + cell.height * row as f32,
            )
        };
        geometry = Geometry {
            origin: bounds.origin,
            cell,
            grid: Some(grid),
            cursor: snapshot
                .cursor
                .map_or(bounds.origin, |(row, col, ..)| at(row, col)),
        };
        self.geometry.set(geometry);

        let scale = window.scale_factor();
        let snap = |p: Pixels| px((f32::from(p) * scale).round() / scale);
        let rect = |row: usize, col: usize, cells: usize| {
            let start = at(row, col);
            let end = at(row + 1, col + cells);
            Bounds::from_corners(
                point(snap(start.x), snap(start.y)),
                point(snap(end.x), snap(end.y)),
            )
        };
        let mut quads = vec![fill(bounds, terminal_colour(snapshot.background))];
        for &(row, col, cells, bg) in &snapshot.backgrounds {
            quads.push(fill(rect(row, col, cells), terminal_colour(bg)));
        }

        let mut lines = Vec::with_capacity(snapshot.runs.len());
        for run in &snapshot.runs {
            let shaped = self.shape(run.text.clone(), run.style, font_size, window);
            let fits =
                (f32::from(shaped.width()) - f32::from(cell.width) * run.cells as f32).abs() < 0.5;
            if fits {
                lines.push((at(run.row, run.col), shaped));
                continue;
            }
            let marks = &snapshot.marks[run.marks.clone()];
            for (ix, &(byte, col)) in marks.iter().enumerate() {
                let end = marks.get(ix + 1).map_or(run.text.len(), |&(next, _)| next);
                let glyph = &run.text[byte..end];
                if !glyph.trim().is_empty() {
                    let shaped = self.shape(glyph.to_string(), run.style, font_size, window);
                    lines.push((at(run.row, col), shaped));
                }
            }
        }

        if let Some(marked) = self.marked.clone().filter(|m| !m.is_empty()) {
            let style = RunStyle {
                fg: self.palette.foreground,
                bold: false,
                italic: false,
                underline: Some((self.palette.foreground, false)),
                strike: false,
            };
            let shaped = self.shape(marked.to_string(), style, font_size, window);
            let origin = geometry.cursor;
            let area = Bounds::new(origin, size(shaped.width(), cell.height));
            quads.push(fill(area, terminal_colour(snapshot.background)));
            lines.push((origin, shaped));
        } else if let Some((row, col, cells, shape)) = snapshot.cursor {
            let cursor = rect(row, col, cells);
            let colour = terminal_colour(self.palette.cursor);
            let bar = px((2. * scale).round().max(1.) / scale);
            match shape {
                CursorShape::Block => {
                    quads.push(fill(cursor, colour));
                    if let Some((glyph, mut style)) = snapshot.under_cursor {
                        style.fg = self.palette.cursor_text;
                        lines.push((at(row, col), self.shape(glyph, style, font_size, window)));
                    }
                }
                CursorShape::Beam => quads.push(fill(
                    Bounds::new(cursor.origin, size(bar, cursor.size.height)),
                    colour,
                )),
                CursorShape::Underline => quads.push(fill(
                    Bounds::new(
                        point(cursor.origin.x, cursor.bottom() - bar),
                        size(cursor.size.width, bar),
                    ),
                    colour,
                )),
                CursorShape::HollowBlock => quads.push(outline(cursor, colour, BorderStyle::Solid)),
                CursorShape::Hidden => {}
            }
        }

        Frame {
            quads,
            lines,
            row_height: cell.height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.handle_input(
            &self.focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for quad in frame.quads.drain(..) {
                window.paint_quad(quad);
            }
            for (origin, line) in &frame.lines {
                line.paint(*origin, frame.row_height, TextAlign::Left, None, window, cx)
                    .ok();
            }
        });
    }
}

impl TerminalElement {
    fn font(&self, bold: bool, italic: bool) -> Font {
        let mut face = font(self.font.family.clone());
        face.weight = if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        face.style = if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        face
    }

    /// A cell is the face's advance wide and its ascent plus descent high (times the configured line height),
    /// rounded up to whole device pixels so rows never blur into each other.
    fn cell_size(&self, font_size: Pixels, window: &Window) -> Size<Pixels> {
        let text = window.text_system();
        let id = text.resolve_font(&self.font(false, false));
        let width = text
            .advance(id, font_size, 'm')
            .map_or(font_size * 0.6, |advance| advance.width);
        let natural = text.ascent(id, font_size) + text.descent(id, font_size).abs();
        let scale = window.scale_factor();
        let height = (f32::from(natural) * self.font.line_height * scale).ceil() / scale;
        size(width, px(height))
    }

    fn shape(
        &self,
        text: String,
        style: RunStyle,
        font_size: Pixels,
        window: &Window,
    ) -> ShapedLine {
        let run = TextRun {
            len: text.len(),
            font: self.font(style.bold, style.italic),
            color: terminal_colour(style.fg),
            background_color: None,
            underline: style.underline.map(|(colour, wavy)| UnderlineStyle {
                thickness: px(1.),
                color: Some(terminal_colour(colour)),
                wavy,
            }),
            strikethrough: style.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: Some(terminal_colour(style.fg)),
            }),
        };
        window
            .text_system()
            .shape_line(text.into(), font_size, &[run], None)
    }
}
