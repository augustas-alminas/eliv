use anyhow::Result;
use clap::ValueEnum;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum UserPathAction {
    Add,
    Remove,
}

fn normalized_entry(entry: &str) -> String {
    entry.trim().trim_end_matches('\\').to_lowercase()
}

/// Returns the updated semicolon-delimited PATH string when `dir` is added,
/// or `None` if `dir` is blank or already present (case- and trailing-backslash-insensitive).
pub(crate) fn add_dir_to_path(current: &str, dir: &str) -> Option<String> {
    let target = dir.trim().trim_end_matches('\\');
    if target.is_empty() {
        return None;
    }
    let target_key = target.to_lowercase();
    let mut parts: Vec<&str> = current
        .split(';')
        .filter(|part| !part.trim().is_empty())
        .collect();
    if parts
        .iter()
        .any(|part| normalized_entry(part) == target_key)
    {
        return None;
    }
    parts.push(target);
    Some(parts.join(";"))
}

/// Returns the updated semicolon-delimited PATH string when `dir` is removed,
/// or `None` if `dir` is blank or not present (case- and trailing-backslash-insensitive).
pub(crate) fn remove_dir_from_path(current: &str, dir: &str) -> Option<String> {
    let target = dir.trim().trim_end_matches('\\');
    if target.is_empty() {
        return None;
    }
    let target_key = target.to_lowercase();
    let mut removed = false;
    let mut kept = Vec::new();
    for part in current.split(';').filter(|part| !part.trim().is_empty()) {
        if normalized_entry(part) == target_key {
            removed = true;
        } else {
            kept.push(part);
        }
    }
    if !removed {
        return None;
    }
    Some(kept.join(";"))
}

/// Updates `HKCU\Environment\Path` without expanding `%VAR%` placeholders or truncating long values.
/// Returns `Ok(true)` if the registry value was modified, `Ok(false)` if unchanged.
#[cfg(windows)]
pub(crate) fn apply(action: UserPathAction, dir: &Path) -> Result<bool> {
    apply_at_subkey("Environment", action, dir)
}

#[cfg(not(windows))]
pub(crate) fn apply(_action: UserPathAction, _dir: &Path) -> Result<bool> {
    Ok(false)
}

