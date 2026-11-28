//! Classification of client → PTY input frames.
//!
//! `xterm.js` answers terminal capability and cursor queries automatically (e.g. a CLI asking for
//! the cursor position or primary device attributes at startup) and sends those answers over the
//! same `/ws/pty/:id` channel as keystrokes. Callers use [`is_terminal_protocol_input`] to tell
//! such machine-generated replies apart from genuine human typing.

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// Returns `true` when `bytes` consists solely of terminal-generated protocol traffic: automatic
/// query replies (CPR, DA1/2/3, DECRPM, DSR, Kitty keyboard flags, XTWINOPS, OSC/DCS/APC string
/// replies), focus in/out reports, or passive SGR mouse wheel/motion reports.
///
/// Anything else — printable text, control keys, cursor/function keys, bracketed paste, mouse
/// clicks, or a sequence cut off mid-frame — returns `false` and counts as human input.
///
/// Known ambiguity: legacy xterm encodes Shift+F3 as `ESC[1;2R`, which is byte-identical to a
/// cursor position report for row 1, column 2, and is therefore classified as protocol traffic.
pub fn is_terminal_protocol_input(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let mut rest = bytes;
    while !rest.is_empty() {
        match protocol_sequence_len(rest) {
            Some(len) => rest = &rest[len..],
            None => return false,
        }
    }
    true
}

/// Length of the protocol reply at the start of `b`, or `None` if `b` does not start with one.
fn protocol_sequence_len(b: &[u8]) -> Option<usize> {
    if b.first() != Some(&ESC) {
        return None;
    }
    match b.get(1)? {
        b'[' => csi_reply_len(b),
        b']' => string_sequence_len(b, true),
        b'P' | b'_' => string_sequence_len(b, false),
        _ => None,
    }
}

/// Parses `ESC [ <prefix?> <params> <intermediates> <final>` and accepts only reply/report forms.
fn csi_reply_len(b: &[u8]) -> Option<usize> {
    let mut i = 2;
    let prefix = match b.get(i) {
        Some(&p @ (b'<' | b'=' | b'>' | b'?')) => {
            i += 1;
            Some(p)
        }
        _ => None,
    };
    let params_start = i;
    while b.get(i).is_some_and(|c| (0x30..=0x3f).contains(c)) {
        i += 1;
    }
    let params = &b[params_start..i];
    let inter_start = i;
    while b.get(i).is_some_and(|c| (0x20..=0x2f).contains(c)) {
        i += 1;
    }
    let intermediates = &b[inter_start..i];
    let final_byte = *b.get(i).filter(|c| (0x40..=0x7e).contains(*c))?;
    let len = i + 1;

    let accepted = match (prefix, intermediates, final_byte) {
        // CPR `ESC[r;cR` / DECXCPR `ESC[?r;c(;p)R`.
        (None | Some(b'?'), b"", b'R') => !params.is_empty(),
        // DA1 `ESC[?…c`, DA2 `ESC[>…c`, DA3 `ESC[=…c`.
        (Some(b'?' | b'>' | b'='), b"", b'c') => true,
        // DECRPM `ESC[?m;v$y` (DEC private) and `ESC[m;v$y` (ANSI).
        (None | Some(b'?'), b"$", b'y') => !params.is_empty(),
        // Kitty keyboard progressive-enhancement flags reply `ESC[?flagsu`.
        (Some(b'?'), b"", b'u') => true,
        // XTWINOPS reports, e.g. text area size `ESC[8;rows;colst`.
        (None, b"", b't') => !params.is_empty(),
        // DSR status / DEC-specific DSR replies `ESC[0n`, `ESC[?…n`.
        (None | Some(b'?'), b"", b'n') => !params.is_empty(),
        // Focus reporting `ESC[I` / `ESC[O`.
        (None, b"", b'I' | b'O') => params.is_empty(),
        // SGR mouse `ESC[<b;x;yM|m`: only wheel (bit 64) and motion (bit 32) reports are passive.
        (Some(b'<'), b"", b'M' | b'm') => sgr_mouse_is_passive(params),
        _ => false,
    };
    accepted.then_some(len)
}

fn sgr_mouse_is_passive(params: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(params) else {
        return false;
    };
    let mut fields = text.split(';');
    let Some(Ok(button)) = fields.next().map(str::parse::<u32>) else {
        return false;
    };
    let coords_valid = fields
        .by_ref()
        .take(2)
        .filter(|f| f.parse::<u32>().is_ok())
        .count()
        == 2;
    coords_valid && fields.next().is_none() && button & (64 | 32) != 0
}

