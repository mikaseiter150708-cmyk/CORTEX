//! Redaction before anything is stored (04 §9): the 33 rules of §9.2 in fixed order, specific
//! before generic, each match replaced by `‹secret:<type>›`. A replaced range is never touched again.
//! The secret itself only goes to `redactions.secret_value` (encrypted database).

use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::LazyLock;

/// One finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// 04 type (`api_key`, `token`, `password`, `private_key`, `connection_string`, `iban`, `card`,
    /// `phone`, `gov_id`, `crypto_key`).
    pub kind: &'static str,
    /// Rule number 1–33.
    pub rule: u8,
    /// The secret (stored only in the encrypted `redactions` table).
    pub value: String,
    /// Placeholder position in the redacted text, in characters.
    pub start_char: usize,
    /// End, characters.
    pub end_char: usize,
}

impl Finding {
    /// First 4 + `…` + last 4 characters; below 12 characters only `…` + last 2 (04 §9.1).
    #[must_use]
    pub fn masked(&self) -> String {
        let c: Vec<char> = self.value.chars().collect();
        if c.len() < 12 {
            format!(
                "\u{2026}{}",
                c[c.len().saturating_sub(2)..].iter().collect::<String>()
            )
        } else {
            format!(
                "{}\u{2026}{}",
                c[..4].iter().collect::<String>(),
                c[c.len() - 4..].iter().collect::<String>()
            )
        }
    }

    /// `redactions.secret_type` (03 enum; D-020).
    #[must_use]
    pub fn db_type(&self) -> &'static str {
        match self.kind {
            "card" => "credit_card",
            "gov_id" | "crypto_key" => "other",
            k => k,
        }
    }

    /// `redactions.detector`, keeps the exact 04 type.
    #[must_use]
    pub fn detector(&self) -> String {
        format!("regex:{}:{}", self.rule, self.kind)
    }
}

/// Result of redaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted {
    /// Text with placeholders.
    pub text: String,
    /// Findings in text order.
    pub findings: Vec<Finding>,
}

#[derive(Clone, Copy)]
enum Check {
    None,
    Bip39,
    HighEntropy,
    NotPlaceholder,
    ConnPassword,
    Iban,
    Luhn,
    Ahv,
    SsnContext,
    PhoneDigits,
    PhoneContext,
}

struct Rule {
    n: u8,
    kind: &'static str,
    re: Regex,
    group: usize,
    check: Check,
}

