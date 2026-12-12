//! `certificate.pdf` (06 §5.4, D-016): one A4 page in the CORTEX look, written by hand as a tiny
//! vector PDF with the base-14 fonts. Deterministic: same proof, same bytes.

use cortex_verify::proof::ProofJson;
use std::fmt::Write;

fn esc(s: &str) -> String {
    // WinAnsi text: keep Latin-1, replace the rest, escape PDF string delimiters.
    s.chars()
        .map(|c| match c {
            '(' | ')' | '\\' => format!("\\{c}"),
            '\n' | '\r' | '\t' => " ".to_string(),
            c if (c as u32) < 0x20 => String::new(),
            c if (c as u32) <= 0xff => {
                let mut b = [0u8; 4];
                let s = c.encode_utf8(&mut b);
                if c.is_ascii() {
                    s.to_string()
                } else {
                    format!("\\{:03o}", c as u32)
                }
            }
            '\u{2019}' => "'".to_string(),
            '\u{2026}' => "...".to_string(),
            _ => "?".to_string(),
        })
        .collect()
}

fn groups(hex: &str) -> String {
    hex.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn wrap(s: &str, width: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for w in s.split_whitespace() {
        if cur.chars().count() + w.chars().count() + 1 > width && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            if lines.len() == max_lines {
                if let Some(l) = lines.last_mut() {
                    l.push_str(" \u{2026}");
                }
                return lines;
            }
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Render the certificate for a proof.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "the page is laid out top to bottom in one place"
)]
pub fn render(p: &ProofJson) -> Vec<u8> {
    let mut c = String::new();
    let mut y = 780i32;
    let mut text = |font: &str, size: u32, x: i32, y: i32, s: &str| {
        let _ = writeln!(c, "BT /{font} {size} Tf {x} {y} Td ({}) Tj ET", esc(s));
    };
    text("F2", 13, 56, y, "cortex");
    y -= 48;
    text("F2", 28, 56, y, "Proof of first");
    y -= 30;
    text(
        "F1",
        11,
        56,
        y,
        &format!(
            "Day block {} ({})  \u{b7}  entry #{} of {}",
            p.block.day,
            p.block.timezone,
            p.merkle.leaf_index + 1,
            p.merkle.tree_size
        ),
    );
    y -= 18;
    text(
        "F1",
        11,
        56,
        y,
        &format!("Sealed on this Mac: {}", p.entry.sealed_at),
    );
    if let Some(cl) = &p.entry.claimed_at {
        y -= 16;
        text(
            "F1",
            10,
            56,
            y,
            &format!("Claimed by the source: {cl} (not proven)"),
        );
    }
    y -= 34;
    text("F2", 10, 56, y, "PUBLIC TIME STAMPS");
    let confirmed: Vec<_> = p
        .timestamps
        .iter()
        .filter(|t| t.status == "confirmed")
        .collect();
    if confirmed.is_empty() {
        y -= 16;
        text(
            "F1",
            10,
            56,
            y,
            "None confirmed yet. This proof is local only.",
        );
    }
    for t in &p.timestamps {
        y -= 16;
        let what = match &t.bitcoin {
            Some(b) => format!(
                "OpenTimestamps \u{b7} Bitcoin block {} \u{b7} {}",
                b.height,
                t.attested_time.clone().unwrap_or_default()
            ),
            None if t.kind == "opentimestamps" => "OpenTimestamps \u{b7} pending".to_string(),
            None => format!(
                "RFC 3161 \u{b7} {} \u{b7} {}",
                t.service,
                t.attested_time.clone().unwrap_or_default()
            ),
        };
        text("F1", 10, 56, y, &what);
    }
    y -= 34;
    text("F2", 10, 56, y, "FINGERPRINT");
    y -= 15;
    text("F3", 9, 56, y, &groups(&p.block.fingerprint));
    y -= 22;
    text("F2", 10, 56, y, "CONTENT HASH");
    y -= 15;
    text("F3", 9, 56, y, &groups(&p.entry.content_hash));
    y -= 34;
    match &p.entry.content {
        Some(ct) => {
            text("F2", 10, 56, y, "TEXT");
            for line in wrap(&ct.text, 86, 12) {
                y -= 15;
                text("F1", 10, 56, y, &line);
            }
        }
        None => text("F2", 10, 56, y, "Content sealed. It can be revealed later."),
    }
    text("F1", 9, 56, 72, "This page is a summary. The proof is the files in this package. Check it with cortex-verify or verify.py.");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 5 0 R /F2 6 0 R /F3 7 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{c}endstream", c.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Title (Proof of first) /Producer (CORTEX) >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for o in offsets {
        let _ = writeln!(x, "{o:010} 00000 n ");
    }
    let _ = write!(
        x,
        "trailer\n<< /Size {} /Root 1 0 R /Info 8 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objs.len() + 1
    );
    out.extend_from_slice(x.as_bytes());
    out
}
