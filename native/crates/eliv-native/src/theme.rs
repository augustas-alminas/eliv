//! ELIV's own marks on top of Veil: the harness hues and the rules that map a session to a tone. These are ELIV's
//! tokens, not Veil's; Veil stays free of ELIV.

use alacritty_terminal::vte::ansi::Rgb;
use gpui::Hsla;
use veil_ui::{Rgba8, components::Tone, palette};

use crate::terminal::colors::Palette;

/// The terminal's 16 ANSI colours at night, the web terminal's (`terminal/theme.ts` `DARK_ANSI`).
const TERMINAL_ANSI: [Rgba8; 16] = [
    Rgba8::rgb(0x1c, 0x1b, 0x20),
    Rgba8::rgb(0xd9, 0x6b, 0x73),
    Rgba8::rgb(0x63, 0xb0, 0x83),
    Rgba8::rgb(0xd4, 0xa2, 0x59),
    Rgba8::rgb(0x6e, 0x9b, 0xe0),
    Rgba8::rgb(0xa8, 0x8f, 0xd4),
    Rgba8::rgb(0x5e, 0xb3, 0xb3),
    Rgba8::rgb(0xd8, 0xd5, 0xe0),
    Rgba8::rgb(0x6b, 0x68, 0x74),
    Rgba8::rgb(0xea, 0x8b, 0x92),
    Rgba8::rgb(0x81, 0xca, 0x9e),
    Rgba8::rgb(0xe6, 0xbd, 0x7c),
    Rgba8::rgb(0x8f, 0xb7, 0xf2),
    Rgba8::rgb(0xc3, 0xaf, 0xe8),
    Rgba8::rgb(0x80, 0xcf, 0xcf),
    Rgba8::rgb(0xf7, 0xf5, 0xfc),
];

/// The terminal at night, as `readTerminalTheme` in `terminal/theme.ts` builds it: the sunken ground, long output in
/// secondary ink (~Lc 76, like VS Code's terminal), the accent for the cursor.
pub fn terminal_palette() -> Palette {
    let rgb = |c: Rgba8| Rgb {
        r: c.r,
        g: c.g,
        b: c.b,
    };
    Palette {
        ansi: TERMINAL_ANSI.map(rgb),
        foreground: rgb(palette::INK_2),
        background: rgb(palette::SUNKEN),
        cursor: rgb(palette::ACCENT_FILL),
        cursor_text: rgb(palette::SUNKEN),
    }
}

/// A colour the program chose (or the terminal palette's) as GPUI draws it.
pub fn terminal_colour(rgb: Rgb) -> Hsla {
    Rgba8::rgb(rgb.r, rgb.g, rgb.b).hsla()
}

/// Each harness in a hue near its brand, at the lightness the status marks hold at night (`harness-mark.css`:
/// `oklch(0.69 0.14 40)`, `oklch(0.69 0.15 258)`, `oklch(0.69 0.14 160)`, converted to sRGB). A shell stays neutral.
pub fn harness_colour(harness: &str) -> Rgba8 {
    match harness {
        "claude" => Rgba8::rgb(0xe3, 0x7a, 0x55),
        "agy" => Rgba8::rgb(0x5d, 0x9b, 0xf7),
        "pi" => Rgba8::rgb(0x32, 0xb5, 0x7d),
        _ => palette::INK_3,
    }
}

/// `sessionStatusPresentation` in `core/status.ts`.
pub fn status_tone(status: &str, pty_alive: bool) -> Tone {
    match status {
        "working" | "starting" => Tone::Info,
        "waiting" => Tone::Warn,
        "error" => Tone::Fail,
        "settled" => Tone::Neutral,
        _ if pty_alive => Tone::Ok,
        _ => Tone::Neutral,
    }
}

/// `projectMonogram` in `core/store-helpers.ts`: the first two letters or digits, upper-cased.
pub fn project_monogram(name: &str) -> String {
    let alnum: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(2)
        .collect();
    if alnum.is_empty() {
        "??".into()
    } else {
        alnum.to_uppercase()
    }
}

/// `projectTone` in `core/store-helpers.ts`: a stable tone per project id.
pub fn project_tone(key: &str) -> Tone {
    const TONES: [Tone; 4] = [Tone::Info, Tone::Accent, Tone::Ok, Tone::Warn];
    let mut hash: i64 = 0;
    for unit in key.encode_utf16() {
        hash = (hash * 31 + i64::from(unit)) % 2_147_483_647;
    }
    TONES[(hash.unsigned_abs() % 4) as usize]
}

/// `compactAge` in `rail/rail-time.ts`.
pub fn compact_age(timestamp_ms: i64, now_ms: i64) -> String {
    let ts = if timestamp_ms < 1_000_000_000_000 {
        timestamp_ms * 1000
    } else {
        timestamp_ms
    };
    let sec = ((now_ms - ts) / 1000).max(0);
    if sec < 60 {
        return "now".into();
    }
    let min = sec / 60;
    if min < 60 {
        return format!("{min}m");
    }
    let hr = min / 60;
    if hr < 24 {
        return format!("{hr}h");
    }
    let day = hr / 24;
    if day < 30 {
        format!("{day}d")
    } else {
        format!("{}mo", day / 30)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_web_helpers() {
        assert_eq!(project_monogram("eliv-app"), "EL");
        assert_eq!(project_monogram("--"), "??");
        assert_eq!(compact_age(1_000_000, 1_000_000 + 59_000), "now");
        assert_eq!(compact_age(0, 3 * 3_600_000), "3h");
        assert_eq!(compact_age(0, 45 * 86_400_000), "1mo");
        assert_eq!(status_tone("idle", true), Tone::Ok);
        assert_eq!(status_tone("idle", false), Tone::Neutral);
    }
}
