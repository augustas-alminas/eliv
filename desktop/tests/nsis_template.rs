//! Regression tests for the custom Windows NSIS installer template and hooks.
//!
//! `desktop/nsis/installer.nsi` is rendered by Tauri's Handlebars pass before `makensis` compiles
//! it, so template-time vs. compile-time vs. runtime substitutions must stay strictly separated.

const INSTALLER_NSI: &str = include_str!("../nsis/installer.nsi");
const HOOKS_NSH: &str = include_str!("../nsis/hooks.nsh");

fn non_comment_lines(src: &str) -> impl Iterator<Item = &str> {
    src.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(';') && !line.starts_with('#'))
}

#[test]
fn installer_scripts_avoid_blocked_plugins_and_powershell() {
    for (name, src) in [("installer.nsi", INSTALLER_NSI), ("hooks.nsh", HOOKS_NSH)] {
        for line in non_comment_lines(src) {
            let lower = line.to_ascii_lowercase();
            assert!(
                !lower.contains("nsis_tauri_utils"),
                "{name} must not reference nsis_tauri_utils: {line}"
            );
            assert!(
                !lower.contains("nsexec"),
                "{name} must not reference nsExec: {line}"
            );
            assert!(
                !lower.contains("powershell"),
                "{name} must not invoke PowerShell: {line}"
            );
        }
    }
}