fn rule(n: u8, kind: &'static str, pat: &str, group: usize, check: Check) -> Option<Rule> {
    match Regex::new(pat) {
        Ok(re) => Some(Rule {
            n,
            kind,
            re,
            group,
            check,
        }),
        Err(e) => {
            tracing::error!(event = "redact.bad_rule", rule = n, error = %e);
            None
        }
    }
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    use Check as C;
    [
        rule(1, "private_key", r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?-----END (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----", 0, C::None),
        rule(2, "crypto_key", r"\b(?:xprv|tprv)[1-9A-HJ-NP-Za-km-z]{100,112}\b", 0, C::None),
        rule(3, "crypto_key", r"(?i)\b(?:seed|mnemonic|recovery)(?: phrase)?\s*[:=]\s*((?:[a-z]{3,8}\s+){11,23}[a-z]{3,8})\b", 1, C::Bip39),
        rule(4, "api_key", r"\bsk-ant-[A-Za-z0-9_\-]{20,}", 0, C::None),
        rule(5, "api_key", r"\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{32,}", 0, C::None),
        rule(6, "token", r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})", 0, C::None),
        rule(7, "token", r"\bglpat-[A-Za-z0-9_\-]{20,}", 0, C::None),
        rule(8, "api_key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", 0, C::None),
        rule(9, "api_key", r#"(?i)aws_secret_access_key\s*[:=]\s*["']?([A-Za-z0-9/+]{40})\b"#, 1, C::None),
        rule(10, "api_key", r"\bAIza[0-9A-Za-z_\-]{35}\b", 0, C::None),
        rule(11, "token", r"\bya29\.[0-9A-Za-z_\-]{20,}", 0, C::None),
        rule(12, "token", r"\bxox[baprse]-[A-Za-z0-9-]{10,}", 0, C::None),
        rule(13, "api_key", r"\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{20,}", 0, C::None),
        rule(14, "api_key", r"\bSG\.[A-Za-z0-9_\-]{22}\.[A-Za-z0-9_\-]{43}\b", 0, C::None),
        rule(15, "token", r"\bnpm_[A-Za-z0-9]{36}\b", 0, C::None),
        rule(16, "token", r"\bhf_[A-Za-z0-9]{34,}\b", 0, C::None),
        rule(17, "token", r"\b\d{8,10}:[A-Za-z0-9_\-]{35}\b", 0, C::None),
        rule(18, "token", r"\b[MN][A-Za-z\d_\-]{23,25}\.[A-Za-z\d_\-]{6}\.[A-Za-z\d_\-]{27,38}\b", 0, C::None),
        rule(19, "token", r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}", 0, C::None),
        rule(20, "token", r"(?i)\b(?:authorization|proxy-authorization)\s*:\s*(?:bearer|basic|token)\s+([A-Za-z0-9._~+/=\-]{16,})", 1, C::None),
        rule(21, "token", r"(?i)\bbearer\s+([A-Za-z0-9._~+/\-]{24,}=*)", 1, C::HighEntropy),
        rule(22, "connection_string", r"\b[a-z][a-z0-9+.\-]{1,20}://[^\s:/@]{1,64}:([^\s@/]{3,128})@[^\s/]+", 1, C::ConnPassword),
        rule(23, "api_key", r"(?i)\bAccountKey=([A-Za-z0-9+/]{60,}={0,2})", 1, C::None),
        rule(24, "password", r#"(?i)\b(?:password|passwort|kennwort|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret|private[_-]?key)\b["']?\s*[:=]\s*["']?([^\s"',;‹›]{8,})"#, 1, C::NotPlaceholder),
        rule(25, "password", r#"(?m)^(?:export\s+)?[A-Z][A-Z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD|PASS|PWD)\s*=\s*["']?([^\s"'#]{8,})"#, 1, C::NotPlaceholder),
        rule(26, "iban", r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){3,7}(?: ?[A-Z0-9]{1,3})?\b", 0, C::Iban),
        rule(27, "card", r"\b(?:\d[ -]?){13,19}\b", 0, C::Luhn),
        rule(28, "gov_id", r"\b756[.\s]?\d{4}[.\s]?\d{4}[.\s]?\d{2}\b", 0, C::Ahv),
        rule(29, "gov_id", r"\b\d{3}-\d{2}-\d{4}\b", 0, C::SsnContext),
        rule(30, "phone", r"\+\d{1,3}[ \-]?(?:\(\d{1,4}\)[ \-]?)?\d{2,4}(?:[ \-]?\d{2,4}){2,4}\b", 0, C::PhoneDigits),
        rule(31, "phone", r"\b0(?:7[5-9]|[1-9]\d)[ \-/]?\d{3}[ \-]?\d{2}[ \-]?\d{2}\b", 0, C::PhoneContext),
        rule(32, "phone", r"\b0\d{2,4}[ \-/]?\d{3,8}\b", 0, C::PhoneContext),
        rule(33, "token", r"\b[A-Za-z0-9+/_\-]{32,}={0,2}", 0, C::HighEntropy),
    ]
    .into_iter()
    .flatten()
    .collect()
});

static URL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"https?://\S+").ok());
static URL_SECRET_PARAM: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?i)[?&](?:key|token|sig|signature|access_token|api_key)=([^&\s#]+)").ok()
});
static DATA_URI: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"data:[a-zA-Z0-9.+/\-]+;base64,[A-Za-z0-9+/=]+").ok());
static SSH_PUB: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"\b(?:ssh-(?:rsa|ed25519|dss)|ecdsa-sha2-nistp\d+|sk-ssh-ed25519@openssh\.com) [A-Za-z0-9+/]+=*").ok()
});
static BIP39: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    bip39::Language::English
        .word_list()
        .iter()
        .copied()
        .collect()
});

/// Shannon entropy in bits per character.
#[must_use]
pub fn entropy(s: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    let mut n = 0usize;
    for c in s.chars() {
        *counts.entry(c).or_insert(0usize) += 1;
        n += 1;
    }
    #[allow(clippy::cast_precision_loss, reason = "counts are small")]
    let n = n as f64;
    counts
        .values()
        .map(|&c| {
            #[allow(clippy::cast_precision_loss, reason = "counts are small")]
            let p = c as f64 / n;
            -p * p.log2()
        })
        .sum()
}

