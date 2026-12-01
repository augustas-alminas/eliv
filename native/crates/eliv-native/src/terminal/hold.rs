//! WORKAROUND(Windows ConPTY / conhost.exe), ported from the web's `core/sync-output.ts`: ConPTY breaks DEC 2026
//! atomicity on redraws. It sends `ESC[2J`/`ESC[3J` and blank sweeps at once and the painted characters 16–25 ms
//! later, so a frame drawn in between shows an empty screen and a collapsed scrollback. A chunk whose last clear has
//! nothing printable after it is held, up to 60 ms, until printable bytes arrive. A genuinely empty `cls` costs at
//! most those 60 ms. Remove once Windows ships a ConPTY that keeps DEC 2026 frames whole (docs/providers.md §4.4).
//!
//! Real DEC 2026 frames need nothing here: `alacritty_terminal`'s parser holds `BSU`..`ESU` itself.

use std::time::{Duration, Instant};

pub const HOLD: Duration = Duration::from_millis(60);
/// A hold never grows past this; then it lets go.
const MAX_HELD: usize = 256 * 1024;
const ESC: u8 = 0x1b;

/// What to do with a chunk.
#[derive(Debug, PartialEq)]
pub enum Pass<'a> {
    /// Parse it now; nothing was held.
    Now(&'a [u8]),
    /// Held, with what came before; nothing to parse yet.
    Held,
    /// Parse what was held and this chunk, in order.
    Flush(Vec<u8>),
}

#[derive(Default)]
pub struct ClearHold {
    held: Vec<u8>,
    until: Option<Instant>,
}

impl ClearHold {
    pub fn push<'a>(&mut self, chunk: &'a [u8], now: Instant) -> Pass<'a> {
        let waits = match last_clear_end(chunk) {
            Some(end) => !has_visible(&chunk[end..]),
            None => self.until.is_some() && !has_visible(chunk),
        };
        if !waits && self.held.is_empty() {
            return Pass::Now(chunk);
        }
        self.held.extend_from_slice(chunk);
        if !waits || self.held.len() >= MAX_HELD {
            return Pass::Flush(self.take());
        }
        self.until.get_or_insert(now + HOLD);
        Pass::Held
    }

    /// When the hold gives up waiting for the repaint.
    pub fn deadline(&self) -> Option<Instant> {
        self.until
    }

    /// Ends the hold and hands back what it held.
    pub fn take(&mut self) -> Vec<u8> {
        self.until = None;
        std::mem::take(&mut self.held)
    }
}

/// The offset just past the last `ESC [ 2 J` (erase display) or `ESC [ 3 J` (erase scrollback).
fn last_clear_end(chunk: &[u8]) -> Option<usize> {
    chunk
        .windows(4)
        .rposition(|w| w[0] == ESC && w[1] == b'[' && matches!(w[2], b'2' | b'3') && w[3] == b'J')
        .map(|at| at + 4)
}

/// Whether any printable, non-space byte appears outside escape sequences.
fn has_visible(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            ESC => i = skip_escape(bytes, i),
            b if b > 0x20 && b != 0x7f => return true,
            _ => i += 1,
        }
    }
    false
}

/// The offset past the escape sequence at `start`: CSI up to its final byte, OSC up to BEL or ST, else two bytes.
fn skip_escape(bytes: &[u8], start: usize) -> usize {
    match bytes.get(start + 1) {
        Some(b'[') => bytes[start + 2..]
            .iter()
            .position(|b| (0x40..=0x7e).contains(b))
            .map_or(bytes.len(), |at| start + 2 + at + 1),
        Some(b']') => {
            let body = &bytes[start + 2..];
            (0..body.len())
                .find_map(|at| match body[at] {
                    0x07 => Some(at + 1),
                    ESC if body.get(at + 1) == Some(&b'\\') => Some(at + 2),
                    _ => None,
                })
                .map_or(bytes.len(), |end| start + 2 + end)
        }
        Some(_) => start + 2,
        None => bytes.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_output_passes() {
        let mut hold = ClearHold::default();
        assert_eq!(hold.push(b"hello", Instant::now()), Pass::Now(b"hello"));
        assert_eq!(hold.deadline(), None);
    }

    #[test]
    fn a_clear_with_its_repaint_passes() {
        let mut hold = ClearHold::default();
        let chunk = b"\x1b[2J\x1b[H$ prompt";
        assert_eq!(hold.push(chunk, Instant::now()), Pass::Now(chunk));
    }

    #[test]
    fn a_bare_clear_waits_for_its_repaint() {
        let mut hold = ClearHold::default();
        let now = Instant::now();
        assert_eq!(hold.push(b"\x1b[?2026h\x1b[2J\x1b[?2026l", now), Pass::Held);
        assert_eq!(hold.push(b"\x1b[K\r\n", now), Pass::Held, "a blank sweep");
        assert_eq!(hold.deadline(), Some(now + HOLD));
        assert_eq!(
            hold.push(b"\x1b[31mok", now),
            Pass::Flush(b"\x1b[?2026h\x1b[2J\x1b[?2026l\x1b[K\r\n\x1b[31mok".to_vec())
        );
        assert_eq!(hold.deadline(), None);
    }

    #[test]
    fn a_hold_lets_go_on_its_deadline() {
        let mut hold = ClearHold::default();
        assert_eq!(hold.push(b"\x1b[3J", Instant::now()), Pass::Held);
        assert_eq!(hold.take(), b"\x1b[3J");
        assert_eq!(hold.deadline(), None);
    }

    #[test]
    fn escape_sequences_are_not_content() {
        assert!(!has_visible(b"\x1b]0;title\x07\x1b[1;1H \r\n"));
        assert!(!has_visible(b"\x1b]0;title\x1b\\"));
        assert!(has_visible("\x1b[0m│".as_bytes()));
    }
}
