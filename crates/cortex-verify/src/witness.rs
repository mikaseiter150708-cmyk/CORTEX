//! Independent witnesses of spec 17 B1 that can be checked without CORTEX and without a network:
//!
//! * [`dkim`] — a DKIM signature (RFC 6376, `rsa-sha256`, `relaxed` and `simple` canonicalization)
//!   against the public key archived at import time.
//! * [`sshsig`] — an SSH signature (`ssh-ed25519`, the format `git commit -S` writes with
//!   `gpg.format = ssh`) over a signed Git commit.
//! * [`ed25519`] — the co-signature of a trusted person over an entry hash.
//!
//! The signing helpers exist so a test (and a person's own test domain) can make a real signature;
//! CORTEX never signs anything in a person's name.

use sha2::{Digest, Sha256, Sha512};

/// The parts of a signed message: headers, the signed data, the signature, the domain.
type Parts = (Vec<(String, String)>, Vec<u8>, Vec<u8>, String);

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// Why a witness did not check out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WitnessError {
    /// The signature or key cannot be read.
    #[error("unreadable: {0}")]
    Unreadable(String),
    /// Read fine, does not match.
    #[error("does not match: {0}")]
    Mismatch(String),
    /// A kind this checker does not cover (e.g. `rsa-sha1`, `OpenPGP`).
    #[error("not supported: {0}")]
    Unsupported(String),
}

/// Result of a check.
pub type Checked = Result<(), WitnessError>;

/// Ed25519 over a message.
pub mod ed25519 {
    use super::{Checked, WitnessError};

    /// Check `sig` (64 bytes) by public key `pk` (32 bytes) over `msg`.
    pub fn verify(pk: &[u8], msg: &[u8], sig: &[u8]) -> Checked {
        if pk.len() != 32 || sig.len() != 64 {
            return Err(WitnessError::Unreadable(
                "key 32 and signature 64 bytes".into(),
            ));
        }
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pk)
            .verify(msg, sig)
            .map_err(|_| WitnessError::Mismatch("ed25519 signature".into()))
    }

    /// The public key of a 32-byte seed.
    pub fn public_key(seed: &[u8; 32]) -> Result<[u8; 32], WitnessError> {
        let kp = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed)
            .map_err(|_| WitnessError::Unreadable("seed".into()))?;
        let mut out = [0u8; 32];
        out.copy_from_slice(ring::signature::KeyPair::public_key(&kp).as_ref());
        Ok(out)
    }

    /// Sign with a 32-byte seed (tests, a witness's own device).
    pub fn sign(seed: &[u8; 32], msg: &[u8]) -> Result<[u8; 64], WitnessError> {
        let kp = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed)
            .map_err(|_| WitnessError::Unreadable("seed".into()))?;
        let mut out = [0u8; 64];
        out.copy_from_slice(kp.sign(msg).as_ref());
        Ok(out)
    }
}

fn put_string(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&u32::try_from(s.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(s);
}

fn get_string<'a>(b: &mut &'a [u8]) -> Result<&'a [u8], WitnessError> {
    if b.len() < 4 {
        return Err(WitnessError::Unreadable("short".into()));
    }
    let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    if b.len() < 4 + n {
        return Err(WitnessError::Unreadable("short".into()));
    }
    let s = &b[4..4 + n];
    *b = &b[4 + n..];
    Ok(s)
}

/// SSH signatures (`PROTOCOL.sshsig`), Ed25519 keys only.
pub mod sshsig {
    use super::{get_string, put_string, Checked, Digest, Sha256, Sha512, WitnessError, B64};
    use base64::Engine as _;

    const BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
    const END: &str = "-----END SSH SIGNATURE-----";