#[test]
fn product_name_placeholder_survives_handlebars_rendering() {
    // Simulate Tauri's Handlebars expansion of `{{product_name}}` -> `"ELIV"`.
    let rendered = INSTALLER_NSI.replace("{{product_name}}", "ELIV");

    // Verify the NSIS define pair stays untouched by Handlebars and expands to `{{product_name}}`.
    assert!(
        rendered.contains(r#"!define ELIV_LBRACE "{""#),
        "ELIV_LBRACE define must survive Handlebars rendering"
    );
    assert!(
        rendered.contains(
            r#"!define ELIV_PRODUCT_PLACEHOLDER "${ELIV_LBRACE}${ELIV_LBRACE}product_name}}""#
        ),
        "ELIV_PRODUCT_PLACEHOLDER define must survive Handlebars rendering"
    );
    let expanded_placeholder =
        "${ELIV_LBRACE}${ELIV_LBRACE}product_name}}".replace("${ELIV_LBRACE}", "{");
    assert_eq!(expanded_placeholder, "{{product_name}}");

    // Every ElivStrReplace invocation must search for `${ELIV_PRODUCT_PLACEHOLDER}`, never an
    // expanded product name or raw `{{product_name}}`.
    let replace_lines: Vec<&str> = non_comment_lines(&rendered)
        .filter(|line| line.contains("!insertmacro ElivStrReplace"))
        .collect();
    assert!(
        replace_lines.len() >= 5,
        "expected at least 5 ElivStrReplace calls (3 initial + 2 permission-denied paths), got {}",
        replace_lines.len()
    );
    for line in &replace_lines {
        assert!(
            line.contains(r#""${ELIV_PRODUCT_PLACEHOLDER}""#),
            "ElivStrReplace must use ELIV_PRODUCT_PLACEHOLDER: {line}"
        );
        assert!(
            !line.contains(r#""ELIV""#),
            "Handlebars expanded the placeholder needle inside ElivStrReplace: {line}"
        );
    }

    for key in [
        "$(appRunning)",
        "$(appRunningOkKill)",
        "$(failedToKillApp)",
        "$(noPermissionToCloseApp)",
    ] {
        assert!(
            replace_lines.iter().any(|line| line.contains(key)),
            "missing ElivStrReplace call for Tauri language string {key}"
        );
    }
}

#[test]
fn handlebars_directives_and_nsis_macros_are_balanced() {
    let mut if_depth = 0usize;
    let mut each_depth = 0usize;

    for (idx, line) in INSTALLER_NSI.lines().enumerate() {
        let line_no = idx + 1;
        if_depth += line.matches("{{#if ").count();
        let if_closes = line.matches("{{/if}}").count();
        assert!(
            if_depth >= if_closes,
            "unmatched {{{{/if}}}} at installer.nsi:{line_no}"
        );
        if_depth -= if_closes;

        each_depth += line.matches("{{#each ").count();
        let each_closes = line.matches("{{/each}}").count();
        assert!(
            each_depth >= each_closes,
            "unmatched {{{{/each}}}} at installer.nsi:{line_no}"
        );
        each_depth -= each_closes;

        // A single backslash directly before `{{` is treated as a Handlebars escape and eats the
        // Windows path separator; literal backslashes before `{{` must be doubled (`\\{{`).
        let bytes = line.as_bytes();
        let mut i = 0;
        while i + 2 < bytes.len() {
            if bytes[i] == b'\\' && bytes[i + 1] == b'{' && bytes[i + 2] == b'{' {
                let mut slash_count = 0usize;
                let mut back = i;
                loop {
                    if bytes[back] == b'\\' {
                        slash_count += 1;
                        if back == 0 {
                            break;
                        }
                        back -= 1;
                    } else {
                        break;
                    }
                }
                assert_eq!(
                    slash_count % 2,
                    0,
                    "odd number of backslashes before '{{{{' at installer.nsi:{line_no}: {line}"
                );
            }
            i += 1;
        }
    }

    assert_eq!(
        if_depth, 0,
        "unclosed Handlebars #if block in installer.nsi"
    );
    assert_eq!(
        each_depth, 0,
        "unclosed Handlebars #each block in installer.nsi"
    );

    let macro_opens = non_comment_lines(INSTALLER_NSI)
        .filter(|line| line.starts_with("!macro "))
        .count();
    let macro_closes = non_comment_lines(INSTALLER_NSI)
        .filter(|line| *line == "!macroend")
        .count();
    assert_eq!(macro_opens, macro_closes, "unbalanced !macro / !macroend");

    let unique_defs = non_comment_lines(INSTALLER_NSI)
        .filter(|line| line.starts_with("!define UniqueID "))
        .count();
    let unique_undefs = non_comment_lines(INSTALLER_NSI)
        .filter(|line| *line == "!undef UniqueID")
        .count();
    assert_eq!(
        unique_defs, unique_undefs,
        "unbalanced !define UniqueID / !undef UniqueID"
    );
}

#[test]
fn restart_manager_check_hardens_update_race_and_external_binaries() {
    // RmGetList must pass DWORD session handle (`i R0`) and zero-initialize all out/in-out slots
    // using valid NSIS System syntax (`*i 0 r1`, NOT `*i 0 .r1` which discards outputs).
    let rm_get_list_calls: Vec<&str> = non_comment_lines(INSTALLER_NSI)
        .filter(|line| line.contains("RSTRTMGR::RmGetList("))
        .collect();
    assert_eq!(
        rm_get_list_calls.len(),
        1,
        "RmGetList should live in the fresh-session ElivRmStartAndQuery helper"
    );
    assert!(
        rm_get_list_calls[0]
            .contains("RSTRTMGR::RmGetList(i R0, *i 0 r1, *i 0 r2, p 0, *i 0 r3) i .r0"),
        "RmGetList call must zero-initialize pointers and capture outputs: {}",
        rm_get_list_calls[0]
    );

    assert!(
        INSTALLER_NSI.contains("RSTRTMGR::RmShutdown(i R0, i ${RmForceShutdown}, p 0) i .r0"),
        "RmShutdown must pass DWORD session handle (i R0)"
    );

    // ElivRmStartAndQuery must register sibling external binaries on every fresh session.
    let query_start = INSTALLER_NSI
        .find("!macro ElivRmStartAndQuery")
        .expect("ElivRmStartAndQuery macro must exist");
    let query_end = INSTALLER_NSI[query_start..]
        .find("!macroend")
        .map(|offset| query_start + offset)
        .expect("ElivRmStartAndQuery macro must end");
    let query_macro = &INSTALLER_NSI[query_start..query_end];
    assert!(
        query_macro
            .contains(r#"!insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\\{{this}}""#),
        "ElivRmStartAndQuery must register sibling external binaries in Restart Manager"
    );

    // Check that ElivCheckIfAppIsRunning polls fresh sessions in both the update wait and post-shutdown loops.
    let macro_start = INSTALLER_NSI
        .find("!macro ElivCheckIfAppIsRunning")
        .expect("ElivCheckIfAppIsRunning macro must exist");
    let macro_end = INSTALLER_NSI[macro_start..]
        .find("!macroend")
        .map(|offset| macro_start + offset)
        .expect("ElivCheckIfAppIsRunning macro must end");
    let check_macro = &INSTALLER_NSI[macro_start..macro_end];

    let fresh_query_calls = non_comment_lines(check_macro)
        .filter(|line| line.contains("!insertmacro ElivRmStartAndQuery"))
        .count();
    assert_eq!(
        fresh_query_calls, 2,
        "ElivCheckIfAppIsRunning must open a fresh Restart Manager session in both poll loops"
    );
    assert!(
        check_macro.contains("${If} $UpdateMode = 1"),
        "ElivCheckIfAppIsRunning must poll while waiting for the exiting app in /UPDATE mode"
    );
    assert!(
        check_macro.contains("Sleep ${ELIV_RM_POLL_INTERVAL_MS}"),
        "ElivCheckIfAppIsRunning must sleep between Restart Manager polls"
    );
    assert!(
        check_macro.contains(r#"!insertmacro ElivWaitForFileUnlocked "${executablePath}""#),
        "ElivCheckIfAppIsRunning must verify main executable unlock before returning"
    );
    assert!(
        check_macro.contains(r#"!insertmacro ElivWaitForFileUnlocked "$INSTDIR\\{{this}}""#),
        "ElivCheckIfAppIsRunning must verify external binary unlock before returning"
    );

    // Uninstall must check running apps -> run pre-uninstall PATH hook -> wait for unlock -> delete.
    let uninstall_start = INSTALLER_NSI
        .find("Section Uninstall")
        .expect("Section Uninstall must exist");
    let uninstall_section = &INSTALLER_NSI[uninstall_start..];
    let pos_check = uninstall_section
        .find("!insertmacro ElivCheckIfAppIsRunning")
        .expect("Section Uninstall must call ElivCheckIfAppIsRunning");
    let pos_hook = uninstall_section
        .find("!insertmacro NSIS_HOOK_PREUNINSTALL")
        .expect("Section Uninstall must call NSIS_HOOK_PREUNINSTALL");
    let pos_unlock = uninstall_section
        .find(r#"!insertmacro ElivWaitForFileUnlocked "$INSTDIR\${MAINBINARYNAME}.exe""#)
        .expect("Section Uninstall must wait for binary unlock after pre-uninstall hook");
    let pos_delete = uninstall_section
        .find(r#"Delete "$INSTDIR\${MAINBINARYNAME}.exe""#)
        .expect("Section Uninstall must delete main binary");
    assert!(
        pos_check < pos_hook && pos_hook < pos_unlock && pos_unlock < pos_delete,
        "Section Uninstall ordering must be: check running -> pre-uninstall hook -> wait unlock -> delete"
    );
}
