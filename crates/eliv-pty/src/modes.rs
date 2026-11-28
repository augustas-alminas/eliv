//! Terminal state that outlives the bytes that set it.
//!
//! The scrollback ring keeps only the newest output. A full-screen program switches to the alternate screen
//! and turns on mouse reporting once, at startup; after it has written more than the ring holds, those
//! sequences are gone and a replay would leave the client in the normal screen under a program that still
//! believes it owns the whole terminal. [`ModeTracker`] reads every byte the ring drops and remembers what a
//! replay has to restore first: the modes still in force and the head of a sequence cut at the drop point.

/// Longest control-sequence head carried across the drop point; longer ones are not real mode sequences.
const MAX_CSI_HEAD: usize = 64;

/// DEC private modes restored on replay, with the value a freshly reset terminal starts from.
const TRACKED: [(u16, bool); 13] = [
    (1, false),    // application cursor keys
    (7, true),     // autowrap
    (25, true),    // cursor visible
    (9, false),    // X10 mouse
    (1000, false), // mouse press/release
    (1002, false), // mouse drag
    (1003, false), // mouse motion
    (1004, false), // focus reports
    (1005, false), // UTF-8 mouse encoding
    (1006, false), // SGR mouse encoding
    (1015, false), // urxvt mouse encoding
    (1016, false), // SGR pixel mouse encoding
    (2004, false), // bracketed paste
];
/// A terminal has one mouse protocol and one mouse encoding: setting a member replaces the others.
const MOUSE_PROTOCOLS: [u16; 4] = [9, 1000, 1002, 1003];
const MOUSE_ENCODINGS: [u16; 4] = [1005, 1006, 1015, 1016];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    /// After ESC.
    Escape,
    /// After ESC and one or more intermediates (`ESC ( B`).
    EscapeIntermediate,
    /// Inside `ESC [ …`, before the final byte.
    Csi,
    /// Inside an OSC / DCS / APC / PM / SOS string; the payload is skipped.
    String,
    /// Inside such a string, after an ESC that may begin its terminator.
    StringEscape,
}

#[derive(Debug)]
pub struct ModeTracker {
    state: State,
    /// Bytes of the sequence in progress: the whole head of a CSI, or only the introducer of a string.
    head: Vec<u8>,
    /// A CSI longer than [`MAX_CSI_HEAD`]: skipped to its final byte, never interpreted.
    oversized: bool,
    values: [bool; TRACKED.len()],
    alternate_screen: bool,
    application_keypad: bool,
    /// The last bytes seen in the ground state, to carry a UTF-8 character cut at the drop point.
    tail: [u8; 3],
    tail_len: usize,
    fed: bool,
}

impl Default for ModeTracker {
    fn default() -> Self {
        Self {
            state: State::Ground,
            head: Vec::new(),
            oversized: false,
            values: TRACKED.map(|(_, default)| default),
            alternate_screen: false,
            application_keypad: false,
            tail: [0; 3],
            tail_len: 0,
            fed: false,
        }
    }
}

impl ModeTracker {
    /// True once any output has been dropped, i.e. a replay no longer starts at the program's first byte.
    pub fn has_dropped_output(&self) -> bool {
        self.fed
    }

    /// Consumes bytes in the order the program wrote them.
    pub fn feed(&mut self, mut data: &[u8]) {
        if data.is_empty() {
            return;
        }
        self.fed = true;
        while !data.is_empty() {
            if self.state == State::Ground {
                // Plain output is the common case: skip straight to the next escape.
                let Some(at) = data.iter().position(|&b| b == 0x1b) else {
                    self.note_ground(data);
                    return;
                };
                let rest = &data[at + 1..];
                // So is a control sequence that lies whole inside this chunk (nearly all are colour changes).
                if let Some(len) = self.take_whole_csi(rest) {
                    self.tail_len = 0;
                    data = &rest[len..];
                } else {
                    self.begin_escape();
                    data = rest;
                }
                continue;
            }
            self.step(data[0]);
            data = &data[1..];
        }
    }

    /// What a client must receive before the retained output: the modes in force, then the head of the
    /// sequence (or UTF-8 character) that the drop point cut in two.
    pub fn restore_prefix(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.alternate_screen {
            out.extend_from_slice(b"\x1b[?1049h");
        }
        for ((mode, default), value) in TRACKED.iter().zip(self.values) {
            if value != *default {
                out.extend_from_slice(format!("\x1b[?{mode}{}", if value { 'h' } else { 'l' }).as_bytes());
            }
        }
        if self.application_keypad {
            out.extend_from_slice(b"\x1b=");
        }
        match self.state {
            State::Ground => out.extend_from_slice(self.cut_utf8_head()),
            // The retained output continues this string up to its terminator.
            State::StringEscape => out.extend_from_slice(&[&self.head[..], &[0x1b]].concat()),
            // An oversized CSI is opened again so its remainder is still swallowed, not printed.
            State::Csi if self.oversized => out.extend_from_slice(b"\x1b["),
            _ => out.extend_from_slice(&self.head),
        }
        out
    }

