use eliv_core::config::normalize_path;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

pub const ACTIVE_EXTERNALLY_WINDOW_MS: i64 = 60_000;

pub fn file_mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn normalize_dir_for_compare(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    let mut s = stripped.replace('\\', "/");
    while s.len() > 1 && s.ends_with('/') {
        // Keep Windows drive root like "D:/" intact.
        if s.len() == 3 && s.as_bytes()[1] == b':' {
            break;
        }
        s.pop();
    }
    if cfg!(windows) || (s.len() >= 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':') {
        s.to_ascii_lowercase()
    } else {
        s
    }
}

/// Returns true if `candidate_cwd` is equal to `project_root` or sits inside it on a
/// path component boundary (case-insensitive for Windows paths).
pub fn path_matches_project(candidate_cwd: &str, project_root: &Path) -> bool {
    let root_norm = normalize_dir_for_compare(&normalize_path(project_root));
    let cand_norm = normalize_dir_for_compare(candidate_cwd);
    if root_norm.is_empty() || cand_norm.is_empty() {
        return false;
    }
    if cand_norm == root_norm {
        return true;
    }
    if root_norm.ends_with('/') {
        cand_norm.starts_with(&root_norm)
    } else {
        cand_norm
            .strip_prefix(&root_norm)
            .is_some_and(|rest| rest.starts_with('/'))
    }
}

/// Decodes a `file://` URI (e.g. `file:///C:/workspace/app`, `file:///c%3A/my%20repo`)
/// into a local filesystem path string.
pub fn decode_file_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let body = if let Some(rest) = trimmed.strip_prefix("file://localhost") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        rest
    } else {
        return Some(trimmed.to_string());
    };

    let decoded = percent_decode(body);
    let bytes = decoded.as_bytes();
    let path_str = if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        &decoded[1..]
    } else {
        decoded.as_str()
    };

    let mut out = path_str.to_string();
    if cfg!(windows) && out.len() >= 2 && out.as_bytes()[1] == b':' {
        out = out.replace('/', "\\");
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parses ISO-8601 / RFC3339 / SQLite datetime strings (e.g. `2026-05-10T09:00:00.100Z`
/// or `2026-05-10 09:30:00.1250000+00:00`) into Unix epoch milliseconds.
pub fn parse_timestamp_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(num) = s.parse::<i64>() {
        return Some(if num.abs() < 100_000_000_000 {
            num * 1000
        } else {
            num
        });
    }

    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    if !(b[10] == b'T' || b[10] == b't' || b[10] == b' ') {
        return None;
    }
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let minute: i64 = s.get(14..16)?.parse().ok()?;
    let second: i64 = s.get(17..19)?.parse().ok()?;

    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }

    let mut rest = &s[19..];
    let mut millis: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits_len = after_dot
            .bytes()
            .take_while(|c| c.is_ascii_digit())
            .count();
        let frac = &after_dot[..digits_len];
        if !frac.is_empty() {
            let mut scale = 100i64;
            for ch in frac.bytes().take(3) {
                millis += i64::from(ch - b'0') * scale;
                scale /= 10;
            }
        }
        rest = &after_dot[digits_len..];
    }

    let mut tz_offset_secs: i64 = 0;
    let rest = rest.trim();
    if !rest.is_empty() && !rest.eq_ignore_ascii_case("Z") {
        let sign = match rest.as_bytes()[0] {
            b'+' => 1i64,
            b'-' => -1i64,
            _ => return None,
        };
        let tz = &rest[1..];
        let (tz_h, tz_m) = if let Some((h, m)) = tz.split_once(':') {
            (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)
        } else if tz.len() == 4 {
            (tz[0..2].parse::<i64>().ok()?, tz[2..4].parse::<i64>().ok()?)
        } else if tz.len() == 2 {
            (tz.parse::<i64>().ok()?, 0)
        } else {
            return None;
        };
        tz_offset_secs = sign * (tz_h * 3600 + tz_m * 60);
    }

    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - tz_offset_secs;
    Some(secs * 1000 + millis)
}

/// Howard Hinnant's algorithm converting a proleptic Gregorian calendar date to days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(m);
    let d = u64::from(d);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Reads bounded head and tail line slices from a potentially multi-megabyte JSONL file
/// without loading the entire file into memory.
pub fn read_head_and_tail_lines(
    path: &Path,
    head_bytes: usize,
    tail_bytes: usize,
) -> std::io::Result<(Vec<String>, Vec<String>)> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok((Vec::new(), Vec::new()));
    }

    if len <= (head_bytes + tail_bytes) as u64 {
        let mut buf = Vec::with_capacity(len as usize);
        file.read_to_end(&mut buf)?;
        let text = String::from_utf8_lossy(&buf);
        let lines = text
            .lines()
            .map(str::trim_end_matches_cr)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        return Ok((lines, Vec::new()));
    }

    let mut head_buf = vec![0u8; head_bytes];
    let n_head = file.read(&mut head_buf)?;
    head_buf.truncate(n_head);
    let head_text = String::from_utf8_lossy(&head_buf);
    let head_slice = match head_text.rfind('\n') {
        Some(pos) => &head_text[..pos],
        None => head_text.as_ref(),
    };
    let head_lines: Vec<String> = head_slice
        .lines()
        .map(str::trim_end_matches_cr)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    let tail_start = len.saturating_sub(tail_bytes as u64);
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail_buf = Vec::with_capacity(tail_bytes);
    file.read_to_end(&mut tail_buf)?;
    let tail_text = String::from_utf8_lossy(&tail_buf);
    let tail_slice = match tail_text.find('\n') {
        Some(pos) => &tail_text[pos + 1..],
        None => "",
    };
    let tail_lines: Vec<String> = tail_slice
        .lines()
        .map(str::trim_end_matches_cr)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    Ok((head_lines, tail_lines))
}