/// 04 §9.3 rules 1–4 (the span rules 5–7 are checked by the caller).
#[must_use]
pub fn high_entropy(s: &str, threshold: f64) -> bool {
    let len = s.chars().count();
    (32..=200).contains(&len)
        && s.chars().any(|c| c.is_ascii_uppercase())
        && s.chars().any(|c| c.is_ascii_lowercase())
        && s.chars().any(|c| c.is_ascii_digit())
        && !s.chars().all(|c| c.is_ascii_hexdigit())
        && s.matches('/').count() <= 2
        && entropy(s) > threshold
}

fn not_placeholder(v: &str) -> bool {
    let l = v.to_lowercase();
    let first = v.chars().next().unwrap_or(' ');
    !(v.chars().all(|c| c == first)
        || l.contains("process.env")
        || l.contains("os.environ")
        || l.contains("env.")
        || l.starts_with("${")
        || l.starts_with('$')
        || l.starts_with('<')
        || l.starts_with('{')
        || l.starts_with('%')
        || l.contains("placeholder")
        || l.contains("changeme")
        || l == "password"
        || l.starts_with("your"))
}

fn iban_ok(s: &str) -> bool {
    let c: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&c.len()) {
        return false;
    }
    let rearranged = format!("{}{}", &c[4..], &c[..4]);
    let mut rem: u64 = 0;
    for ch in rearranged.chars() {
        let Some(v) = ch.to_digit(36) else {
            return false;
        };
        for d in v.to_string().chars() {
            rem = (rem * 10 + u64::from(d.to_digit(10).unwrap_or(0))) % 97;
        }
    }
    rem == 1
}

