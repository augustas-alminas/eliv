//! Codex's apply_patch call can name several files. Share the extraction
//! between imported transcripts and live, incremental end-of-turn scans.
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;

pub fn patch_paths(input: &str) -> impl Iterator<Item = &str> {
    input.lines().filter_map(|line| {
        [
            "*** Update File: ",
            "*** Add File: ",
            "*** Delete File: ",
            "*** Move to: ",
        ]
        .into_iter()
        .find_map(|key| line.strip_prefix(key))
        .map(str::trim)
        .filter(|path| !path.is_empty())
    })
}

pub fn new_patch_paths(path: &Path, mut offset: u64) -> std::io::Result<(u64, BTreeSet<String>)> {
    let mut reader = BufReader::new(File::open(path)?);
    if offset > reader.get_ref().metadata()?.len() {
        offset = 0;
    }
    reader.seek(SeekFrom::Start(offset))?;
    let mut paths = BTreeSet::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if !line.ends_with(b"\n") {
            break;
        }
        offset += n as u64;
        let Ok(s) = std::str::from_utf8(&line) else {
            continue;
        };
        if !s.contains("apply_patch") {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(s) else {
            continue;
        };
        let p = &row["payload"];
        if row["type"] == "response_item" && p["name"] == "apply_patch" {
            if let Some(input) = p["input"].as_str() {
                paths.extend(patch_paths(input).map(String::from));
            } else if let Some(args) = p["arguments"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                && let Some(input) = args["input"].as_str().or_else(|| args["patch"].as_str())
            {
                paths.extend(patch_paths(input).map(String::from));
            }
        }
    }
    Ok((offset, paths))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incremental_scans_leave_incomplete_records_for_next_time() {
        let path = std::env::temp_dir().join(format!("eliv-{}.jsonl", uuid::Uuid::new_v4()));
        let row = serde_json::json!({"type":"response_item","payload":{"name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/foo.rs\n*** Move to: src/bar.rs\n+*** Add File: not a path\n*** Add File: my notes.md\n*** End Patch"}});
        std::fs::write(&path, row.to_string()).unwrap();
        assert_eq!(new_patch_paths(&path, 0).unwrap().0, 0);
        std::fs::write(&path, format!("{row}\n")).unwrap();
        let (offset, paths) = new_patch_paths(&path, 0).unwrap();
        assert_eq!(
            paths,
            BTreeSet::from([
                "src/foo.rs".into(),
                "src/bar.rs".into(),
                "my notes.md".into()
            ])
        );
        assert!(new_patch_paths(&path, offset).unwrap().1.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