/// Reads up to the trailing `max_bytes` of a line-delimited file (e.g. `history.jsonl`).
pub fn read_tail_lines(path: &Path, max_bytes: usize) -> std::io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok(Vec::new());
    }
    let truncated = len > max_bytes as u64;
    if truncated {
        file.seek(SeekFrom::End(-(max_bytes as i64)))?;
    }
    let mut buf = Vec::with_capacity((len.min(max_bytes as u64)) as usize);
    file.read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    let slice = if truncated {
        match text.find('\n') {
            Some(pos) => &text[pos + 1..],
            None => "",
        }
    } else {
        text.as_ref()
    };
    Ok(slice
        .lines()
        .map(str::trim_end_matches_cr)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect())
}

trait StrCrExt {
    fn trim_end_matches_cr(&self) -> &str;
}

impl StrCrExt for str {
    fn trim_end_matches_cr(&self) -> &str {
        self.trim_end_matches('\r')
    }
}

/// Cleans harness wrapper tags and collapses a prompt or summary into a compact single-line string.
pub fn summarize_import_text(raw: &str, max_chars: usize) -> Option<String> {
    let stripped = strip_tag_blocks(raw, "<system-reminder>", "</system-reminder>");
    let unwrapped = unwrap_tag(&stripped, "<USER_REQUEST>", "</USER_REQUEST>");
    let first_line = unwrapped
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("<local-command"))?;
    let collapsed: String = first_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let mut chars = collapsed.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        Some(format!("{}...", truncated.trim_end()))
    } else {
        Some(truncated)
    }
}

fn strip_tag_blocks(input: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(open) {
        out.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        if let Some(end) = after.find(close) {
            rest = &after[end + close.len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn unwrap_tag<'a>(input: &'a str, open: &str, close: &str) -> &'a str {
    if let Some(start) = input.find(open)
        && let Some(end) = input[start + open.len()..].find(close)
    {
        return &input[start + open.len()..start + open.len() + end];
    }
    input
}

/// Encodes a path the same way Claude Code builds `~/.claude/projects/<dir>` names
/// (every non-alphanumeric character becomes `-`).
pub fn encode_claude_project_slug(path: &Path) -> String {
    let norm = normalize_path(path);
    norm.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_matching_respects_boundaries_and_windows_case() {
        let root = Path::new(r"C:\workspace\app");
        assert!(path_matches_project(r"C:\workspace\app", root));
        assert!(path_matches_project("c:/workspace/app/", root));
        assert!(path_matches_project(r"C:\workspace\app\web\apps", root));
        assert!(!path_matches_project(r"C:\workspace\app-2", root));
        assert!(!path_matches_project(r"C:\workspace", root));
    }

    #[test]
    fn decodes_windows_and_posix_file_uris() {
        let win = decode_file_uri("file:///C:/workspace/app").expect("win");
        assert!(
            win.eq_ignore_ascii_case(r"C:\workspace\app") || win == "C:/workspace/app",
            "unexpected win uri decode: {win}"
        );

        let encoded = decode_file_uri("file:///c%3A/my%20repo/sub").expect("encoded");
        assert!(
            encoded.to_ascii_lowercase().contains("my repo"),
            "expected percent-decoded space, got: {encoded}"
        );

        let posix = decode_file_uri("file:///home/user/app").expect("posix");
        assert_eq!(posix, "/home/user/app");
    }

    #[test]
    fn parses_rfc3339_and_sqlite_timestamps() {
        assert_eq!(parse_timestamp_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_timestamp_ms("2026-05-10T09:00:00.100Z"),
            parse_timestamp_ms("2026-05-10 09:00:00.100000+00:00")
        );
        let utc = parse_timestamp_ms("2026-05-10 09:30:00.1250000+00:00").expect("utc");
        let plus_one = parse_timestamp_ms("2026-05-10T10:30:00.125+01:00").expect("+01");
        assert_eq!(utc, plus_one);
    }

    #[test]
    fn head_and_tail_reads_skip_middle_without_loading_whole_file() {
        let dir = std::env::temp_dir().join(format!("eliv-import-util-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("big.jsonl");
        let mut content = String::new();
        for i in 0..500 {
            content.push_str(&format!("{{\"idx\":{i},\"pad\":\"{}\"}}\n", "x".repeat(200)));
        }
        std::fs::write(&file, &content).unwrap();

        let (head, tail) = read_head_and_tail_lines(&file, 1024, 1024).unwrap();
        assert!(head.first().is_some_and(|l| l.contains("\"idx\":0")));
        assert!(tail.last().is_some_and(|l| l.contains("\"idx\":499")));
        assert!(head.len() + tail.len() < 50);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
