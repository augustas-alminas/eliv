//! Screens take their colours from Veil's tokens, never from literals. ELIV's own marks (the harness hues) live in
//! `theme.rs`, its token module, which is the one place a colour literal may appear in the app.

use guardrails::{files, native_root, shown};

/// Colour constructors, matched only where they start a call: `rgb(..)`, `gpui::hsla(..)`, never `token.hsla()`.
const CONSTRUCTORS: [&str; 9] = [
    "rgb(", "rgba(", "hsla(", "red(", "green(", "blue(", "yellow(", "white(", "black(",
];
/// Colour values built field by field.
const STRUCTS: [&str; 4] = ["Rgba8::rgb", "Rgba8 {", "Hsla {", "Rgba {"];

fn colour_literal(line: &str) -> bool {
    if STRUCTS.iter().any(|s| line.contains(s)) {
        return true;
    }
    CONSTRUCTORS.iter().any(|call| {
        line.match_indices(call).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            // A method (`.hsla(`) or a longer name (`fill_rgb(`) isn't a constructor; `gpui::rgb(` and `(rgb(` are.
            !before.is_some_and(|c| c == '.' || c == '_' || c.is_alphanumeric())
        })
    })
}

#[test]
fn screens_use_no_colour_literals() {
    let screens = native_root().join("crates/eliv-native/src");
    let offenders: Vec<String> = files(&screens, &["rs"])
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|n| n != "theme.rs"))
        .flat_map(|path| {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            text.lines()
                .enumerate()
                .filter(|(_, line)| !line.trim_start().starts_with("//"))
                .filter(|(_, line)| colour_literal(line))
                .map(|(ix, line)| format!("{}:{}: {}", shown(&path), ix + 1, line.trim()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "take colours from veil_ui::palette or theme.rs: {offenders:#?}"
    );
}

#[test]
fn the_check_tells_literals_from_tokens() {
    assert!(colour_literal(".bg(rgb(0x100f12))"));
    assert!(colour_literal(".text_color(gpui::hsla(0.1, 0.2, 0.3, 1.))"));
    assert!(colour_literal(".bg(gpui::white())"));
    assert!(colour_literal("let c = Rgba8::rgb(1, 2, 3);"));
    assert!(!colour_literal(".bg(palette::GROUND.hsla())"));
    assert!(!colour_literal(
        ".text_color(harness_colour(harness).hsla())"
    ));
    assert!(!colour_literal("fn fill_rgb(x: u8) {}"));
}
