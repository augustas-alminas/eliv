use eliv_core::error::Result;
use std::path::{Path, PathBuf};
use std::process::Command;

const BLOCK_START: &str = "# eliv-managed";
const BLOCK_END: &str = "# /eliv-managed";

/// Locates `<gitdir>/info/exclude` for both regular git repos and git worktrees.
pub fn resolve_git_exclude(project_root: &Path) -> Option<PathBuf> {
    let dot_git = project_root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git.join("info").join("exclude"));
    }
    if dot_git.is_file() {
        let raw = std::fs::read_to_string(&dot_git).ok()?;
        let gitdir = raw.trim().strip_prefix("gitdir:")?.trim();
        let resolved = if Path::new(gitdir).is_absolute() {
            PathBuf::from(gitdir)
        } else {
            project_root.join(gitdir)
        };
        return Some(resolved.join("info").join("exclude"));
    }
    None
}

/// Checks whether `rel_path` is tracked by git inside `project_root`.
pub fn is_git_tracked(project_root: &Path, rel_path: &str) -> bool {
    if resolve_git_exclude(project_root).is_none() {
        return false;
    }
    Command::new("git")
        .args(["ls-files", "--error-unmatch", rel_path])
        .current_dir(project_root)
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Adds `rel_path` inside ELIV's local-only `# eliv-managed` block in `.git/info/exclude`.
pub fn ensure_excluded(project_root: &Path, rel_path: &str) -> Result<bool> {
    let Some(exclude_path) = resolve_git_exclude(project_root) else {
        return Ok(false);
    };
    if is_git_tracked(project_root, rel_path) {
        return Ok(false);
    }

    let existing = if exclude_path.is_file() {
        std::fs::read_to_string(&exclude_path)?
    } else {
        String::new()
    };

    let (before, mut entries, after) = split_managed_block(&existing);
    if !entries.iter().any(|line| line == rel_path) {
        entries.push(rel_path.to_string());
    }

    if let Some(parent) = exclude_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&exclude_path, join_managed_block(&before, &entries, &after))?;
    Ok(true)
}

/// Removes `rel_path` from ELIV's `# eliv-managed` block in `.git/info/exclude`, removing the block if empty.
pub fn remove_excluded(project_root: &Path, rel_path: &str) -> Result<()> {
    let Some(exclude_path) = resolve_git_exclude(project_root) else {
        return Ok(());
    };
    if !exclude_path.is_file() {
        return Ok(());
    }

    let existing = std::fs::read_to_string(&exclude_path)?;
    if !existing.contains(BLOCK_START) {
        return Ok(());
    }

    let (before, mut entries, after) = split_managed_block(&existing);
    entries.retain(|line| line != rel_path);
    std::fs::write(&exclude_path, join_managed_block(&before, &entries, &after))?;
    Ok(())
}

fn split_managed_block(content: &str) -> (String, Vec<String>, String) {
    let mut before = Vec::new();
    let mut managed = Vec::new();
    let mut after = Vec::new();
    let mut state = 0u8;

    for line in content.lines() {
        let trimmed = line.trim();
        if state == 0 && trimmed == BLOCK_START {
            state = 1;
            continue;
        }
        if state == 1 && trimmed == BLOCK_END {
            state = 2;
            continue;
        }
        match state {
            0 => before.push(line.to_string()),
            1 => {
                if !trimmed.is_empty() {
                    managed.push(trimmed.to_string());
                }
            }
            _ => after.push(line.to_string()),
        }
    }

    (before.join("\n"), managed, after.join("\n"))
}

fn join_managed_block(before: &str, entries: &[String], after: &str) -> String {
    let mut sections = Vec::new();
    let b = before.trim_end_matches('\n');
    if !b.is_empty() {
        sections.push(b.to_string());
    }
    if !entries.is_empty() {
        let mut block = String::from(BLOCK_START);
        block.push('\n');
        for entry in entries {
            block.push_str(entry);
            block.push('\n');
        }
        block.push_str(BLOCK_END);
        sections.push(block);
    }
    let a = after.trim_start_matches('\n').trim_end_matches('\n');
    if !a.is_empty() {
        sections.push(a.to_string());
    }
    if sections.is_empty() {
        String::new()
    } else {
        format!("{}\n", sections.join("\n\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_exclude_block_adds_and_removes_cleanly() {
        let dir = std::env::temp_dir().join(format!("eliv-git-ex-{}", uuid::Uuid::new_v4()));
        let info = dir.join(".git").join("info");
        std::fs::create_dir_all(&info).unwrap();
        let exclude = info.join("exclude");
        std::fs::write(&exclude, "# user rules\n*.local\n").unwrap();

        assert!(ensure_excluded(&dir, ".agents/hooks.json").unwrap());
        let after_add = std::fs::read_to_string(&exclude).unwrap();
        assert!(after_add.contains("*.local"));
        assert!(after_add.contains("# eliv-managed"));
        assert!(after_add.contains(".agents/hooks.json"));

        remove_excluded(&dir, ".agents/hooks.json").unwrap();
        let after_remove = std::fs::read_to_string(&exclude).unwrap();
        assert!(after_remove.contains("*.local"));
        assert!(!after_remove.contains("# eliv-managed"));
        assert!(!after_remove.contains(".agents/hooks.json"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
