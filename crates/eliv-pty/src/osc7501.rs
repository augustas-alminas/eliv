//! Streaming parser for **OSC 7501 (Program Status Protocol)** escape sequences.
//!
//! Format: `ESC ] 7501 ; <key>=<value>[:<key>=<value>...] (BEL | ESC \)`
//!
//! Capability queries (`ESC ] 7501 ; ? (BEL | ESC \)`) are recognized and ignored: on Windows
//! ConPTY (`conhost.exe`), `DA1` is answered immediately by the pseudo-console before a downstream
//! terminal can respond, so emitting unsolicited replies into child stdin risks leaking bytes into
//! interactive composers. Harnesses like `agy` expose an explicit env opt-in (`AGY_CLI_OSC7501=on`)
//! instead.

/// Upper bound on an OSC 7501 payload before we discard it as malformed/unterminated.
const MAX_PAYLOAD_BYTES: usize = 4096;
/// Maximum decoded message length retained from a base64 `msg=` field.
const MAX_MESSAGE_CHARS: usize = 512;

/// Live terminal notifications, kept separate from scrollback replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    Status(Osc7501Status),
    Title(String),
}

/// Program execution state reported by OSC 7501.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Osc7501State {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
    Clear,
}

impl Osc7501State {
    fn parse(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("idle") {
            Some(Self::Idle)
        } else if raw.eq_ignore_ascii_case("working") {
            Some(Self::Working)
        } else if raw.eq_ignore_ascii_case("blocked") {
            Some(Self::Blocked)
        } else if raw.eq_ignore_ascii_case("done") {
            Some(Self::Done)
        } else if raw.eq_ignore_ascii_case("error") {
            Some(Self::Error)
        } else if raw.eq_ignore_ascii_case("clear") {
            Some(Self::Clear)
        } else {
            None
        }
    }
}

/// Structured status update decoded from one complete OSC 7501 sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Osc7501Status {
    pub state: Osc7501State,
    /// Optional reason when `state == Blocked` (e.g. `"permission"`, `"question"`, `"auth"`).
    pub kind: Option<String>,
    /// Optional reporting application identifier (e.g. `"antigravity"`).
    pub app: Option<String>,
    /// Optional hierarchical record identifier.
    pub id: Option<String>,
    /// Optional progress percentage (`0..=100`).
    pub progress: Option<u8>,
    /// Optional UTF-8 message decoded from the wire base64 `msg=` field.
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Ground,
    Escape,
    /// Collecting the numeric OSC code after `ESC ]`.
    OscCode,
    /// Accumulating the body after `ESC ] 7501 ;`.
    Osc7501Body,
    /// Saw `ESC` inside an OSC 7501 body; `\` terminates it as ST.
    Osc7501Escape,
    /// Inside a non-7501 (or oversized) OSC string; skipping until BEL or ST.
    SkipOsc,
    /// Saw `ESC` inside a skipped OSC string.
    SkipOscEscape,
}

/// Incremental byte-stream scanner that extracts OSC 7501 status updates across arbitrary read chunks.
#[derive(Debug)]
pub struct Osc7501Scanner {
    state: ScanState,
    code: [u8; 8],
    code_len: usize,
    body: Vec<u8>,
}

impl Default for Osc7501Scanner {
    fn default() -> Self {
        Self {
            state: ScanState::Ground,
            code: [0; 8],
            code_len: 0,
            body: Vec::new(),
        }
    }
}

impl Osc7501Scanner {
    /// Scans `data` in arrival order, invoking `emit` for each valid OSC 7501 status update.
    pub fn feed(&mut self, data: &[u8], mut emit: impl FnMut(Osc7501Status)) {
        self.feed_events(data, |ev| {
            if let TerminalEvent::Status(status) = ev {
                emit(status);
            }
        });
    }

    /// Include OSC 0/2 window titles (ConPTY emits OSC 0 for either).
    pub fn feed_events<F>(&mut self, mut data: &[u8], mut emit: F)
    where
        F: FnMut(TerminalEvent),
    {
        while !data.is_empty() {
            if self.state == ScanState::Ground {
                let Some(esc_pos) = data.iter().position(|&b| b == 0x1b) else {
                    return;
                };
                self.state = ScanState::Escape;
                data = &data[esc_pos + 1..];
                continue;
            }
            let byte = data[0];
            data = &data[1..];
            self.step(byte, &mut emit);
        }
    }

    fn enter_ground(&mut self) {
        self.state = ScanState::Ground;
        self.code_len = 0;
        self.body.clear();
    }

    fn begin_osc(&mut self) {
        self.state = ScanState::OscCode;
        self.code_len = 0;
        self.body.clear();
    }

