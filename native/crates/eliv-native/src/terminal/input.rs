//! Keys, wheel and paste to the bytes a program expects (xterm's encoding, as Alacritty and xterm.js send it).
//! `alacritty_terminal` only parses output, so the client encodes input. Typed text, AltGr characters, dead keys and
//! IME commits don't pass through here: they arrive as text through the view's input handler.

use alacritty_terminal::term::TermMode;
use gpui::{KeyDownEvent, Modifiers};

/// What a key press means for the terminal.
#[derive(Debug, PartialEq)]
pub enum Key {
    /// Bytes for the PTY.
    Send(Vec<u8>),
    /// Paste the clipboard.
    Paste,
    /// Scroll the history by a page: up when true.
    Page(bool),
    /// Not the terminal's: typed text comes through the input handler, the app's chords go to the app.
    Pass,
}

pub fn key(event: &KeyDownEvent, mode: TermMode, harness: &str) -> Key {
    let stroke = &event.keystroke;
    let m = stroke.modifiers;
    let key = stroke.key.as_str();
    if (m.control && !m.alt && key == "v") || (m.shift && !m.control && !m.alt && key == "insert") {
        return Key::Paste;
    }
    if app_chord(key, m) {
        return Key::Pass;
    }
    if m.shift && !m.control && !m.alt && !mode.contains(TermMode::ALT_SCREEN) {
        match key {
            "pageup" => return Key::Page(true),
            "pagedown" => return Key::Page(false),
            _ => {}
        }
    }
    // AltGr characters and dead keys: the character arrives as text.
    if event.prefer_character_input && stroke.key_char.is_some() {
        return Key::Pass;
    }
    if let Some(bytes) = named(key, m, mode, harness) {
        return Key::Send(bytes);
    }
    if m.control
        && let Some(control) = control_byte(key)
    {
        let mut bytes = if m.alt { vec![0x1b] } else { Vec::new() };
        bytes.push(control);
        return Key::Send(bytes);
    }
    if m.alt && !m.control {
        // Meta: ESC, then the character the key types.
        let typed = stroke.key_char.as_deref().unwrap_or(key);
        if typed.chars().count() == 1 {
            return Key::Send([b"\x1b", typed.as_bytes()].concat());
        }
    }
    Key::Pass
}

/// Chords the app keeps even while a terminal has focus (`core/shortcuts.ts`): Ctrl+` (the side terminal),
/// Ctrl+Shift+P (the palette), Ctrl+Tab and Ctrl+Shift+Tab, and anything with the Windows key. Other
/// Ctrl+Shift+letter chords send nothing, as in xterm.js: they stay free for the app.
fn app_chord(key: &str, m: Modifiers) -> bool {
    m.platform
        || (m.control && !m.alt && !m.shift && key == "`")
        || (m.control
            && m.shift
            && !m.alt
            && key.len() == 1
            && key.as_bytes()[0].is_ascii_alphabetic())
        || (m.control && key == "tab")
}

/// The xterm modifier parameter: 1 + Shift 1 + Alt 2 + Ctrl 4.
fn modifier_param(m: Modifiers) -> u8 {
    1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control)
}

fn named(key: &str, m: Modifiers, mode: TermMode, harness: &str) -> Option<Vec<u8>> {
    let modified = modifier_param(m) > 1;
    let csi = |body: String| format!("\x1b[{body}").into_bytes();
    // Cursor keys and F1–F4: SS3 in application cursor mode, CSI 1;m when modified.
    let cursor = |end: char, ss3: bool| {
        if modified {
            csi(format!("1;{}{end}", modifier_param(m)))
        } else if ss3 {
            format!("\x1bO{end}").into_bytes()
        } else {
            csi(end.to_string())
        }
    };
    let tilde = |code: u8| {
        if modified {
            csi(format!("{code};{}~", modifier_param(m)))
        } else {
            csi(format!("{code}~"))
        }
    };
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    Some(match key {
        "enter" if m.alt => b"\x1b\r".to_vec(),
        // A newline in an agent's composer instead of a submit (docs/providers.md §4.9); a shell gets Enter.
        "enter" if m.shift && !m.control && harness != "shell" => b"\n".to_vec(),
        "enter" => b"\r".to_vec(),
        "tab" if m.shift => b"\x1b[Z".to_vec(),
        "tab" if m.alt => b"\x1b\t".to_vec(),
        "tab" => b"\t".to_vec(),
        "backspace" if m.control => b"\x08".to_vec(),
        "backspace" if m.alt => b"\x1b\x7f".to_vec(),
        "backspace" => b"\x7f".to_vec(),
        "escape" if m.alt => b"\x1b\x1b".to_vec(),
        "escape" => b"\x1b".to_vec(),
        "space" if m.control && m.alt => vec![0x1b, 0],
        "space" if m.control => vec![0],
        "space" if m.alt => b"\x1b ".to_vec(),
        "up" => cursor('A', app_cursor),
        "down" => cursor('B', app_cursor),
        "right" => cursor('C', app_cursor),
        "left" => cursor('D', app_cursor),
        "home" => cursor('H', app_cursor),
        "end" => cursor('F', app_cursor),
        "f1" => cursor('P', true),
        "f2" => cursor('Q', true),
        "f3" => cursor('R', true),
        "f4" => cursor('S', true),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        _ => return None,
    })
}