    /// What a verified signature says.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Signed {
        /// The signer's key as `ssh-ed25519 AAAA…` (to compare with the person's own keys).
        pub key: String,
        /// Namespace (`git` for commits).
        pub namespace: String,
    }

    fn pubkey_line(blob: &[u8]) -> String {
        format!("ssh-ed25519 {}", B64.encode(blob))
    }

    /// Check an armored SSH signature over `msg` in `namespace`.
    pub fn verify(armored: &str, msg: &[u8], namespace: &str) -> Result<Signed, WitnessError> {
        let body: String = armored
            .lines()
            .map(str::trim)
            .skip_while(|l| *l != BEGIN)
            .skip(1)
            .take_while(|l| *l != END)
            .collect();
        let raw = B64
            .decode(body.as_bytes())
            .map_err(|e| WitnessError::Unreadable(format!("base64: {e}")))?;
        let mut b = raw.as_slice();
        if b.len() < 10 || &b[..6] != b"SSHSIG" {
            return Err(WitnessError::Unreadable("no SSHSIG magic".into()));
        }
        b = &b[10..]; // magic + version
        let pk_blob = get_string(&mut b)?;
        let ns = get_string(&mut b)?;
        let reserved = get_string(&mut b)?;
        let alg = get_string(&mut b)?;
        let sig_blob = get_string(&mut b)?;
        if ns != namespace.as_bytes() {
            return Err(WitnessError::Mismatch(format!(
                "namespace {}",
                String::from_utf8_lossy(ns)
            )));
        }
        let mut pk = pk_blob;
        let kt = get_string(&mut pk)?;
        if kt != b"ssh-ed25519" {
            return Err(WitnessError::Unsupported(
                String::from_utf8_lossy(kt).into_owned(),
            ));
        }
        let key = get_string(&mut pk)?;
        let mut sb = sig_blob;
        let st = get_string(&mut sb)?;
        if st != b"ssh-ed25519" {
            return Err(WitnessError::Unsupported(
                String::from_utf8_lossy(st).into_owned(),
            ));
        }
        let sig = get_string(&mut sb)?;
        let h = match alg {
            b"sha512" => Sha512::digest(msg).to_vec(),
            b"sha256" => Sha256::digest(msg).to_vec(),
            other => {
                return Err(WitnessError::Unsupported(
                    String::from_utf8_lossy(other).into_owned(),
                ))
            }
        };
        let mut signed = b"SSHSIG".to_vec();
        put_string(&mut signed, ns);
        put_string(&mut signed, reserved);
        put_string(&mut signed, alg);
        put_string(&mut signed, &h);
        super::ed25519::verify(key, &signed, sig)?;
        Ok(Signed {
            key: pubkey_line(pk_blob),
            namespace: namespace.to_string(),
        })
    }

    /// Make an armored SSH signature (tests and a person's own setup).
    pub fn sign(seed: &[u8; 32], msg: &[u8], namespace: &str) -> Result<String, WitnessError> {
        let pk = super::ed25519::public_key(seed)?;
        let h = Sha512::digest(msg);
        let mut signed = b"SSHSIG".to_vec();
        put_string(&mut signed, namespace.as_bytes());
        put_string(&mut signed, b"");
        put_string(&mut signed, b"sha512");
        put_string(&mut signed, &h);
        let sig = super::ed25519::sign(seed, &signed)?;
        let mut pk_blob = Vec::new();
        put_string(&mut pk_blob, b"ssh-ed25519");
        put_string(&mut pk_blob, &pk);
        let mut sig_blob = Vec::new();
        put_string(&mut sig_blob, b"ssh-ed25519");
        put_string(&mut sig_blob, &sig);
        let mut out = b"SSHSIG".to_vec();
        out.extend_from_slice(&1u32.to_be_bytes());
        put_string(&mut out, &pk_blob);
        put_string(&mut out, namespace.as_bytes());
        put_string(&mut out, b"");
        put_string(&mut out, b"sha512");
        put_string(&mut out, &sig_blob);
        let b = B64.encode(out);
        let lines: Vec<&str> = b
            .as_bytes()
            .chunks(70)
            .map(|c| std::str::from_utf8(c).unwrap_or(""))
            .collect();
        Ok(format!("{BEGIN}\n{}\n{END}\n", lines.join("\n")))
    }

    /// The `ssh-ed25519 AAAA…` line of a seed's public key.
    pub fn public_line(seed: &[u8; 32]) -> Result<String, WitnessError> {
        let pk = super::ed25519::public_key(seed)?;
        let mut blob = Vec::new();
        put_string(&mut blob, b"ssh-ed25519");
        put_string(&mut blob, &pk);
        Ok(pubkey_line(&blob))
    }

    /// Checked: nothing else needed from outside.
    pub fn check(armored: &str, msg: &[u8], namespace: &str) -> Checked {
        verify(armored, msg, namespace).map(|_| ())
    }
}