    fn finish_body<F>(&mut self, emit: &mut F)
    where
        F: FnMut(TerminalEvent),
    {
        if let Ok(text) = std::str::from_utf8(&self.body) {
            if &self.code[..self.code_len] != b"7501" {
                emit(TerminalEvent::Title(text.to_owned()));
            } else if let Some(status) = parse_osc7501_body(text) {
                emit(TerminalEvent::Status(status));
            }
        }
        self.enter_ground();
    }

    fn step<F>(&mut self, byte: u8, emit: &mut F)
    where
        F: FnMut(TerminalEvent),
    {
        match self.state {
            ScanState::Ground => {}
            ScanState::Escape => match byte {
                b']' => self.begin_osc(),
                0x1b => self.state = ScanState::Escape,
                _ => self.enter_ground(),
            },
            ScanState::OscCode => match byte {
                b'0'..=b'9' => {
                    if self.code_len < self.code.len() {
                        self.code[self.code_len] = byte;
                        self.code_len += 1;
                    } else {
                        self.state = ScanState::SkipOsc;
                    }
                }
                b';' => {
                    if matches!(&self.code[..self.code_len], b"7501" | b"0" | b"2") {
                        self.body.clear();
                        self.state = ScanState::Osc7501Body;
                    } else {
                        self.state = ScanState::SkipOsc;
                    }
                }
                0x07 | 0x18 | 0x1a => self.enter_ground(),
                0x1b => self.state = ScanState::SkipOscEscape,
                _ => self.state = ScanState::SkipOsc,
            },
            ScanState::Osc7501Body => match byte {
                0x07 => self.finish_body(emit),
                0x1b => self.state = ScanState::Osc7501Escape,
                0x18 | 0x1a => self.enter_ground(),
                _ => {
                    if self.body.len() < MAX_PAYLOAD_BYTES {
                        self.body.push(byte);
                    } else {
                        self.body.clear();
                        self.state = ScanState::SkipOsc;
                    }
                }
            },
            ScanState::Osc7501Escape => match byte {
                b'\\' => self.finish_body(emit),
                b']' => self.begin_osc(),
                0x1b => self.state = ScanState::Escape,
                _ => self.enter_ground(),
            },
            ScanState::SkipOsc => match byte {
                0x07 | 0x18 | 0x1a => self.enter_ground(),
                0x1b => self.state = ScanState::SkipOscEscape,
                _ => {}
            },
            ScanState::SkipOscEscape => match byte {
                b'\\' => self.enter_ground(),
                b']' => self.begin_osc(),
                0x1b => self.state = ScanState::Escape,
                _ => self.enter_ground(),
            },
        }
    }
}

/// Parses the body of an OSC 7501 sequence (the slice after `7501;` and before BEL/ST).
pub fn parse_osc7501_body(body: &str) -> Option<Osc7501Status> {
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed == "?" {
        return None;
    }

    let mut state: Option<Osc7501State> = None;
    let mut kind: Option<String> = None;
    let mut app: Option<String> = None;
    let mut id: Option<String> = None;
    let mut progress: Option<u8> = None;
    let mut message: Option<String> = None;

    for pair in trimmed.split(':') {
        let Some((raw_key, raw_val)) = pair.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();
        if val.is_empty() {
            continue;
        }
        if key.eq_ignore_ascii_case("state") {
            state = Osc7501State::parse(val);
        } else if key.eq_ignore_ascii_case("kind") {
            kind = Some(val.to_string());
        } else if key.eq_ignore_ascii_case("app") {
            app = Some(val.to_string());
        } else if key.eq_ignore_ascii_case("id") {
            id = Some(val.to_string());
        } else if key.eq_ignore_ascii_case("progress") {
            if let Ok(p) = val.parse::<u8>()
                && p <= 100
            {
                progress = Some(p);
            }
        } else if key.eq_ignore_ascii_case("msg") {
            message = decode_base64_utf8(val);
        }
    }

    Some(Osc7501Status {
        state: state?,
        kind,
        app,
        id,
        progress,
        message,
    })
}