/// Ctrl+key as a C0 control character.
fn control_byte(key: &str) -> Option<u8> {
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 - b'a' + 1,
        '@' | '2' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    })
}

/// What a wheel turn means for the terminal.
#[derive(Debug, PartialEq)]
pub enum Wheel {
    Send(Vec<u8>),
    /// Scroll the history by this many lines, up when positive.
    Scroll(i32),
}

/// How many of GPUI's wheel lines make one step for `wheel`. GPUI reports a Windows wheel notch as the system's
/// lines per notch (3 by default). History and arrow keys move a line at a time; a mouse report (and Pi's bridge)
/// is one per notch, as xterm.js sends it.
pub fn wheel_unit(mode: TermMode, harness: &str) -> f32 {
    let reports = mode.intersects(TermMode::MOUSE_MODE)
        || (mode.contains(TermMode::ALT_SCREEN) && harness == "pi");
    if reports { 3. } else { 1. }
}

/// `steps` (in `wheel_unit`s) are positive for a turn away from the user (up). `cell` is the 1-based column and row
/// under the pointer.
pub fn wheel(steps: i32, mode: TermMode, harness: &str, cell: (u16, u16), m: Modifiers) -> Wheel {
    let lines = steps;
    let count = lines.unsigned_abs().min(5) as usize;
    let alternate = mode.contains(TermMode::ALT_SCREEN);
    let button = if lines > 0 { 64 } else { 65 }
        + 4 * u8::from(m.shift)
        + 8 * u8::from(m.alt)
        + 16 * u8::from(m.control);
    let sgr = || format!("\x1b[<{button};{};{}M", cell.0, cell.1).repeat(count);
    if mode.intersects(TermMode::MOUSE_MODE) {
        if mode.contains(TermMode::SGR_MOUSE) {
            return Wheel::Send(sgr().into_bytes());
        }
        let (col, row) = (cell.0.min(223) as u8, cell.1.min(223) as u8);
        return Wheel::Send([0x1b, b'[', b'M', 32 + button, 32 + col, 32 + row].repeat(count));
    }
    // WORKAROUND(Pi on ConPTY): Pi asks for mouse reporting before ConPTY passes mode switches through, so the
    // switch is lost while wheel reports still reach it; send them anyway (docs/providers.md §4.6).
    if alternate && harness == "pi" {
        return Wheel::Send(sgr().into_bytes());
    }
    if alternate && mode.contains(TermMode::ALTERNATE_SCROLL) {
        let end = if lines > 0 { 'A' } else { 'B' };
        let lead = if mode.contains(TermMode::APP_CURSOR) {
            'O'
        } else {
            '['
        };
        return Wheel::Send(format!("\x1b{lead}{end}").repeat(count).into_bytes());
    }
    Wheel::Scroll(lines)
}

/// Pasted text as the program expects it: line breaks as Enter, and inside brackets when the program asked for
/// them. Bracket markers inside the text are dropped, so a paste can't end its own brackets early.
pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if !mode.contains(TermMode::BRACKETED_PASTE) {
        return text.into_bytes();
    }
    let inner = text.replace("\x1b[200~", "").replace("\x1b[201~", "");
    format!("\x1b[200~{inner}\x1b[201~").into_bytes()
}

/// The focus report a program asked for (`CSI ? 1004 h`).
pub fn focus(focused: bool, mode: TermMode) -> Option<&'static [u8]> {
    mode.contains(TermMode::FOCUS_IN_OUT)
        .then_some(if focused { b"\x1b[I" } else { b"\x1b[O" })
}

/// Key chord encoding checks that can be verified headlessly without a window.
#[cfg(test)]
mod tests {
    use gpui::Keystroke;

    use super::*;

    fn press(chord: &'static str, mode: TermMode, harness: &str) -> Key {
        let event = KeyDownEvent {
            keystroke: Keystroke::parse(chord)
                .ok()
                .unwrap_or_else(|| panic!("not a chord: {chord}")),
            is_held: false,
            prefer_character_input: false,
        };
        key(&event, mode, harness)
    }