/// DKIM (RFC 6376), `rsa-sha256`.
pub mod dkim {
    use super::{Checked, Digest, Sha256, WitnessError, B64};
    use base64::Engine as _;
    use rsa::pkcs1::DecodeRsaPublicKey as _;
    use rsa::pkcs8::{
        DecodePrivateKey as _, DecodePublicKey as _, EncodePrivateKey as _, EncodePublicKey as _,
    };
    use rsa::{Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};

    /// Bare `\n` → `\r\n` (`.emlx` and mbox files store LF).
    #[must_use]
    pub fn crlf(raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(raw.len() + raw.len() / 30);
        let mut prev = 0u8;
        for &b in raw {
            if b == b'\n' && prev != b'\r' {
                out.push(b'\r');
            }
            out.push(b);
            prev = b;
        }
        out
    }

    /// Headers (name, raw value with folding, in order) and the body.
    fn split(msg: &[u8]) -> (Vec<(String, String)>, &[u8]) {
        let end = msg
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map_or((msg.len(), msg.len()), |i| (i + 2, i + 4));
        let head = String::from_utf8_lossy(&msg[..end.0]).into_owned();
        let mut headers: Vec<(String, String)> = Vec::new();
        for line in head.split("\r\n") {
            if line.is_empty() {
                continue;
            }
            if line.starts_with([' ', '\t']) {
                if let Some(last) = headers.last_mut() {
                    last.1.push_str("\r\n");
                    last.1.push_str(line);
                }
            } else if let Some((n, v)) = line.split_once(':') {
                headers.push((n.to_string(), v.to_string()));
            }
        }
        (headers, &msg[end.1.min(msg.len())..])
    }

    fn collapse_ws(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut ws = false;
        for c in s.chars() {
            if c == ' ' || c == '\t' {
                ws = true;
            } else {
                if ws && !out.is_empty() {
                    out.push(' ');
                }
                ws = false;
                out.push(c);
            }
        }
        out
    }

    fn canon_header(name: &str, value: &str, relaxed: bool) -> String {
        if relaxed {
            let v = value.replace("\r\n", "");
            format!("{}:{}", name.trim().to_lowercase(), collapse_ws(v.trim()))
        } else {
            format!("{name}:{value}")
        }
    }

    fn canon_body(body: &[u8], relaxed: bool) -> Vec<u8> {
        let text = String::from_utf8_lossy(body);
        let mut lines: Vec<String> = text
            .split("\r\n")
            .map(|l| {
                if relaxed {
                    let t = l.trim_end_matches([' ', '\t']);
                    let lead = t.starts_with([' ', '\t']);
                    let c = collapse_ws(t);
                    if lead && !c.is_empty() {
                        format!(" {c}")
                    } else {
                        c
                    }
                } else {
                    l.to_string()
                }
            })
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        if lines.is_empty() {
            return if relaxed {
                Vec::new()
            } else {
                b"\r\n".to_vec()
            };
        }
        let mut out = lines.join("\r\n").into_bytes();
        out.extend_from_slice(b"\r\n");
        out
    }

    fn tags(v: &str) -> Vec<(String, String)> {
        v.replace("\r\n", "")
            .split(';')
            .filter_map(|t| {
                let (k, v) = t.split_once('=')?;
                Some((k.trim().to_string(), v.trim().to_string()))
            })
            .collect()
    }

