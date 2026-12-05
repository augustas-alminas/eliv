//! Pure-Rust HMAC-SHA256 signature verification and GitHub webhook payload helpers.
//!
//! Used by `POST /api/webhooks/{binding_id}` to authenticate incoming `trigger.webhook` and
//! `github.trigger.pr_event` deliveries (such as `gh webhook forward`) without adding extra
//! cryptographic crate dependencies.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// FIPS 180-4 SHA-256 digest of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
        0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
        0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
        0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
        0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
        0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
        0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
        0xc671_78f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// RFC 2104 HMAC-SHA256 tag over `message` using `secret`.
pub fn hmac_sha256(secret: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if secret.len() > 64 {
        let hashed = sha256(secret);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..secret.len()].copy_from_slice(secret);
    }

    let mut o_key_pad = [0x5cu8; 64];
    let mut i_key_pad = [0x36u8; 64];
    for i in 0..64 {
        o_key_pad[i] ^= key_block[i];
        i_key_pad[i] ^= key_block[i];
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend_from_slice(&i_key_pad);
    inner.extend_from_slice(message);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&o_key_pad);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

/// Formats a 32-byte digest as lowercase hexadecimal.
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Constant-time byte slice equality.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Verifies a webhook HMAC-SHA256 header (`sha256=<hex>` or raw lowercase/uppercase `<hex>`)
/// against `secret` and raw `body` using constant-time comparison.
pub fn verify_hmac_sha256_header(secret: &[u8], body: &[u8], header_value: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    let trimmed = header_value.trim();
    let hex_part = trimmed.strip_prefix("sha256=").unwrap_or(trimmed);
    if hex_part.len() != 64 {
        return false;
    }
    let expected = hex_encode(&hmac_sha256(secret, body));
    let provided = hex_part.to_ascii_lowercase();
    constant_time_eq(expected.as_bytes(), provided.as_bytes())
}

/// Normalized fields extracted from a GitHub `pull_request` webhook payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedGithubPrEvent {
    pub action: String,
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub is_draft: bool,
    pub head_sha: String,
    pub head_branch: String,
    pub base_branch: String,
    pub author: String,
    pub files: Vec<String>,
}

impl ParsedGithubPrEvent {
    /// Parses a standard GitHub `pull_request` webhook JSON body.
    pub fn from_webhook_json(body: &Value) -> Result<Self, String> {
        let action = body
            .get("action")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "GitHub pull_request webhook missing 'action'".to_string())?
            .to_string();

        let pr = body
            .get("pull_request")
            .ok_or_else(|| "GitHub pull_request webhook missing 'pull_request' object".to_string())?;

        let number = pr
            .get("number")
            .and_then(Value::as_u64)
            .or_else(|| body.get("number").and_then(Value::as_u64))
            .filter(|&n| n > 0)
            .ok_or_else(|| "GitHub pull_request webhook missing positive PR number".to_string())?;

        let repo = body
            .get("repository")
            .and_then(|r| r.get("full_name"))
            .and_then(Value::as_str)
            .or_else(|| {
                pr.get("base")
                    .and_then(|b| b.get("repo"))
                    .and_then(|r| r.get("full_name"))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .unwrap_or("")
            .to_string();

        let title = pr
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let url = pr
            .get("html_url")
            .or_else(|| pr.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let is_draft = pr.get("draft").and_then(Value::as_bool).unwrap_or(false);
        let head_sha = pr
            .get("head")
            .and_then(|h| h.get("sha"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let head_branch = pr
            .get("head")
            .and_then(|h| h.get("ref"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let base_branch = pr
            .get("base")
            .and_then(|b| b.get("ref"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let author = pr
            .get("user")
            .and_then(|u| u.get("login"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let files = body
            .get("files")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        Ok(Self {
            action,
            repo,
            number,
            title,
            url,
            is_draft,
            head_sha,
            head_branch,
            base_branch,
            author,
            files,
        })
    }

    /// Evaluates optional `github.trigger.pr_event` filters. Returns `None` if accepted or
    /// `Some(reason)` if filtered out.
    pub fn check_filters(
        &self,
        repo_filter: Option<&str>,
        actions_csv: Option<&str>,
        ignore_drafts: bool,
        base_branch_filter: Option<&str>,
    ) -> Option<&'static str> {
        if let Some(expected_repo) = repo_filter.map(str::trim).filter(|s| !s.is_empty())
            && !self.repo.eq_ignore_ascii_case(expected_repo)
        {
            return Some("repo_mismatch");
        }
        if let Some(actions) = actions_csv.map(str::trim).filter(|s| !s.is_empty()) {
            let allowed = actions
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|a| a == "*" || a.eq_ignore_ascii_case(&self.action));
            if !allowed {
                return Some("action_filtered");
            }
        }
        if ignore_drafts && self.is_draft {
            return Some("draft_ignored");
        }
        if let Some(expected_base) = base_branch_filter.map(str::trim).filter(|s| !s.is_empty())
            && !self.base_branch.eq_ignore_ascii_case(expected_base)
        {
            return Some("base_branch_mismatch");
        }
        None
    }

    /// Converts this normalized event into the workflow `trigger_payload` JSON object.
    pub fn into_trigger_payload(self) -> Value {
        json!({
            "action": self.action,
            "repo": self.repo,
            "number": self.number,
            "title": self.title,
            "url": self.url,
            "is_draft": self.is_draft,
            "head_sha": self.head_sha,
            "head_branch": self.head_branch,
            "base_branch": self.base_branch,
            "author": self.author,
            "files": self.files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_and_hmac_match_rfc_4231_and_github_vectors() {
        // FIPS 180-4 empty & "abc"
        assert_eq!(
            hex_encode(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_encode(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        assert_eq!(
            hex_encode(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );

        // GitHub docs webhook validation example:
        // secret = "It's a Secret to Everybody", payload = "Hello, World!"
        let gh_sig = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert!(verify_hmac_sha256_header(
            b"It's a Secret to Everybody",
            b"Hello, World!",
            gh_sig
        ));
        assert!(!verify_hmac_sha256_header(
            b"Wrong Secret",
            b"Hello, World!",
            gh_sig
        ));
        assert!(!verify_hmac_sha256_header(b"", b"Hello, World!", gh_sig));
    }

    #[test]
    fn github_pr_event_parser_and_filters_work() {
        let payload = json!({
            "action": "opened",
            "repository": { "full_name": "owner/eliv" },
            "pull_request": {
                "number": 42,
                "title": "Add webhooks",
                "html_url": "https://github.com/owner/eliv/pull/42",
                "draft": false,
                "head": { "sha": "abc123", "ref": "feat/webhooks" },
                "base": { "ref": "main" },
                "user": { "login": "octocat" }
            }
        });
        let ev = ParsedGithubPrEvent::from_webhook_json(&payload).unwrap();
        assert_eq!(ev.number, 42);
        assert_eq!(ev.repo, "owner/eliv");
        assert_eq!(
            ev.check_filters(Some("owner/eliv"), Some("opened,synchronize"), true, Some("main")),
            None
        );
        assert_eq!(
            ev.check_filters(Some("owner/other"), Some("opened"), true, None),
            Some("repo_mismatch")
        );
        assert_eq!(
            ev.check_filters(None, Some("closed"), true, None),
            Some("action_filtered")
        );
    }
}