    fn sends(chord: &'static str, harness: &str) -> Vec<u8> {
        match press(chord, TermMode::default(), harness) {
            Key::Send(bytes) => bytes,
            other => panic!("{chord} sent nothing: {other:?}"),
        }
    }

    #[test]
    fn enter_variants() {
        assert_eq!(sends("enter", "claude"), b"\r");
        assert_eq!(
            sends("shift-enter", "claude"),
            b"\n",
            "a newline in an agent"
        );
        assert_eq!(sends("shift-enter", "shell"), b"\r", "a shell gets Enter");
        assert_eq!(sends("alt-enter", "pi"), b"\x1b\r", "Pi's follow-up queue");
        assert_eq!(sends("ctrl-enter", "claude"), b"\r");
    }

    #[test]
    fn control_and_meta() {
        assert_eq!(sends("ctrl-c", "shell"), b"\x03");
        assert_eq!(sends("ctrl-w", "shell"), b"\x17");
        assert_eq!(sends("ctrl-t", "shell"), b"\x14");
        assert_eq!(sends("ctrl-r", "shell"), b"\x12");
        assert_eq!(sends("ctrl-z", "shell"), b"\x1a");
        assert_eq!(sends("ctrl-space", "shell"), b"\x00");
        assert_eq!(sends("ctrl-[", "shell"), b"\x1b");
        assert_eq!(sends("ctrl-backspace", "shell"), b"\x08");
        assert_eq!(sends("alt-b", "shell"), b"\x1bb");
        assert_eq!(sends("escape", "shell"), b"\x1b");
        assert_eq!(
            sends("shift-tab", "claude"),
            b"\x1b[Z",
            "Claude Code's mode cycle"
        );
    }

    #[test]
    fn cursor_and_function_keys() {
        assert_eq!(sends("up", "shell"), b"\x1b[A");
        assert_eq!(
            press("up", TermMode::APP_CURSOR, "shell"),
            Key::Send(b"\x1bOA".to_vec())
        );
        assert_eq!(sends("ctrl-left", "shell"), b"\x1b[1;5D");
        assert_eq!(sends("alt-right", "shell"), b"\x1b[1;3C");
        assert_eq!(sends("f1", "shell"), b"\x1bOP");
        assert_eq!(sends("f5", "shell"), b"\x1b[15~");
        assert_eq!(sends("shift-f12", "shell"), b"\x1b[24;2~");
        assert_eq!(sends("delete", "shell"), b"\x1b[3~");
    }

    #[test]
    fn the_app_keeps_its_chords() {
        let mode = TermMode::default();
        for chord in [
            "ctrl-`",
            "ctrl-shift-p",
            "ctrl-tab",
            "ctrl-shift-tab",
            "ctrl-shift-c",
        ] {
            assert_eq!(press(chord, mode, "claude"), Key::Pass, "{chord}");
        }
        assert_eq!(press("ctrl-v", mode, "claude"), Key::Paste);
        assert_eq!(press("shift-pageup", mode, "shell"), Key::Page(true));
        assert_eq!(
            press("shift-pageup", TermMode::ALT_SCREEN, "shell"),
            Key::Send(b"\x1b[5;2~".to_vec()),
            "a full-screen program gets its keys"
        );
        assert_eq!(
            press("a", mode, "shell"),
            Key::Pass,
            "typed text comes as text"
        );
    }

    #[test]
    fn altgr_characters_come_as_text() {
        let mut stroke = Keystroke::parse("ctrl-alt-q").unwrap();
        stroke.key_char = Some("@".into());
        let event = KeyDownEvent {
            keystroke: stroke,
            is_held: false,
            prefer_character_input: true,
        };
        assert_eq!(key(&event, TermMode::default(), "shell"), Key::Pass);
    }

    #[test]
    fn wheel_reports_and_pastes() {
        let none = Modifiers::default();
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(
            wheel(1, sgr, "claude", (3, 4), none),
            Wheel::Send(b"\x1b[<64;3;4M".to_vec())
        );
        assert_eq!(
            wheel(-1, TermMode::ALT_SCREEN, "pi", (1, 1), none),
            Wheel::Send(b"\x1b[<65;1;1M".to_vec()),
            "Pi's bridge"
        );
        assert_eq!(
            wheel(2, TermMode::default(), "shell", (1, 1), none),
            Wheel::Scroll(2)
        );
        assert_eq!(wheel_unit(sgr, "claude"), 3.);
        assert_eq!(
            paste("a\nb\x1b[201~", TermMode::BRACKETED_PASTE),
            b"\x1b[200~a\rb\x1b[201~"
        );
    }
}