    /// The parts of a DKIM-Signature a person needs to fetch the key: domain and selector.
    #[must_use]
    pub fn domain_selector(msg: &[u8]) -> Option<(String, String)> {
        let msg = crlf(msg);
        let (headers, _) = split(&msg);
        let (_, v) = headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("DKIM-Signature"))?;
        let t = tags(v);
        let get = |k: &str| t.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone());
        Some((get("d")?, get("s")?))
    }

    fn public_key(txt: &str) -> Result<RsaPublicKey, WitnessError> {
        let t = tags(txt);
        let p = t
            .iter()
            .find(|(k, _)| k == "p")
            .map(|(_, v)| v.replace([' ', '\t'], ""))
            .ok_or_else(|| WitnessError::Unreadable("no p= in key record".into()))?;
        if p.is_empty() {
            return Err(WitnessError::Mismatch("key revoked (empty p=)".into()));
        }
        if t.iter().any(|(k, v)| k == "k" && v != "rsa") {
            return Err(WitnessError::Unsupported("key type".into()));
        }
        let der = B64
            .decode(p.as_bytes())
            .map_err(|e| WitnessError::Unreadable(format!("key base64: {e}")))?;
        RsaPublicKey::from_public_key_der(&der)
            .or_else(|_| RsaPublicKey::from_pkcs1_der(&der))
            .map_err(|e| WitnessError::Unreadable(format!("key: {e}")))
    }

    fn signed_data(msg: &[u8]) -> Result<super::Parts, WitnessError> {
        let (headers, body) = split(msg);
        let (sig_name, sig_value) = headers
            .iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case("DKIM-Signature"))
            .cloned()
            .ok_or_else(|| WitnessError::Unreadable("no DKIM-Signature".into()))?;
        let t = tags(&sig_value);
        let get = |k: &str| t.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone());
        let a = get("a").unwrap_or_default();
        if a != "rsa-sha256" {
            return Err(WitnessError::Unsupported(format!("a={a}")));
        }
        let c = get("c").unwrap_or_else(|| "simple/simple".into());
        let (hc, bc) = c.split_once('/').unwrap_or((c.as_str(), "simple"));
        let (hr, br) = (hc == "relaxed", bc == "relaxed");
        let mut cb = canon_body(body, br);
        if let Some(l) = get("l").and_then(|l| l.parse::<usize>().ok()) {
            cb.truncate(l);
        }
        let bh = B64
            .decode(get("bh").unwrap_or_default().replace([' ', '\t'], ""))
            .map_err(|e| WitnessError::Unreadable(format!("bh: {e}")))?;
        if Sha256::digest(&cb).as_slice() != bh.as_slice() {
            return Err(WitnessError::Mismatch("body hash".into()));
        }
        let mut data = Vec::new();
        let mut used: Vec<usize> = Vec::new();
        for h in get("h").unwrap_or_default().split(':') {
            let h = h.trim();
            // the last unused instance of the header, bottom up
            if let Some(i) = (0..headers.len())
                .rev()
                .find(|i| !used.contains(i) && headers[*i].0.trim().eq_ignore_ascii_case(h))
            {
                used.push(i);
                data.extend_from_slice(canon_header(&headers[i].0, &headers[i].1, hr).as_bytes());
                data.extend_from_slice(b"\r\n");
            }
        }
        // the signature header with an empty b=
        let empty_b = {
            let mut out = String::new();
            let mut rest = sig_value.as_str();
            while let Some(i) = rest.find("b=") {
                let before = &rest[..i];
                let boundary = before.trim_end().ends_with(';') || before.trim().is_empty();
                if boundary && !rest[i..].starts_with("bh=") {
                    out.push_str(before);
                    out.push_str("b=");
                    let after = &rest[i + 2..];
                    rest = after.find(';').map_or("", |j| &after[j..]);
                    break;
                }
                out.push_str(&rest[..i + 2]);
                rest = &rest[i + 2..];
            }
            out.push_str(rest);
            out
        };
        data.extend_from_slice(canon_header(&sig_name, &empty_b, hr).as_bytes());
        let b = get("b")
            .unwrap_or_default()
            .replace([' ', '\t', '\r', '\n'], "");
        let sig = B64
            .decode(b.as_bytes())
            .map_err(|e| WitnessError::Unreadable(format!("b: {e}")))?;
        Ok((headers, data, sig, get("d").unwrap_or_default()))
    }

    /// Check the message's DKIM signature with the archived key record (`v=DKIM1; k=rsa; p=…`).
    pub fn verify(raw: &[u8], key_txt: &str) -> Checked {
        let msg = crlf(raw);
        let (_, data, sig, _) = signed_data(&msg)?;
        let key = public_key(key_txt)?;
        let hashed = Sha256::digest(&data);
        key.verify(Pkcs1v15Sign::new::<Sha256>(), &hashed, &sig)
            .map_err(|_| WitnessError::Mismatch("signature".into()))
    }

    /// A key pair for a test domain: the private key (PKCS#8 DER) and the DNS TXT record.
    pub fn test_keys(bits: usize) -> Result<(Vec<u8>, String), WitnessError> {
        let mut rng = rand::thread_rng();
        let k = RsaPrivateKey::new(&mut rng, bits)
            .map_err(|e| WitnessError::Unreadable(e.to_string()))?;
        let der = k
            .to_pkcs8_der()
            .map_err(|e| WitnessError::Unreadable(e.to_string()))?
            .as_bytes()
            .to_vec();
        let pubder = RsaPublicKey::from(&k)
            .to_public_key_der()
            .map_err(|e| WitnessError::Unreadable(e.to_string()))?;
        Ok((
            der,
            format!("v=DKIM1; k=rsa; p={}", B64.encode(pubder.as_bytes())),
        ))
    }

    /// Sign a message (relaxed/relaxed, the given headers) for a test domain; returns the message
    /// with the DKIM-Signature header in front.
    pub fn sign(
        raw: &[u8],
        domain: &str,
        selector: &str,
        signed_headers: &[&str],
        pkcs8: &[u8],
    ) -> Result<Vec<u8>, WitnessError> {
        let key = RsaPrivateKey::from_pkcs8_der(pkcs8)
            .map_err(|e| WitnessError::Unreadable(e.to_string()))?;
        let msg = crlf(raw);
        let (_, body) = split(&msg);
        let bh = B64.encode(Sha256::digest(canon_body(body, true)));
        let unsigned = format!(
            "v=1; a=rsa-sha256; c=relaxed/relaxed; d={domain}; s={selector}; h={}; bh={bh}; b=",
            signed_headers.join(":")
        );
        let mut with = format!("DKIM-Signature: {unsigned}\r\n").into_bytes();
        with.extend_from_slice(&msg);
        let (_, data, _, _) = signed_data(&with)?;
        let sig = key
            .sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(&data))
            .map_err(|e| WitnessError::Unreadable(e.to_string()))?;
        let mut out = format!("DKIM-Signature: {unsigned}{}\r\n", B64.encode(sig)).into_bytes();
        out.extend_from_slice(&msg);
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn dkim_valid_then_one_character_changed() {
        let (der, txt) = dkim::test_keys(1024).unwrap();
        let mail = b"From: Lena <lena@test.example>\nTo: ann@other.example\nSubject: The  print run\nDate: Tue, 1 Dec 2026 10:00:00 +0100\n\nHello Ann,\nthe run is 4000 copies.\n\n";
        let signed = dkim::sign(
            mail,
            "test.example",
            "sel1",
            &["from", "to", "subject", "date"],
            &der,
        )
        .unwrap();
        assert_eq!(dkim::verify(&signed, &txt), Ok(()));
        assert_eq!(
            dkim::domain_selector(&signed),
            Some(("test.example".into(), "sel1".into()))
        );
        // LF storage (.emlx) checks the same
        let lf: Vec<u8> = String::from_utf8(signed.clone())
            .unwrap()
            .replace("\r\n", "\n")
            .into_bytes();
        assert_eq!(dkim::verify(&lf, &txt), Ok(()));
        // one character of the body changed
        let bad = String::from_utf8(signed.clone())
            .unwrap()
            .replace("4000", "4001");
        assert_eq!(
            dkim::verify(bad.as_bytes(), &txt),
            Err(WitnessError::Mismatch("body hash".into()))
        );
        // a signed header changed
        let bad = String::from_utf8(signed)
            .unwrap()
            .replace("The  print", "The print!");
        assert_eq!(
            dkim::verify(bad.as_bytes(), &txt),
            Err(WitnessError::Mismatch("signature".into()))
        );
    }

    #[test]
    fn sshsig_and_ed25519() {
        let seed = [7u8; 32];
        let commit = b"tree 1234\nauthor Lena <l@x> 1 +0000\n\nfix start\n";
        let sig = sshsig::sign(&seed, commit, "git").unwrap();
        let s = sshsig::verify(&sig, commit, "git").unwrap();
        assert_eq!(s.key, sshsig::public_line(&seed).unwrap());
        assert!(matches!(
            sshsig::verify(&sig, b"tree 1234\nchanged", "git"),
            Err(WitnessError::Mismatch(_))
        ));
        assert!(matches!(
            sshsig::verify(&sig, commit, "file"),
            Err(WitnessError::Mismatch(_))
        ));
        let pk = ed25519::public_key(&seed).unwrap();
        let sig = ed25519::sign(&seed, b"entry hash").unwrap();
        assert_eq!(ed25519::verify(&pk, b"entry hash", &sig), Ok(()));
        assert!(ed25519::verify(&pk, b"other", &sig).is_err());
    }
}
