//! The app's assets: ELIV's harness marks, plus everything Veil serves under `veil/`. The marks are
//! `HarnessMark.svelte`'s glyphs; GPUI tints an SVG with the element's text colour, so their fill is plain black.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

const CLAUDE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><g fill="#000"><rect x="8.9" y="2" width="2.2" height="16" rx="1.1"/><rect x="8.9" y="2" width="2.2" height="16" rx="1.1" transform="rotate(45 10 10)"/><rect x="8.9" y="2" width="2.2" height="16" rx="1.1" transform="rotate(90 10 10)"/><rect x="8.9" y="2" width="2.2" height="16" rx="1.1" transform="rotate(135 10 10)"/></g></svg>"##;
const AGY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><path fill="#000" fill-rule="evenodd" d="M10 2.3c.72 0 1.32.42 1.62 1.08l5.55 12.4c.46 1.03-.3 2.22-1.44 2.22h-.56c-.64 0-1.22-.38-1.48-.97l-1.2-2.75a5.6 5.6 0 0 0-4.98 0l-1.2 2.75c-.26.59-.84.97-1.48.97h-.56c-1.14 0-1.9-1.19-1.44-2.22l5.55-12.4C8.68 2.72 9.28 2.3 10 2.3Zm0 4.6-1.78 4.2a7.5 7.5 0 0 1 3.56 0L10 6.9Z"/></svg>"##;
const PI: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><g fill="#000"><rect x="2.5" y="3.8" width="15" height="2.3" rx="1.15"/><rect x="5.5" y="5" width="2.3" height="11.5" rx="1.15"/><path d="M12.1 5h2.3v8.15c0 1.05.5 1.5 1.4 1.5h.45a1.15 1.15 0 0 1 0 2.3h-.7c-2.2 0-3.45-1.28-3.45-3.65V5Z"/></g></svg>"##;
const SHELL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none"><path d="M3.8 6l4.6 4-4.6 4" stroke="#000" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/><rect x="10.2" y="13.4" width="6.3" height="2.1" rx="1.05" fill="#000"/></svg>"##;

pub fn harness_mark_path(harness: &str) -> &'static str {
    match harness {
        "claude" => "eliv/harness/claude.svg",
        "agy" => "eliv/harness/agy.svg",
        "pi" => "eliv/harness/pi.svg",
        _ => "eliv/harness/shell.svg",
    }
}

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let svg = match path {
            "eliv/harness/claude.svg" => CLAUDE,
            "eliv/harness/agy.svg" => AGY,
            "eliv/harness/pi.svg" => PI,
            "eliv/harness/shell.svg" => SHELL,
            _ => return veil_ui::assets::Assets.load(path),
        };
        Ok(Some(Cow::Borrowed(svg.as_bytes())))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        veil_ui::assets::Assets.list(path)
    }
}
