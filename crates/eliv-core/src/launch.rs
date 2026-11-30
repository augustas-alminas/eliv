//! Per-project launch settings (`docs/providers.md` §1.2): extra launch arguments per harness and environment
//! variables, layered over a profile's own.

use std::collections::BTreeMap;

/// ELIV sets `ELIV_*` variables itself (`ELIV_URL`, `ELIV_SESSION_ID`, `ELIV_DELEGATED`, ...), so a project cannot.
pub fn is_reserved_env_key(key: &str) -> bool {
    key.get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("ELIV_"))
}

/// Whether two environment variable names refer to the same variable on this platform (Windows ignores case).
pub fn same_env_key(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Sets every `overlay` variable on `env`. On Windows a variable that differs only by case is replaced, so the child
/// never gets two spellings of one name (`Path` and `PATH`).
pub fn overlay_env(
    env: &mut BTreeMap<String, String>,
    overlay: impl IntoIterator<Item = (String, String)>,
) {
    for (key, value) in overlay {
        env.retain(|existing, _| !same_env_key(existing, &key));
        env.insert(key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_keys_are_eliv_prefixed_in_any_case() {
        assert!(is_reserved_env_key("ELIV_URL"));
        assert!(is_reserved_env_key("eliv_session_id"));
        assert!(!is_reserved_env_key("ELIV"));
        assert!(!is_reserved_env_key("MY_ELIV_URL"));
        assert!(!is_reserved_env_key("ÉLIV_X"));
    }

    #[test]
    fn overlay_replaces_values_and_case_variants_on_windows() {
        let mut env = BTreeMap::from([
            ("Path".to_string(), "/profile/bin".to_string()),
            ("KEEP".to_string(), "1".to_string()),
        ]);
        overlay_env(
            &mut env,
            [
                ("PATH".to_string(), "/project/bin".to_string()),
                ("KEEP".to_string(), "2".to_string()),
            ],
        );
        assert_eq!(env.get("PATH").map(String::as_str), Some("/project/bin"));
        assert_eq!(env.get("KEEP").map(String::as_str), Some("2"));
        assert_eq!(env.contains_key("Path"), !cfg!(windows));
    }
}