#[cfg(windows)]
fn apply_at_subkey(subkey: &str, action: UserPathAction, dir: &Path) -> Result<bool> {
    use anyhow::{Context, bail};
    use std::ptr;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
        REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW,
    };

    struct RegKeyGuard(HKEY);
    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` was opened/created via RegOpenKeyExW / RegCreateKeyExW.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn to_wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let Some(dir_str) = dir.to_str() else {
        bail!("install directory is not valid UTF-8");
    };

    let subkey_wide = to_wide_nul(subkey);
    let mut hkey: HKEY = ptr::null_mut();
    let open_status = match action {
        UserPathAction::Add => {
            // SAFETY: Valid pointers to NUL-terminated UTF-16 subkey and output HKEY.
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey_wide.as_ptr(),
                    0,
                    ptr::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_READ | KEY_WRITE,
                    ptr::null(),
                    &mut hkey,
                    ptr::null_mut(),
                )
            }
        }
        UserPathAction::Remove => {
            // SAFETY: Valid pointers to NUL-terminated UTF-16 subkey and output HKEY.
            unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    subkey_wide.as_ptr(),
                    0,
                    KEY_READ | KEY_WRITE,
                    &mut hkey,
                )
            }
        }
    };

    if open_status == ERROR_FILE_NOT_FOUND && action == UserPathAction::Remove {
        return Ok(false);
    }
    if open_status != ERROR_SUCCESS {
        bail!("failed to open HKCU\\{subkey} (win32 error {open_status})");
    }
    let _guard = RegKeyGuard(hkey);

    let value_name = to_wide_nul("Path");
    let mut value_type: REG_VALUE_TYPE = REG_EXPAND_SZ;
    let mut byte_len: u32 = 0;

    // SAFETY: Querying size only (`lpData` is NULL); `RegQueryValueExW` never expands `%VAR%`.
    let query_size = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            ptr::null(),
            &mut value_type,
            ptr::null_mut(),
            &mut byte_len,
        )
    };

    let (current, preserve_type) = match query_size {
        ERROR_FILE_NOT_FOUND => match action {
            UserPathAction::Remove => return Ok(false),
            UserPathAction::Add => (String::new(), REG_EXPAND_SZ),
        },
        ERROR_SUCCESS => {
            if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
                bail!("unexpected HKCU\\{subkey}\\Path registry type {value_type}");
            }
            let mut raw = String::new();
            if byte_len > 0 {
                let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
                let mut attempts = 0;
                loop {
                    let mut len = u32::try_from(buf.len() * 2)
                        .context("HKCU Path buffer exceeds u32 byte length")?;
                    // SAFETY: `buf` has `len` writable bytes.
                    let status = unsafe {
                        RegQueryValueExW(
                            hkey,
                            value_name.as_ptr(),
                            ptr::null(),
                            &mut value_type,
                            buf.as_mut_ptr().cast(),
                            &mut len,
                        )
                    };
                    if status == ERROR_MORE_DATA && attempts < 3 {
                        attempts += 1;
                        buf.resize((len as usize).div_ceil(2), 0);
                        continue;
                    }
                    if status != ERROR_SUCCESS {
                        bail!("failed to read HKCU\\{subkey}\\Path (win32 error {status})");
                    }
                    let u16_count = (len as usize) / 2;
                    let slice = &buf[..u16_count.min(buf.len())];
                    let trimmed = match slice.iter().rposition(|&c| c != 0) {
                        Some(last) => &slice[..=last],
                        None => &[],
                    };
                    raw =
                        String::from_utf16(trimmed).context("HKCU Path contains invalid UTF-16")?;
                    break;
                }
            }
            (raw, value_type)
        }
        other => bail!("failed to query HKCU\\{subkey}\\Path (win32 error {other})"),
    };

    let updated = match action {
        UserPathAction::Add => add_dir_to_path(&current, dir_str),
        UserPathAction::Remove => remove_dir_from_path(&current, dir_str),
    };
    let Some(updated) = updated else {
        return Ok(false);
    };

    let encoded = to_wide_nul(&updated);
    let encoded_bytes =
        u32::try_from(encoded.len() * 2).context("updated Path exceeds u32 byte length")?;
    // SAFETY: `encoded` is a valid NUL-terminated UTF-16 slice of `encoded_bytes` bytes.
    let set_status = unsafe {
        RegSetValueExW(
            hkey,
            value_name.as_ptr(),
            0,
            preserve_type,
            encoded.as_ptr().cast(),
            encoded_bytes,
        )
    };
    if set_status != ERROR_SUCCESS {
        bail!("failed to write HKCU\\{subkey}\\Path (win32 error {set_status})");
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_dir_appends_preserves_env_vars_and_deduplicates_case_insensitively() {
        let existing = r"%USERPROFILE%\.cargo\bin;C:\Tools\Bin";
        let added = add_dir_to_path(existing, r"C:\Users\Dev\AppData\Local\Programs\ELIV\")
            .expect("should add new dir");
        assert_eq!(
            added,
            r"%USERPROFILE%\.cargo\bin;C:\Tools\Bin;C:\Users\Dev\AppData\Local\Programs\ELIV"
        );

        assert_eq!(
            add_dir_to_path(&added, r"c:\users\dev\appdata\local\programs\eliv"),
            None
        );
        assert_eq!(
            add_dir_to_path(&added, r"C:\Users\Dev\AppData\Local\Programs\ELIV\"),
            None
        );
    }

    #[test]
    fn remove_dir_strips_matching_entry_and_leaves_others_untouched() {
        let existing = r"%USERPROFILE%\bin;C:\Users\Dev\AppData\Local\Programs\ELIV\;C:\Tools";
        let removed = remove_dir_from_path(existing, r"c:\users\dev\appdata\local\programs\eliv")
            .expect("should remove matching dir");
        assert_eq!(removed, r"%USERPROFILE%\bin;C:\Tools");
        assert_eq!(remove_dir_from_path(&removed, r"C:\NonExistent"), None);
    }

    #[test]
    fn handles_paths_longer_than_nsis_1024_char_limit() {
        let long_existing = (0..60)
            .map(|i| format!(r"C:\LongDirectoryNameForPathTesting\Segment{i:02}\bin"))
            .collect::<Vec<_>>()
            .join(";");
        assert!(long_existing.len() > 2048);

        let target = r"C:\Users\Dev\AppData\Local\Programs\ELIV";
        let added = add_dir_to_path(&long_existing, target).expect("should append");
        assert!(added.ends_with(target));
        assert!(added.len() > long_existing.len());

        let removed = remove_dir_from_path(&added, target).expect("should remove");
        assert_eq!(removed, long_existing);
    }

    #[cfg(windows)]
    #[test]
    fn registry_round_trip_preserves_expand_sz_and_long_values() {
        use std::path::PathBuf;
        use std::ptr;
        use uuid::Uuid;
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
            REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegQueryValueExW,
            RegSetValueExW,
        };

        let subkey = format!(r"Software\ELIV-Test-{}", Uuid::new_v4());
        let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();

        struct Cleanup(Vec<u16>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                unsafe {
                    RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr());
                }
            }
        }
        let _cleanup = Cleanup(subkey_wide.clone());

        let initial = (0..40)
            .map(|i| format!(r"%USERPROFILE%\ToolDir{i:02}\bin"))
            .collect::<Vec<_>>()
            .join(";");
        assert!(initial.len() > 1100);

        // Seed REG_EXPAND_SZ value with unexpanded %USERPROFILE% entries > 1024 chars.
        let path_name: Vec<u16> = "Path".encode_utf16().chain(std::iter::once(0)).collect();
        let initial_wide: Vec<u16> = initial.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut hkey: HKEY = ptr::null_mut();
            assert_eq!(
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey_wide.as_ptr(),
                    0,
                    ptr::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_READ | KEY_WRITE,
                    ptr::null(),
                    &mut hkey,
                    ptr::null_mut(),
                ),
                ERROR_SUCCESS
            );
            assert_eq!(
                RegSetValueExW(
                    hkey,
                    path_name.as_ptr(),
                    0,
                    REG_EXPAND_SZ,
                    initial_wide.as_ptr().cast(),
                    (initial_wide.len() * 2) as u32,
                ),
                ERROR_SUCCESS
            );
            RegCloseKey(hkey);
        }

        let target = PathBuf::from(r"C:\Users\Dev\AppData\Local\Programs\ELIV");
        assert!(apply_at_subkey(&subkey, UserPathAction::Add, &target).expect("add"));
        assert!(!apply_at_subkey(&subkey, UserPathAction::Add, &target).expect("idempotent add"));

        // Verify REG_EXPAND_SZ and unexpanded %USERPROFILE% were preserved verbatim.
        let (val_type, val_str) = unsafe {
            let mut hkey: HKEY = ptr::null_mut();
            assert_eq!(
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey_wide.as_ptr(),
                    0,
                    ptr::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_READ,
                    ptr::null(),
                    &mut hkey,
                    ptr::null_mut(),
                ),
                ERROR_SUCCESS
            );
            let mut ty: REG_VALUE_TYPE = 0;
            let mut len: u32 = 0;
            assert_eq!(
                RegQueryValueExW(
                    hkey,
                    path_name.as_ptr(),
                    ptr::null(),
                    &mut ty,
                    ptr::null_mut(),
                    &mut len
                ),
                ERROR_SUCCESS
            );
            let mut buf = vec![0u16; (len as usize).div_ceil(2)];
            assert_eq!(
                RegQueryValueExW(
                    hkey,
                    path_name.as_ptr(),
                    ptr::null(),
                    &mut ty,
                    buf.as_mut_ptr().cast(),
                    &mut len
                ),
                ERROR_SUCCESS
            );
            RegCloseKey(hkey);
            let count = (len as usize) / 2;
            let trimmed = buf[..count].strip_suffix(&[0]).unwrap_or(&buf[..count]);
            (ty, String::from_utf16(trimmed).expect("utf16"))
        };
        assert_eq!(val_type, REG_EXPAND_SZ);
        assert!(val_str.contains(r"%USERPROFILE%\ToolDir00\bin"));
        assert!(val_str.ends_with(r";C:\Users\Dev\AppData\Local\Programs\ELIV"));

        assert!(apply_at_subkey(&subkey, UserPathAction::Remove, &target).expect("remove"));
        assert!(
            !apply_at_subkey(&subkey, UserPathAction::Remove, &target).expect("idempotent remove")
        );
    }
}
