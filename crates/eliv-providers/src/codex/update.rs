use crate::util::strip_ansi;
use eliv_core::SpawnSpec;

pub(super) fn is_npm_install(spec: &SpawnSpec) -> bool {
    spec.program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("codex.exe"))
        && spec.env.contains_key("CODEX_MANAGED_BY_NPM")
        && spec.env.contains_key("CODEX_MANAGED_PACKAGE_ROOT")
}

pub(super) fn npm_cleanup_warning(output: &[u8]) -> Option<String> {
    let text = strip_ansi(&String::from_utf8_lossy(output)).to_ascii_lowercase();
    let cleanup = text.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("npm")
            && matches!(words.next(), Some("warn" | "warn!"))
            && words.next() == Some("cleanup")
    });
    if !cleanup {
        return None;
    }
    let message = if text.contains("eperm") && text.contains("codex.exe") {
        "npm could not remove the previous codex.exe. A running Codex session may still be using it. Restart open sessions when ready."
    } else {
        "npm could not remove some old files. Check the update output for details."
    };
    Some(message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HarnessProvider, all_providers, codex::CodexProvider};
    use eliv_core::{HarnessKind, config::ProfileConfig};

    #[test]
    fn only_npm_managed_windows_codex_needs_a_copy() {
        let profile = ProfileConfig::starter_for(HarnessKind::Codex);
        let (mut spec, _) = CodexProvider
            .build_update_spec(&profile, std::path::Path::new("."))
            .unwrap();
        spec.program = "codex.exe".into();
        spec.env.clear();
        assert!(!is_npm_install(&spec));
        spec.env
            .insert("CODEX_MANAGED_PACKAGE_ROOT".into(), "pkg".into());
        spec.env.insert("CODEX_MANAGED_BY_PNPM".into(), "1".into());
        assert!(!is_npm_install(&spec));
        spec.env.remove("CODEX_MANAGED_BY_PNPM");
        spec.env.insert("CODEX_MANAGED_BY_NPM".into(), "1".into());
        assert!(is_npm_install(&spec));
        for provider in all_providers() {
            assert_eq!(
                provider.stage_update_binary(&spec),
                cfg!(windows) && provider.kind() == HarnessKind::Codex
            );
        }
    }

    #[test]
    fn detects_colored_npm_cleanup_warnings_without_matching_other_output() {
        let output = b"\x1b[32mnpm\x1b[0m \x1b[33mwarn\x1b[0m \x1b[34mcleanup\x1b[0m Failed to remove some directories\r\nnpm warn cleanup EPERM: unlink 'old\\codex.exe'\r\nUpdate ran successfully!";
        for provider in all_providers() {
            assert_eq!(
                provider.update_warning(output).is_some(),
                provider.kind() == HarnessKind::Codex
            );
        }
        assert!(npm_cleanup_warning(output).unwrap().contains("codex.exe"));
        assert!(npm_cleanup_warning(b"npm WARN! cleanup failed").is_some());
        assert!(npm_cleanup_warning(b"npm warn deprecated x\nUpdate ran successfully!").is_none());
        assert!(npm_cleanup_warning(b"updating codex.exe\ncleanup complete").is_none());
    }
}
