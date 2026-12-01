//! The system's faces, embedded so every machine draws the same type. IBM Plex is licensed under the SIL Open Font
//! License 1.1 (`assets/fonts/OFL-IBM-Plex.txt`). DirectWrite can't read `.woff2`, so these are the official TTFs.

use std::borrow::Cow;

pub const SANS: &str = "IBM Plex Sans";
pub const MONO: &str = "IBM Plex Mono";

static FILES: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/IBMPlexSans-Text.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-TextItalic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf"),
];

/// Registers Veil's faces with the app's text system. Call once, before the first window opens.
pub fn load(cx: &gpui::App) -> anyhow::Result<()> {
    cx.text_system()
        .add_fonts(FILES.iter().map(|bytes| Cow::Borrowed(*bytes)).collect())
}
