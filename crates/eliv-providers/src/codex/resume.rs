//! Codex CLI `resume` argument adjustments.
//!
//! `codex resume` rejects `--add-dir` (`Error: Cannot confirm --add-dir in the current
//! workspace before resuming.`), while accepting the same writable roots via
//! `-c sandbox_workspace_write.writable_roots=[...]`. We rewrite `--add-dir` only on
//! resume and merge any roots already configured in `$CODEX_HOME/config.toml` (or an
//! explicit `-c` override) so existing user config is preserved without writing to it.

use crate::SessionContext;
use crate::context::discovery::path_key;
use eliv_core::config::{ProfileConfig, expand_tilde};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const WRITABLE_ROOTS_KEY: &str = "sandbox_workspace_write.writable_roots";

pub(super) fn codex_home_for(profile: &ProfileConfig, ctx: &SessionContext<'_>) -> Option<PathBuf> {
    let from_project = ctx
        .project_env
        .iter()
        .find(|(k, _)| {
            *k == "CODEX_HOME" || (cfg!(windows) && k.eq_ignore_ascii_case("CODEX_HOME"))
        })
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(expand_tilde(v)));
    let home = from_project.or_else(|| super::history::home(Some(profile)))?;
    Some(if home.is_absolute() {
        home
    } else {
        ctx.cwd.join(home)
    })
}

/// Strip `--add-dir` flags (before `--`) and re-emit them as a single merged
/// `-c sandbox_workspace_write.writable_roots=[...]` override.
/// Leaves `raw_args` untouched when no `--add-dir` flag is present before `--`.
pub(super) fn rewrite_add_dirs(
    raw_args: &[&str],
    codex_home: Option<&Path>,
    cwd: &Path,
) -> Vec<String> {
    let mut add_dirs = Vec::new();
    let mut config_profile: Option<String> = None;
    let mut cli_writable_roots: Option<Vec<String>> = None;
    let mut filtered_indices = Vec::with_capacity(raw_args.len());
    let mut trailing_start: Option<usize> = None;

    let mut i = 0;
    while i < raw_args.len() {
        let arg = raw_args[i];
        if arg == "--" {
            trailing_start = Some(i);
            break;
        }
        if arg == "--add-dir" {
            if let Some(dir) = raw_args.get(i + 1) {
                add_dirs.push((*dir).to_owned());
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(dir) = arg.strip_prefix("--add-dir=") {
            add_dirs.push(dir.to_owned());
            i += 1;
            continue;
        }
        if arg == "-p" || arg == "--profile" {
            filtered_indices.push(i);
            if let Some(name) = raw_args.get(i + 1) {
                config_profile = Some((*name).to_owned());
                filtered_indices.push(i + 1);
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(name) = arg
            .strip_prefix("--profile=")
            .or_else(|| {
                (arg.starts_with("-p") && arg.len() > 2 && !arg.starts_with("--"))
                    .then(|| &arg[2..])
            })
        {
            config_profile = Some(name.to_owned());
            filtered_indices.push(i);
            i += 1;
            continue;
        }
        if arg == "-c" || arg == "--config" {
            if let Some(val) = raw_args.get(i + 1)
                && let Some(rhs) = config_key_value(val, WRITABLE_ROOTS_KEY)
                && let Some(parsed) = parse_toml_string_array(rhs)
            {
                cli_writable_roots = Some(parsed);
                i += 2;
                continue;
            }
            filtered_indices.push(i);
            if i + 1 < raw_args.len() {
                filtered_indices.push(i + 1);
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(val) = arg.strip_prefix("--config=").or_else(|| {
            (arg.starts_with("-c") && arg.len() > 2 && !arg.starts_with("--")).then(|| &arg[2..])
        }) && let Some(rhs) = config_key_value(val, WRITABLE_ROOTS_KEY)
            && let Some(parsed) = parse_toml_string_array(rhs)
        {
            cli_writable_roots = Some(parsed);
            i += 1;
            continue;
        }

        filtered_indices.push(i);
        i += 1;
    }

    if add_dirs.is_empty() {
        return raw_args.iter().map(|s| (*s).to_owned()).collect();
    }

    let mut out: Vec<String> = filtered_indices
        .into_iter()
        .map(|idx| raw_args[idx].to_owned())
        .collect();

    let base_roots = match cli_writable_roots {
        Some(roots) => roots,
        None => codex_home
            .map(|dir| read_config_writable_roots(dir, config_profile.as_deref()))
            .unwrap_or_default(),
    };

    let mut merged = Vec::with_capacity(base_roots.len() + add_dirs.len());
    let mut seen = HashSet::new();
    for root in base_roots.into_iter().chain(add_dirs) {
        if root.trim().is_empty() {
            continue;
        }
        let key = dedup_key(&root, cwd);
        if seen.insert(key) {
            merged.push(root);
        }
    }

    if !merged.is_empty() {
        let array = toml::Value::Array(merged.into_iter().map(toml::Value::String).collect());
        out.push("-c".into());
        out.push(format!("{WRITABLE_ROOTS_KEY}={array}"));
    }

    if let Some(start) = trailing_start {
        out.extend(raw_args[start..].iter().map(|s| (*s).to_owned()));
    }

    out
}

fn dedup_key(raw: &str, cwd: &Path) -> String {
    let path = Path::new(raw);
    if path.is_absolute() {
        path_key(raw)
    } else {
        path_key(&cwd.join(path).to_string_lossy())
    }
}

pub(super) fn config_key_value<'a>(raw: &'a str, target: &str) -> Option<&'a str> {
    let (key, value) = raw.trim_start_matches('=').split_once('=')?;
    let normalized = key
        .split('.')
        .map(|part| part.trim().trim_matches(['"', '\'']))
        .collect::<Vec<_>>()
        .join(".");
    (normalized == target).then_some(value.trim())
}

fn parse_toml_string_array(raw: &str) -> Option<Vec<String>> {
    let wrapped = format!("v = {raw}");
    let doc: toml::Value = toml::from_str(&wrapped).ok()?;
    let arr = doc.get("v")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(item.as_str()?.to_owned());
    }
    Some(out)
}

fn read_config_writable_roots(codex_home: &Path, config_profile: Option<&str>) -> Vec<String> {
    let mut roots = Vec::new();
    if let Ok(text) = std::fs::read_to_string(codex_home.join("config.toml"))
        && let Ok(doc) = toml::from_str::<toml::Value>(&text)
    {
        if let Some(base) = extract_table_writable_roots(&doc) {
            roots = base;
        }
        if let Some(name) = config_profile
            && let Some(prof_table) = doc
                .get("profiles")
                .and_then(toml::Value::as_table)
                .and_then(|t| t.get(name))
            && let Some(prof_roots) = extract_table_writable_roots(prof_table)
        {
            roots = prof_roots;
        }
    }
    if let Some(name) = config_profile
        && is_safe_profile_filename(name)
        && let Ok(text) = std::fs::read_to_string(codex_home.join(format!("{name}.config.toml")))
        && let Ok(doc) = toml::from_str::<toml::Value>(&text)
        && let Some(layer_roots) = extract_table_writable_roots(&doc)
    {
        roots = layer_roots;
    }
    roots
}

fn extract_table_writable_roots(table: &toml::Value) -> Option<Vec<String>> {
    let arr = table
        .get("sandbox_workspace_write")?
        .get("writable_roots")?
        .as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
    )
}

fn is_safe_profile_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
}