    /// Handles `[ … final` when all of it is in `after_esc`, returning its length; anything else (cut short,
    /// oversized, or with a control character inside) is left to the byte-by-byte path.
    fn take_whole_csi(&mut self, after_esc: &[u8]) -> Option<usize> {
        if after_esc.first() != Some(&b'[') {
            return None;
        }
        let window = &after_esc[1..after_esc.len().min(MAX_CSI_HEAD)];
        let body_len = window.iter().position(|b| !(0x20..=0x3f).contains(b))?;
        let final_byte = window[body_len];
        if !(0x40..=0x7e).contains(&final_byte) {
            return None;
        }
        self.apply_csi(&window[..body_len], final_byte);
        Some(body_len + 2)
    }

    fn note_ground(&mut self, plain: &[u8]) {
        if plain.len() >= 3 {
            self.tail.copy_from_slice(&plain[plain.len() - 3..]);
            self.tail_len = 3;
            return;
        }
        for &byte in plain {
            if self.tail_len == 3 {
                self.tail.copy_within(1.., 0);
                self.tail_len = 2;
            }
            self.tail[self.tail_len] = byte;
            self.tail_len += 1;
        }
    }

    /// The leading bytes of a multi-byte character whose continuation bytes are still retained.
    fn cut_utf8_head(&self) -> &[u8] {
        let tail = &self.tail[..self.tail_len];
        for start in (0..tail.len()).rev() {
            let byte = tail[start];
            if byte & 0xc0 == 0x80 {
                continue;
            }
            let needed = match byte {
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf7 => 4,
                _ => return &[],
            };
            return if tail.len() - start < needed { &tail[start..] } else { &[] };
        }
        &[]
    }

    fn begin_escape(&mut self) {
        self.state = State::Escape;
        self.head.clear();
        self.head.push(0x1b);
        self.oversized = false;
        self.tail_len = 0;
    }

    fn enter_ground(&mut self) {
        self.state = State::Ground;
        self.head.clear();
        self.oversized = false;
        self.tail_len = 0;
    }

    fn step(&mut self, byte: u8) {
        match self.state {
            State::Ground => {}
            State::Escape => self.step_escape(byte),
            State::EscapeIntermediate => match byte {
                0x1b => self.begin_escape(),
                0x20..=0x2f => self.head.push(byte),
                0x00..=0x1f if byte != 0x18 && byte != 0x1a => {}
                _ => self.enter_ground(),
            },
            State::Csi => self.step_csi(byte),
            State::String => match byte {
                0x1b => self.state = State::StringEscape,
                // BEL ends an OSC; CAN and SUB abort any string.
                0x07 | 0x18 | 0x1a => self.enter_ground(),
                _ => {}
            },
            State::StringEscape => {
                if byte == b'\\' {
                    self.enter_ground();
                } else {
                    // Not a terminator: the string is abandoned and this ESC starts a new sequence.
                    self.begin_escape();
                    self.step_escape(byte);
                }
            }
        }
    }

    fn step_escape(&mut self, byte: u8) {
        match byte {
            0x1b => self.begin_escape(),
            b'[' => {
                self.head.push(byte);
                self.state = State::Csi;
            }
            b']' | b'P' | b'_' | b'^' | b'X' => {
                self.head.push(byte);
                self.state = State::String;
            }
            0x20..=0x2f => {
                self.head.push(byte);
                self.state = State::EscapeIntermediate;
            }
            // Control characters are executed in place and do not end the sequence; CAN and SUB abort it.
            0x00..=0x1f if byte != 0x18 && byte != 0x1a => {}
            b'c' => {
                // RIS: full reset.
                *self = Self { fed: true, ..Self::default() };
            }
            b'=' => {
                self.application_keypad = true;
                self.enter_ground();
            }
            b'>' => {
                self.application_keypad = false;
                self.enter_ground();
            }
            _ => self.enter_ground(),
        }
    }

    fn step_csi(&mut self, byte: u8) {
        match byte {
            0x1b => self.begin_escape(),
            0x18 | 0x1a => self.enter_ground(),
            0x00..=0x1f => {}
            0x20..=0x3f => {
                if self.head.len() < MAX_CSI_HEAD {
                    self.head.push(byte);
                } else {
                    self.oversized = true;
                }
            }
            _ => {
                if !self.oversized {
                    let head = std::mem::take(&mut self.head);
                    self.apply_csi(&head[2..], byte);
                    self.head = head;
                }
                self.enter_ground();
            }
        }
    }

    /// `body` is the parameter and intermediate bytes between `ESC [` and `final_byte`.
    fn apply_csi(&mut self, body: &[u8], final_byte: u8) {
        if body == b"!" && final_byte == b'p' {
            // DECSTR soft reset: cursor keys, keypad and cursor visibility return to their defaults.
            self.set_mode(1, false);
            self.set_mode(25, true);
            self.application_keypad = false;
            return;
        }
        let Some(params) = body.strip_prefix(b"?") else {
            return;
        };
        let enable = match final_byte {
            b'h' => true,
            b'l' => false,
            _ => return,
        };
        for param in params.split(|&b| b == b';') {
            if let Some(mode) = std::str::from_utf8(param).ok().and_then(|p| p.parse().ok()) {
                self.set_mode(mode, enable);
            }
        }
    }