/// Decodes standard or URL-safe base64 (with or without `=` padding) into trimmed UTF-8 text.
fn decode_base64_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity((bytes.len() * 3) / 4);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;

    for &b in bytes {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }

    let text = String::from_utf8(out).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let capped: String = trimmed.chars().take(MAX_MESSAGE_CHARS).collect();
    Some(capped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_titles_and_startup_trust_survive_conpty_chunking() {
        let mut scanner = Osc7501Scanner::default();
        let mut events = Vec::new();
        for byte in b"\x1b]0;thread\x07\x1b]7501;state=blocked:app=codex:kind=permission:id=startup/trust\x1b\\\x1b]2;title\x1b\\" {
            scanner.feed_events(&[*byte], |ev| events.push(ev));
        }
        assert_eq!(events[0], TerminalEvent::Title("thread".into()));
        assert!(matches!(&events[1], TerminalEvent::Status(s) if s.state == Osc7501State::Blocked && s.id.as_deref() == Some("startup/trust")));
        assert_eq!(events[2], TerminalEvent::Title("title".into()));
    }

    fn scan_chunks(chunks: &[&[u8]]) -> Vec<Osc7501Status> {
        let mut scanner = Osc7501Scanner::default();
        let mut events = Vec::new();
        for chunk in chunks {
            scanner.feed(chunk, |ev| events.push(ev));
        }
        events
    }

    #[test]
    fn parses_real_agy_bel_and_st_sequences() {
        let stream = concat!(
            "\x1b]0;agy.exe\x07",
            "\x1b]7501;state=idle:app=antigravity\x07",
            "plain text \x1b[32mgreen\x1b[0m",
            "\x1b]7501;state=working:app=antigravity\x07",
            "\x1b]7501;state=blocked:kind=permission:app=antigravity:msg=QXBwcm92ZSBCYXNoOiBlY2hvIG9zYzc1MDEtcHJvYmU=\x07",
            "\x1b]7501;state=done:app=antigravity:msg=RE9ORQ==\x1b\\",
            "\x1b]7501;state=blocked:kind=permission:app=antigravity:msg=VHJ1c3QgdGhpcyBmb2xkZXI/\x07",
        );

        let events = scan_chunks(&[stream.as_bytes()]);
        assert_eq!(events.len(), 5);
        assert_eq!(events[0].state, Osc7501State::Idle);
        assert_eq!(events[0].app.as_deref(), Some("antigravity"));
        assert_eq!(events[1].state, Osc7501State::Working);

        assert_eq!(events[2].state, Osc7501State::Blocked);
        assert_eq!(events[2].kind.as_deref(), Some("permission"));
        assert_eq!(
            events[2].message.as_deref(),
            Some("Approve Bash: echo osc7501-probe")
        );

        assert_eq!(events[3].state, Osc7501State::Done);
        assert_eq!(events[3].message.as_deref(), Some("DONE"));

        assert_eq!(events[4].state, Osc7501State::Blocked);
        assert_eq!(events[4].message.as_deref(), Some("Trust this folder?"));
    }

    #[test]
    fn reassembles_sequences_split_across_chunks_including_st_terminator() {
        let events = scan_chunks(&[
            b"before \x1b",
            b"]75",
            b"01;state=blo",
            b"cked:kind=question:progress=42:id=sub/1\x1b",
            b"\\after",
        ]);
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0],
            Osc7501Status {
                state: Osc7501State::Blocked,
                kind: Some("question".to_string()),
                app: None,
                id: Some("sub/1".to_string()),
                progress: Some(42),
                message: None,
            }
        );
    }

    #[test]
    fn ignores_capability_query_and_other_osc_codes() {
        let events = scan_chunks(&[
            b"\x1b]7501;?\x07",
            b"\x1b]7501;?\x1b\\",
            b"\x1b]75010;state=blocked\x07",
            b"\x1b]750;state=blocked\x07",
            b"\x1b]9;4;1;50\x07",
            b"\x1b]7501;state=unknown\x07",
            b"\x1b]7501;kind=permission\x07",
            b"\x1b]7501;state=error:msg=!!!not-base64!!!\x07",
        ]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].state, Osc7501State::Error);
        assert_eq!(events[0].message, None);
    }

    #[test]
    fn handles_aborted_and_oversized_sequences_without_losing_later_events() {
        let mut oversized = b"\x1b]7501;state=working:msg=".to_vec();
        oversized.extend(std::iter::repeat_n(b'A', MAX_PAYLOAD_BYTES + 256));
        oversized.push(0x07);

        let events = scan_chunks(&[
            b"\x1b]7501;state=blocked\x18",
            b"\x1b]7501;state=blocked\x1b]7501;state=clear\x07",
            &oversized,
            b"\x1b]0;title with \x1b]7501;state=working\x07",
        ]);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].state, Osc7501State::Clear);
        assert_eq!(events[1].state, Osc7501State::Working);
    }

    #[test]
    fn decodes_unpadded_and_urlsafe_base64() {
        // "hi?" -> "aGk/" (standard) or "aGk_" (urlsafe), unpadded "RE9ORQ" -> "DONE"
        let events = scan_chunks(&[
            b"\x1b]7501;state=done:msg=RE9ORQ\x07",
            b"\x1b]7501;state=blocked:msg=aGk_\x07",
        ]);
        assert_eq!(events[0].message.as_deref(), Some("DONE"));
        assert_eq!(events[1].message.as_deref(), Some("hi?"));
    }
}