fn luhn_ok(s: &str) -> bool {
    let d: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&d.len()) || !(2..=6).contains(&d[0]) || d.iter().all(|x| *x == d[0]) {
        return false;
    }
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| {
            if i % 2 == 1 {
                if x * 2 > 9 {
                    x * 2 - 9
                } else {
                    x * 2
                }
            } else {
                x
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn ahv_ok(s: &str) -> bool {
    let d: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
    if d.len() != 13 {
        return false;
    }
    let sum: u32 = d[..12]
        .iter()
        .enumerate()
        .map(|(i, x)| if i % 2 == 1 { x * 3 } else { *x })
        .sum();
    (10 - sum % 10) % 10 == d[12]
}

fn window(text: &str, start: usize, end: usize, radius: usize) -> String {
    let mut a = start.saturating_sub(radius);
    while !text.is_char_boundary(a) {
        a -= 1;
    }
    let mut b = (end + radius).min(text.len());
    while !text.is_char_boundary(b) {
        b += 1;
    }
    text[a..b].to_lowercase()
}

fn phone_context(text: &str, start: usize, end: usize) -> bool {
    let w = window(text, start, end, 24);
    [
        "tel", "telefon", "phone", "natel", "handy", "mobile", "mobil",
    ]
    .iter()
    .any(|k| w.contains(k))
}

fn passes(r: &Rule, text: &str, v: &str, start: usize, end: usize) -> bool {
    match r.check {
        Check::None => true,
        Check::Bip39 => {
            let words: Vec<&str> = v.split_whitespace().collect();
            let known = words
                .iter()
                .filter(|w| BIP39.contains(w.to_lowercase().as_str()))
                .count();
            [12, 15, 18, 21, 24].contains(&words.len()) && known * 10 >= words.len() * 9
        }
        Check::HighEntropy => high_entropy(v.trim_end_matches('='), 4.5),
        Check::NotPlaceholder => not_placeholder(v),
        Check::ConnPassword => {
            v != "password" && !v.chars().all(|c| c == '*') && !v.starts_with("${")
        }
        Check::Iban => iban_ok(v),
        Check::Luhn => luhn_ok(v),
        Check::Ahv => ahv_ok(v),
        Check::SsnContext => {
            let w = window(text, start, end, 40);
            w.contains("ssn") || w.contains("social security")
        }
        Check::PhoneDigits => (8..=15).contains(&v.chars().filter(char::is_ascii_digit).count()),
        Check::PhoneContext => phone_context(text, start, end),
    }
}

/// Byte ranges rule 33 must skip: URL paths (except secret query values), data URIs, public SSH keys.
fn entropy_exempt(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if let Some(re) = URL.as_ref() {
        for m in re.find_iter(text) {
            let mut allowed = Vec::new();
            if let Some(p) = URL_SECRET_PARAM.as_ref() {
                for c in p.captures_iter(m.as_str()) {
                    if let Some(g) = c.get(1) {
                        allowed.push((m.start() + g.start(), m.start() + g.end()));
                    }
                }
            }
            let mut at = m.start();
            for (a, b) in allowed {
                out.push((at, a));
                at = b;
            }
            out.push((at, m.end()));
        }
    }
    for re in [DATA_URI.as_ref(), SSH_PUB.as_ref()].into_iter().flatten() {
        out.extend(re.find_iter(text).map(|m| (m.start(), m.end())));
    }
    out
}

/// Apply all rules. `allow` holds SHA-256 values marked "Not a secret".
#[must_use]
pub fn redact<S: std::hash::BuildHasher>(input: &str, allow: &HashSet<[u8; 32], S>) -> Redacted {
    let mut text = input.to_string();
    // findings with byte positions in the current text
    let mut found: Vec<(usize, usize, &'static str, u8, String)> = Vec::new();
    for r in RULES.iter() {
        let exempt = if r.n == 33 {
            entropy_exempt(&text)
        } else {
            Vec::new()
        };
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        for caps in r.re.captures_iter(&text) {
            let Some(m) = caps.get(r.group) else { continue };
            let (s, e) = (m.start(), m.end());
            if text[s..e].contains('\u{2039}') || found.iter().any(|f| s < f.1 && f.0 < e) {
                continue;
            }
            if exempt.iter().any(|(a, b)| s < *b && *a < e) {
                continue;
            }
            if !passes(r, &text, m.as_str(), s, e) {
                continue;
            }
            let digest: [u8; 32] = Sha256::digest(m.as_str().as_bytes()).into();
            if allow.contains(&digest) {
                continue;
            }
            edits.push((s, e, m.as_str().to_string()));
        }
        // apply right to left so earlier positions stay valid
        for (s, e, v) in edits.into_iter().rev() {
            let ph = format!("\u{2039}secret:{}\u{203a}", r.kind);
            let delta =
                isize::try_from(ph.len()).unwrap_or(0) - isize::try_from(e - s).unwrap_or(0);
            text.replace_range(s..e, &ph);
            for f in &mut found {
                if f.0 >= e {
                    f.0 = f.0.saturating_add_signed(delta);
                    f.1 = f.1.saturating_add_signed(delta);
                }
            }
            found.push((s, s + ph.len(), r.kind, r.n, v));
        }
    }
    found.sort_by_key(|f| f.0);
    let findings = found
        .into_iter()
        .map(|(s, e, kind, rule, value)| Finding {
            kind,
            rule,
            value,
            start_char: text[..s].chars().count(),
            end_char: text[..e].chars().count(),
        })
        .collect();
    Redacted { text, findings }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/ingest/redaction/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap_or_default()
    }

    #[test]
    fn t24_every_positive_line_has_exactly_one_finding_of_its_type() {
        let none = HashSet::new();
        let body = fx("secrets_positive.txt");
        let mut n = 0;
        for line in body
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let (secret, expect) = line.split_once("  # expect: ").unwrap_or((line, ""));
            let r = redact(secret, &none);
            assert_eq!(
                r.findings.len(),
                1,
                "{expect}: {secret} -> {:?}",
                r.findings
            );
            assert_eq!(r.findings[0].kind, expect, "{secret}");
            assert!(r.text.contains(&format!("\u{2039}secret:{expect}\u{203a}")));
            n += 1;
        }
        assert!(n >= 45);
    }

    #[test]
    fn t25_no_negative_line_is_touched() {
        let none = HashSet::new();
        for line in fx("secrets_negative.txt").lines() {
            let r = redact(line, &none);
            assert!(
                r.findings.is_empty(),
                "false positive: {line} -> {:?}",
                r.findings
            );
        }
    }

    #[test]
    fn t26_entropy_edges() {
        assert!(high_entropy("aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z", 4.5));
        assert!(!high_entropy("ThisIsAVeryLongCamelCaseIdentifierName", 4.5));
        assert!(!high_entropy(
            "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
            4.5
        ));
    }

    #[test]
    fn masks_positions_and_allowlist() {
        let t = "key sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWx0123 then Natel 079 123 45 67.";
        let r = redact(t, &HashSet::new());
        assert_eq!(r.findings.len(), 2);
        let f = &r.findings[0];
        assert_eq!(f.masked(), "sk-a\u{2026}0123");
        let ph: String = r
            .text
            .chars()
            .skip(f.start_char)
            .take(f.end_char - f.start_char)
            .collect();
        assert_eq!(ph, "\u{2039}secret:api_key\u{203a}");
        let mut allow = HashSet::new();
        allow.insert(<[u8; 32]>::from(Sha256::digest(f.value.as_bytes())));
        assert_eq!(redact(t, &allow).findings.len(), 1);
    }
}