    fn set_mode(&mut self, mode: u16, enable: bool) {
        if matches!(mode, 47 | 1047 | 1049) {
            self.alternate_screen = enable;
            return;
        }
        for group in [MOUSE_PROTOCOLS, MOUSE_ENCODINGS] {
            if group.contains(&mode) {
                for member in group {
                    self.store(member, false);
                }
            }
        }
        self.store(mode, enable);
    }

    fn store(&mut self, mode: u16, value: bool) {
        if let Some(index) = TRACKED.iter().position(|(tracked, _)| *tracked == mode) {
            self.values[index] = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix_after(chunks: &[&[u8]]) -> Vec<u8> {
        let mut tracker = ModeTracker::default();
        for chunk in chunks {
            tracker.feed(chunk);
        }
        tracker.restore_prefix()
    }

    #[test]
    fn restores_nothing_when_only_plain_output_was_dropped() {
        assert_eq!(prefix_after(&[b"hello\r\nworld \x1b[31mred\x1b[0m\r\n"]), b"");
    }

    #[test]
    fn restores_the_alternate_screen_and_mouse_modes_a_program_set_at_startup() {
        let startup = b"\x1b[?1049h\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?25l painted frame";
        assert_eq!(
            prefix_after(&[startup]),
            b"\x1b[?1049h\x1b[?25l\x1b[?1002h\x1b[?1006h\x1b[?2004h".to_vec(),
        );
    }

    #[test]
    fn follows_later_changes_and_resets() {
        assert_eq!(prefix_after(&[b"\x1b[?1049h\x1b[?1003h", b"work", b"\x1b[?1003l\x1b[?1049l"]), b"");
        assert_eq!(prefix_after(&[b"\x1b[?1;2004h\x1b="]), b"\x1b[?1h\x1b[?2004h\x1b=".to_vec());
        assert_eq!(prefix_after(&[b"\x1b[?1049h\x1b[?1000h\x1bc"]), b"");
        assert_eq!(prefix_after(&[b"\x1b[?1h\x1b[?25l\x1b[!p"]), b"");
        assert_eq!(prefix_after(&[b"\x1b[?7l"]), b"\x1b[?7l".to_vec());
    }

    #[test]
    fn reads_a_sequence_split_across_chunks() {
        assert_eq!(prefix_after(&[b"\x1b", b"[?10", b"49", b"h"]), b"\x1b[?1049h".to_vec());
    }

    #[test]
    fn carries_the_head_of_a_sequence_cut_at_the_drop_point() {
        // The ring still holds `8;5;196mtext`: without the head it would print as literal characters.
        assert_eq!(prefix_after(&[b"line\r\n\x1b[3"]), b"\x1b[3".to_vec());
        assert_eq!(prefix_after(&[b"\x1b[?1049h frame \x1b[?2"]), b"\x1b[?1049h\x1b[?2".to_vec());
        assert_eq!(prefix_after(&[b"text\x1b"]), b"\x1b".to_vec());
    }

    #[test]
    fn reopens_a_cut_string_by_its_introducer_only() {
        assert_eq!(prefix_after(&[b"\x1b]8;;https://example.com/a-long-link"]), b"\x1b]".to_vec());
        assert_eq!(prefix_after(&[b"\x1b]0;title\x1b"]), b"\x1b]\x1b".to_vec());
        assert_eq!(prefix_after(&[b"\x1b]0;title\x07after"]), b"");
        assert_eq!(prefix_after(&[b"\x1b]0;title\x1b\\after"]), b"");
        // An ESC that is not a terminator ends the string and starts a new sequence, as in the terminal.
        assert_eq!(prefix_after(&[b"\x1b]0;\x1b[?1049h\x07"]), b"\x1b[?1049h".to_vec());
    }

    #[test]
    fn carries_a_utf8_character_cut_at_the_drop_point() {
        let check = "✅".as_bytes();
        assert_eq!(prefix_after(&[b"ok ", &check[..1]]), check[..1].to_vec());
        assert_eq!(prefix_after(&[b"ok ", &check[..2]]), check[..2].to_vec());
        assert_eq!(prefix_after(&[b"ok ", check]), b"");
        assert_eq!(prefix_after(&[b"ok ", &check[..1], &check[1..2]]), check[..2].to_vec());
    }

    #[test]
    fn skips_an_oversized_control_sequence_without_interpreting_it() {
        let mut long = b"\x1b[?".to_vec();
        long.extend(std::iter::repeat_n(b'1', 200));
        assert_eq!(prefix_after(&[&long]), b"\x1b[".to_vec());
        long.push(b'h');
        assert_eq!(prefix_after(&[&long]), b"");
    }

    #[test]
    fn reports_whether_output_was_dropped() {
        let mut tracker = ModeTracker::default();
        assert!(!tracker.has_dropped_output());
        tracker.feed(b"");
        assert!(!tracker.has_dropped_output());
        tracker.feed(b"x");
        assert!(tracker.has_dropped_output());
    }
}