/// Parses an OSC (`ESC ]`), DCS (`ESC P`) or APC (`ESC _`) string through its terminator.
/// OSC may end with BEL or ST (`ESC \`); DCS/APC must end with ST. Unterminated strings are
/// rejected so a lone `Alt+]` / `Alt+P` keystroke still counts as typing.
fn string_sequence_len(b: &[u8], allow_bel: bool) -> Option<usize> {
    let mut i = 2;
    while i < b.len() {
        match b[i] {
            BEL if allow_bel => return (i > 2).then_some(i + 1),
            ESC => return (b.get(i + 1) == Some(&b'\\') && i > 2).then_some(i + 2),
            _ => i += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::is_terminal_protocol_input as proto;

    #[test]
    fn accepts_automatic_query_replies() {
        let replies: &[&[u8]] = &[
            b"\x1b[24;80R",                       // CPR
            b"\x1b[?24;80;1R",                    // DECXCPR
            b"\x1b[?1;2c",                        // DA1
            b"\x1b[>0;276;0c",                    // DA2
            b"\x1b[=00000000c",                   // DA3 (CSI form)
            b"\x1b[?2026;2$y",                    // DECRPM (private)
            b"\x1b[4;1$y",                        // DECRPM (ANSI)
            b"\x1b[?0u",                          // Kitty keyboard flags
            b"\x1b[8;40;120t",                    // XTWINOPS
            b"\x1b[0n",                           // DSR
            b"\x1b]11;rgb:1e1e/1e1e/1e1e\x07",    // OSC 11 (BEL)
            b"\x1b]10;rgb:d4d4/d4d4/d4d4\x1b\\",  // OSC 10 (ST)
            b"\x1b]4;1;rgb:cdcd/3131/3131\x1b\\", // OSC 4
            b"\x1bP>|xterm.js(5.5.0)\x1b\\",      // XTVERSION (DCS)
            b"\x1bP1$r0m\x1b\\",                  // DECRQSS (DCS)
            b"\x1b_Gi=1;OK\x1b\\",                // Kitty graphics (APC)
            b"\x1b[I",                            // focus in
            b"\x1b[O",                            // focus out
        ];
        for reply in replies {
            assert!(
                proto(reply),
                "expected protocol reply: {:?}",
                String::from_utf8_lossy(reply)
            );
        }
    }

    #[test]
    fn accepts_concatenated_replies_and_passive_mouse() {
        assert!(proto(
            b"\x1b[?1;2c\x1b[24;80R\x1b]11;rgb:0000/0000/0000\x07"
        ));
        // Wheel up/down, with modifiers, repeated (Pi alt-screen wheel bridge).
        assert!(proto(b"\x1b[<64;10;5M\x1b[<64;10;5M\x1b[<65;10;5M"));
        assert!(proto(b"\x1b[<84;1;1M")); // wheel up + ctrl
        // Motion without button (any-event tracking).
        assert!(proto(b"\x1b[<35;12;7M"));
    }

    #[test]
    fn rejects_human_input() {
        let typed: &[&[u8]] = &[
            b"a",
            b"hello\r",
            b"\r",
            b"\x03",                       // Ctrl+C
            b"\x1b",                       // Esc
            b"\x1b[A",                     // Up arrow
            b"\x1bOA",                     // Up arrow (application mode)
            b"\x1b[3~",                    // Delete
            b"\x1b[15~",                   // F5
            b"\x1b[97;5u",                 // Kitty-encoded Ctrl+A (no `?`)
            b"\x1b[200~pasted\x1b[201~",   // bracketed paste
            b"\x1b[<0;10;5M",              // left click press
            b"\x1b[<0;10;5m",              // left click release
            b"\x1b]",                      // Alt+]
            b"\x1bP",                      // Alt+Shift+P
            b"\x1b[",                      // Alt+[
            b"\x1b]11;rgb:0000/0000/0000", // unterminated OSC
            b"\x1b[24;80Rx",               // reply followed by typing
            b"x\x1b[24;80R",               // typing followed by reply
            b"",
        ];
        for input in typed {
            assert!(
                !proto(input),
                "expected human input: {:?}",
                String::from_utf8_lossy(input)
            );
        }
    }
}
