//! The terminal's state: `alacritty_terminal`'s `Term` behind its `FairMutex`. The socket's task parses into it off
//! the UI thread; the UI locks it only to read a frame at paint. Nothing here touches GPUI.

use std::{
    mem,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    grid::Dimensions,
    sync::FairMutex,
    term::Config,
};

/// Lines kept above the screen, as many as the web terminal keeps.
const SCROLLBACK: usize = 5000;

/// A terminal size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

impl GridSize {
    /// The size a terminal starts at before its first layout or replay.
    pub const INITIAL: Self = Self { cols: 80, rows: 24 };

    pub fn of<T>(term: &Term<T>) -> Self {
        Self {
            cols: term.columns() as u16,
            rows: term.screen_lines() as u16,
        }
    }
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }

    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

/// What the parser asks of the outside world while it runs: answers to the program's queries and clipboard writes.
/// They queue while the lock is held, and the protocol drains them right after parsing (`protocol.rs`).
#[derive(Clone, Default)]
pub struct Listener(Arc<Mutex<Vec<Event>>>);

impl Listener {
    pub fn drain(&self) -> Vec<Event> {
        mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        if matches!(
            event,
            Event::PtyWrite(_)
                | Event::ColorRequest(..)
                | Event::TextAreaSizeRequest(_)
                | Event::ClipboardStore(..)
        ) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event);
        }
    }
}

pub type Terminal = Term<Listener>;

pub struct Model {
    pub term: FairMutex<Terminal>,
    pub listener: Listener,
    /// Set when the screen changed and the UI hasn't been woken for it yet, so a flood wakes the UI once per frame,
    /// not once per chunk.
    dirty: AtomicBool,
    /// The cell size in whole pixels, width then height, for programs that ask (`CSI 14 t`).
    cell_px: AtomicU32,
}

impl Model {
    pub fn new() -> Self {
        let listener = Listener::default();
        Self {
            term: FairMutex::new(fresh_term(GridSize::INITIAL, &listener)),
            listener,
            dirty: AtomicBool::new(false),
            cell_px: AtomicU32::new(0),
        }
    }

    /// A blank terminal of this size, for a replay to start from.
    pub fn fresh_term(&self, size: GridSize) -> Terminal {
        fresh_term(size, &self.listener)
    }

    /// Marks the screen changed. True when the UI has to be woken: it hasn't been since it last drew.
    pub fn mark_dirty(&self) -> bool {
        !self.dirty.swap(true, Ordering::AcqRel)
    }

    /// The UI took the change and will draw it.
    pub fn take_dirty(&self) {
        self.dirty.store(false, Ordering::Release);
    }

    pub fn set_cell_px(&self, width: u16, height: u16) {
        self.cell_px.store(
            u32::from(width) << 16 | u32::from(height),
            Ordering::Relaxed,
        );
    }

    pub fn cell_px(&self) -> (u16, u16) {
        let packed = self.cell_px.load(Ordering::Relaxed);
        ((packed >> 16) as u16, packed as u16)
    }
}

fn fresh_term(size: GridSize, listener: &Listener) -> Terminal {
    let config = Config {
        scrolling_history: SCROLLBACK,
        ..Config::default()
    };
    Term::new(config, &size, listener.clone())
}
