//! No file grows past 400 lines: the web workspace's `max-lines` rule, held here for the native code and its scripts.
//! Split by responsibility before a file reaches it.

use guardrails::{files, native_root, shown};

const MAX_LINES: usize = 400;

#[test]
fn no_file_passes_400_lines() {
    let paths = files(&native_root(), &["rs", "ps1", "py", "cs", "md", "toml"]);
    let too_long: Vec<String> = paths
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n != "Cargo.lock"))
        .filter_map(|path| {
            let lines = std::fs::read_to_string(path).ok()?.lines().count();
            (lines > MAX_LINES).then(|| format!("{} ({lines} lines)", shown(path)))
        })
        .collect();
    assert!(
        too_long.is_empty(),
        "split these below {MAX_LINES} lines: {too_long:#?}"
    );
}
