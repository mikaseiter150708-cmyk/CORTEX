//! Images (04 §15.27): the text on a picture becomes one record, the picture is its attachment.
//!
//! Recognising text is not done here. The spec binds it to the `cortex-vision` helper (macOS
//! Vision); this module only knows the [`Ocr`] trait, so tests pass a stand-in and nothing in the
//! core calls a system or network service. Without a binding an image is reported as waiting for
//! OCR — it is not passed off as "without text".

use super::text::{self, Claimed, FileOptions, Whose};
use super::{NormMessage, Parsed, Sniff};
use crate::error::Result;
use serde_json::{json, Value};
use std::path::Path;

/// `sources.kind` (04 §15.0).
pub const KIND: &str = "image";
/// Dedupe family of the kind (`source_kinds.family`).
pub const FAMILY: &str = "files";
/// Goes to `records.meta.pv`.
pub const PARSER_VERSION: u32 = 1;

/// Blocks below this confidence are dropped (04 §15.27).
pub const MIN_CONFIDENCE: f32 = 0.3;
/// The text of a record that stands for a picture without readable text.
pub const NO_TEXT: &str = "[image without text]";
/// EXIF is looked for in this much of the file; the hash always covers all of it.
const EXIF_WINDOW: u64 = 64 * 1024 * 1024;
const EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "heic", "heif", "tif", "tiff", "webp", "gif",
];

/// One recognised piece of text.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrBlock {
    /// The text of the block (usually one line).
    pub text: String,
    /// Confidence 0..1.
    pub conf: f32,
    /// `[x, y, width, height]` as fractions of the image, origin at the **top left**. Vision
    /// reports boxes from the bottom left; the binding converts (`y = 1 - y_vision - height`).
    pub bbox: [f32; 4],
    /// Page number, 1-based (always 1 for images).
    pub page: u32,
}

/// Text recognition, bound outside the core: in the app to the `cortex-vision` helper
/// (`VNRecognizeTextRequest`, `.accurate`, language correction on, languages from the setting
/// `ocr.languages`, 120 s timeout → `E_HELPER_TIMEOUT`), in tests to a stand-in.
pub trait Ocr {
    /// Recognise the text of an image file (first frame of a GIF).
    fn image(&self, path: &Path) -> Result<Vec<OcrBlock>>;
    /// Recognise the text of one PDF page, rendered at 200 dpi (04 §15.26). `page` is 1-based.
    fn pdf_page(&self, path: &Path, page: u32) -> Result<Vec<OcrBlock>>;
}

/// The MIME type of an image by its first bytes.
#[must_use]
pub fn mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        Some("image/tiff")
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if head.get(4..8) == Some(b"ftyp")
        && head.get(8..12).is_some_and(|b| {
            [
                &b"heic"[..],
                b"heix",
                b"hevc",
                b"heim",
                b"heis",
                b"mif1",
                b"msf1",
            ]
            .contains(&b)
        })
    {
        Some("image/heic")
    } else {
        None
    }
}

/// Recognise an image by its signature (PNG, JPEG, HEIC, TIFF, WebP, GIF).
#[must_use]
pub fn sniff(s: &Sniff) -> Option<f32> {
    mime(&s.head).map(|_| 0.9)
}

/// Parse an image, or every image in a folder, without text recognition: each one is reported as
/// waiting for OCR (`conversations.meta.needs_ocr`) and yields no record yet.
pub fn parse(path: &Path) -> Result<Vec<Parsed>> {
    parse_with(path, &FileOptions::default())
}

/// Parse with a text-recognition binding in `opts.ocr`.
pub fn parse_with(path: &Path, opts: &FileOptions<'_>) -> Result<Vec<Parsed>> {
    text::each_file(path, EXTS, opts, &|file| parse_file(file, opts))
        .map(|p| text::versioned(p, PARSER_VERSION))
}

// ---------------------------------------------------------------------------------------------
// Reading order
// ---------------------------------------------------------------------------------------------

fn lines_of(mut blocks: Vec<&OcrBlock>) -> String {
    blocks.sort_by(|a, b| a.bbox[1].total_cmp(&b.bbox[1]));
    let mut lines: Vec<Vec<&OcrBlock>> = Vec::new();
    for b in blocks {
        match lines.last_mut() {
            Some(line)
                if line.first().is_some_and(|f| {
                    (b.bbox[1] - f.bbox[1]).abs() < f.bbox[3].max(0.005) * 0.5
                }) =>
            {
                line.push(b);
            }
            _ => lines.push(vec![b]),
        }
    }
    lines
        .into_iter()
        .map(|mut line| {
            line.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
            line.iter()
                .map(|b| b.text.trim())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One horizontal band of the page: columns left to right when the blocks form at least two
/// clusters of two or more blocks with a gap between them, else plain lines.
fn band(blocks: &[&OcrBlock]) -> String {
    let mut by_x: Vec<&OcrBlock> = blocks.to_vec();
    by_x.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
    let mut columns: Vec<(f32, Vec<&OcrBlock>)> = Vec::new();
    for b in by_x {
        let right = b.bbox[0] + b.bbox[2];
        match columns.last_mut() {
            Some((end, col)) if b.bbox[0] <= *end + 0.03 => {
                *end = end.max(right);
                col.push(b);
            }
            _ => columns.push((right, vec![b])),
        }
    }
    if columns.len() >= 2 && columns.iter().all(|(_, c)| c.len() >= 2) {
        columns
            .into_iter()
            .map(|(_, c)| lines_of(c))
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        lines_of(blocks.to_vec())
    }
}

/// The blocks as one text in reading order — top to bottom, left to right, columns found by
/// their gaps (04 §15.27) — and the mean confidence of the blocks that were kept. Blocks under
/// [`MIN_CONFIDENCE`] are dropped.
#[must_use]
pub fn reading_order(blocks: &[OcrBlock]) -> (String, f32) {
    let mut kept: Vec<&OcrBlock> = blocks
        .iter()
        .filter(|b| b.conf >= MIN_CONFIDENCE && !b.text.trim().is_empty())
        .collect();
    if kept.is_empty() {
        return (String::new(), 0.0);
    }
    #[allow(clippy::cast_precision_loss, reason = "a number of text blocks")]
    let mean = kept.iter().map(|b| b.conf).sum::<f32>() / kept.len() as f32;
    kept.sort_by(|a, b| {
        (a.page, a.bbox[1])
            .partial_cmp(&(b.page, b.bbox[1]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // wide blocks (titles, full-width lines) cut the page into bands
    let mut parts: Vec<String> = Vec::new();
    let mut run: Vec<&OcrBlock> = Vec::new();
    let mut page = kept[0].page;
    for b in kept {
        let wide = b.bbox[2] >= 0.6;
        if (wide || b.page != page) && !run.is_empty() {
            parts.push(band(&run));
            run.clear();
        }
        page = b.page;
        if wide {
            parts.push(b.text.trim().to_string());
        } else {
            run.push(b);
        }
    }
    if !run.is_empty() {
        parts.push(band(&run));
    }
    (parts.join("\n"), mean)
}

// ---------------------------------------------------------------------------------------------
// EXIF
// ---------------------------------------------------------------------------------------------

/// What the picture says about itself.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Exif {
    /// `DateTimeOriginal`, `YYYY:MM:DD HH:MM:SS`.
    pub taken: Option<String>,
    /// `OffsetTimeOriginal`, `+01:00`.
    pub offset: Option<String>,
    pub user_comment: Option<String>,
    /// Latitude and longitude in degrees.
    pub gps: Option<(f64, f64)>,
}

struct Tiff<'a> {
    b: &'a [u8],
    little: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let s = self.b.get(at..at + 2)?;
        Some(if self.little {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let s = self.b.get(at..at + 4)?;
        Some(if self.little {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    }

    /// The entries of a directory: (tag, type, count, position of the value field).
    fn entries(&self, ifd: usize) -> Vec<(u16, u16, usize, usize)> {
        let n = usize::from(self.u16(ifd).unwrap_or(0)).min(512);
        (0..n)
            .filter_map(|i| {
                let e = ifd + 2 + i * 12;
                Some((
                    self.u16(e)?,
                    self.u16(e + 2)?,
                    usize::try_from(self.u32(e + 4)?).ok()?,
                    e + 8,
                ))
            })
            .collect()
    }

    fn bytes(&self, count: usize, value_at: usize) -> Option<&[u8]> {
        let at = if count <= 4 {
            value_at
        } else {
            usize::try_from(self.u32(value_at)?).ok()?
        };
        self.b.get(at..at.checked_add(count.min(65_536))?)
    }

    fn ascii(&self, count: usize, value_at: usize) -> Option<String> {
        let raw = self.bytes(count, value_at)?;
        let s: String = raw
            .iter()
            .take_while(|b| **b != 0)
            .map(|b| char::from(*b))
            .collect();
        Some(s.trim().to_string()).filter(|s| !s.is_empty())
    }

    fn degrees(&self, value_at: usize) -> Option<f64> {
        let at = usize::try_from(self.u32(value_at)?).ok()?;
        let mut parts = [0.0_f64; 3];
        for (i, p) in parts.iter_mut().enumerate() {
            let num = f64::from(self.u32(at + i * 8)?);
            let den = f64::from(self.u32(at + i * 8 + 4)?);
            *p = if den == 0.0 { 0.0 } else { num / den };
        }
        Some(parts[0] + parts[1] / 60.0 + parts[2] / 3600.0)
    }
}

fn strip(b: &[u8]) -> &[u8] {
    b.strip_prefix(b"Exif\0\0").unwrap_or(b)
}

fn tiff_block(raw: &[u8]) -> Option<&[u8]> {
    if raw.starts_with(&[0xFF, 0xD8]) {
        let mut at = 2;
        while raw.get(at) == Some(&0xFF) {
            let marker = *raw.get(at + 1)?;
            if marker == 0xDA || marker == 0xD9 {
                break;
            }
            let len = usize::from(u16::from_be_bytes([*raw.get(at + 2)?, *raw.get(at + 3)?]));
            let body = raw.get(at + 4..at + 2 + len)?;
            if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
                return Some(strip(body));
            }
            at += 2 + len;
        }
        None
    } else if raw.starts_with(&[0x89, b'P', b'N', b'G']) {
        let mut at = 8;
        loop {
            let len =
                usize::try_from(u32::from_be_bytes(raw.get(at..at + 4)?.try_into().ok()?)).ok()?;
            let kind = raw.get(at + 4..at + 8)?;
            if kind == b"eXIf" {
                return raw.get(at + 8..at + 8 + len).map(strip);
            }
            if kind == b"IEND" {
                return None;
            }
            at = at.checked_add(12 + len)?;
        }
    } else if raw.starts_with(b"RIFF") {
        let mut at = 12;
        loop {
            let kind = raw.get(at..at + 4)?;
            let len = usize::try_from(u32::from_le_bytes(
                raw.get(at + 4..at + 8)?.try_into().ok()?,
            ))
            .ok()?;
            if kind == b"EXIF" {
                return raw.get(at + 8..at + 8 + len).map(strip);
            }
            at = at.checked_add(8 + len + len % 2)?;
        }
    } else if raw.starts_with(b"II*\0") || raw.starts_with(b"MM\0*") {
        Some(raw)
    } else {
        None
    }
}

/// Read the few EXIF fields the record needs (JPEG, PNG, WebP, TIFF; not HEIC).
pub(crate) fn exif(raw: &[u8]) -> Option<Exif> {
    let b = tiff_block(raw)?;
    let t = Tiff {
        b,
        little: b.starts_with(b"II"),
    };
    if !(b.starts_with(b"II") || b.starts_with(b"MM")) {
        return None;
    }
    let mut out = Exif::default();
    let ifd0 = usize::try_from(t.u32(4)?).ok()?;
    let (mut exif_ifd, mut gps_ifd) = (None, None);
    for (tag, _, _, at) in t.entries(ifd0) {
        match tag {
            0x8769 => exif_ifd = t.u32(at).and_then(|o| usize::try_from(o).ok()),
            0x8825 => gps_ifd = t.u32(at).and_then(|o| usize::try_from(o).ok()),
            _ => {}
        }
    }
    for (tag, _, count, at) in exif_ifd.map(|i| t.entries(i)).unwrap_or_default() {
        match tag {
            0x9003 => out.taken = t.ascii(count, at),
            0x9011 => out.offset = t.ascii(count, at),
            0x9286 => {
                out.user_comment = t.bytes(count, at).map(|raw| {
                    let body = raw.get(8..).unwrap_or(raw);
                    body.iter()
                        .filter(|b| **b != 0)
                        .map(|b| char::from(*b))
                        .collect::<String>()
                        .trim()
                        .to_string()
                });
            }
            _ => {}
        }
    }
    let (mut lat, mut lon, mut south, mut west) = (None, None, false, false);
    for (tag, _, count, at) in gps_ifd.map(|i| t.entries(i)).unwrap_or_default() {
        match tag {
            1 => south = t.ascii(count, at).is_some_and(|s| s.starts_with('S')),
            2 => lat = t.degrees(at),
            3 => west = t.ascii(count, at).is_some_and(|s| s.starts_with('W')),
            4 => lon = t.degrees(at),
            _ => {}
        }
    }
    if let (Some(la), Some(lo)) = (lat, lon) {
        out.gps = Some((if south { -la } else { la }, if west { -lo } else { lo }));
    }
    Some(out)
}

fn exif_time(e: &Exif, zone: &(jiff::tz::TimeZone, String)) -> Option<Claimed> {
    let taken = e.taken.as_ref()?;
    let (d, t) = taken.split_once(' ')?;
    let iso = format!(
        "{} {t}{}",
        d.replace(':', "-"),
        e.offset.as_deref().unwrap_or("")
    );
    text::parse_date(&iso, zone, "exif")
}

// ---------------------------------------------------------------------------------------------
// One image
// ---------------------------------------------------------------------------------------------

fn parse_file(path: &Path, opts: &FileOptions<'_>) -> Result<Parsed> {
    let (sha, bytes) = text::sha_file(path)?;
    let (raw, _) = text::read_capped(path, EXIF_WINDOW)?;
    if mime(&raw).is_none() {
        return Err(text::not_a("an image CORTEX reads"));
    }
    let meta_exif = exif(&raw).unwrap_or_default();
    let claimed = exif_time(&meta_exif, &opts.zone()).or_else(|| text::file_claimed(path));
    let mut conv = text::file_conversation(path, opts, None, &sha, claimed.as_ref());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lower = name.to_lowercase();
    let screenshot = lower.starts_with("screenshot")
        || lower.starts_with("bildschirmfoto")
        || meta_exif
            .user_comment
            .as_ref()
            .is_some_and(|c| c.to_lowercase().contains("screenshot"));
    // a screenshot mostly shows other people's content: suggested as quoted (04 §15.27)
    let (whose, by) = match opts.whose {
        Some(w) => (w, "hub"),
        None if screenshot => (Whose::Others, "screenshot"),
        None => (Whose::Mine, "default"),
    };
    text::note_whose(&mut conv.meta, whose, by);
    conv.meta["mime"] = json!(mime(&raw));

    let Some(ocr) = opts.ocr else {
        conv.meta["needs_ocr"] = json!(true);
        return Ok(Parsed {
            conv,
            messages: Vec::new(),
        });
    };
    let blocks = ocr.image(path)?;
    let (read, confidence) = reading_order(&blocks);
    let has_text = read.chars().filter(|c| !c.is_whitespace()).count() >= 3;
    let (speaker, author) = text::voice(whose, &read);
    let mut meta: Value = json!({
        "section_key": "image",
        "attachments": [{
            "name": name,
            "path": text::absolute(path).to_string_lossy(),
            "mime": mime(&raw),
            "sha256": sha,
            "bytes": bytes,
            "role": "original",
            "stored": false,
        }],
    });
    if has_text {
        meta["ocr"] = json!(true);
        meta["ocr_conf"] = json!((f64::from(confidence) * 100.0).round() / 100.0);
    }
    if screenshot {
        meta["screenshot"] = json!(true);
    }
    if let Some((lat, lon)) = meta_exif.gps {
        // a place: stays local, never part of what goes to an AI (04 §15.27)
        meta["location"] = json!({"lat": lat, "lon": lon});
    }
    if let Some(c) = &claimed {
        c.stamp(&mut meta);
    }
    let message = NormMessage {
        external_id: "image".into(),
        speaker: speaker.into(),
        author: author.into(),
        claimed_at_ms: claimed.as_ref().map(|c| c.ms),
        text: if has_text { read } else { NO_TEXT.into() },
        kind_hint: Some("file".into()),
        meta,
        is_file: true,
        dedupe_extra: Some(sha),
        ..NormMessage::default()
    };
    Ok(Parsed {
        conv,
        messages: vec![message],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str, conf: f32, x: f32, y: f32, w: f32) -> OcrBlock {
        OcrBlock {
            text: text.into(),
            conf,
            bbox: [x, y, w, 0.04],
            page: 1,
        }
    }

    #[test]
    fn lines_top_to_bottom_and_weak_blocks_dropped() {
        let (t, conf) = reading_order(&[
            block("14 April", 0.9, 0.5, 0.31, 0.2),
            block("smudge", 0.2, 0.1, 0.2, 0.1),
            block("Atlas v2", 0.8, 0.1, 0.1, 0.3),
            block("launch", 0.7, 0.1, 0.3, 0.2),
        ]);
        assert_eq!(t, "Atlas v2\nlaunch 14 April");
        assert!((conf - 0.8).abs() < 1e-6);
        assert_eq!(reading_order(&[block("x", 0.1, 0.0, 0.0, 0.1)]).0, "");
    }

    #[test]
    fn columns_are_read_one_after_the_other() {
        let (t, _) = reading_order(&[
            block("Title across the page", 0.9, 0.05, 0.02, 0.9),
            block("left one", 0.9, 0.05, 0.2, 0.3),
            block("right one", 0.9, 0.55, 0.2, 0.3),
            block("left two", 0.9, 0.05, 0.3, 0.3),
            block("right two", 0.9, 0.55, 0.3, 0.3),
        ]);
        assert_eq!(
            t,
            "Title across the page\nleft one\nleft two\n\nright one\nright two"
        );
    }

    /// A minimal JPEG that carries only an EXIF block.
    pub(crate) fn jpeg_with_exif() -> Vec<u8> {
        let mut t: Vec<u8> = b"MM\0*\0\0\0\x08".to_vec();
        // IFD0 at 8: two entries (Exif IFD, GPS IFD), then data
        let entry = |tag: u16, kind: u16, count: u32, value: u32| -> Vec<u8> {
            let mut e = Vec::new();
            e.extend_from_slice(&tag.to_be_bytes());
            e.extend_from_slice(&kind.to_be_bytes());
            e.extend_from_slice(&count.to_be_bytes());
            e.extend_from_slice(&value.to_be_bytes());
            e
        };
        let ifd0_len = 2 + 2 * 12 + 4;
        let exif_at = 8 + ifd0_len;
        let exif_len = 2 + 2 * 12 + 4;
        let gps_at = exif_at + exif_len;
        let gps_len = 2 + 4 * 12 + 4;
        let data_at = gps_at + gps_len;
        let mut data: Vec<u8> = Vec::new();
        let mut place = |bytes: &[u8]| -> u32 {
            let at = data_at + u32::try_from(data.len()).unwrap_or(0);
            data.extend_from_slice(bytes);
            at
        };
        let taken = place(b"2026:03:03 21:14:05\0");
        let offset = place(b"+01:00\0");
        let rational = |v: [u32; 6]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
        let lat = place(&rational([47, 1, 22, 1, 30, 1]));
        let lon = place(&rational([8, 1, 32, 1, 0, 1]));
        t.extend_from_slice(&2_u16.to_be_bytes());
        t.extend(entry(0x8769, 4, 1, exif_at));
        t.extend(entry(0x8825, 4, 1, gps_at));
        t.extend_from_slice(&[0; 4]);
        t.extend_from_slice(&2_u16.to_be_bytes());
        t.extend(entry(0x9003, 2, 20, taken));
        t.extend(entry(0x9011, 2, 7, offset));
        t.extend_from_slice(&[0; 4]);
        t.extend_from_slice(&4_u16.to_be_bytes());
        t.extend(entry(1, 2, 2, u32::from_be_bytes(*b"N\0\0\0")));
        t.extend(entry(2, 5, 3, lat));
        t.extend(entry(3, 2, 2, u32::from_be_bytes(*b"E\0\0\0")));
        t.extend(entry(4, 5, 3, lon));
        t.extend_from_slice(&[0; 4]);
        t.extend(data);
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let len = u16::try_from(t.len() + 8).unwrap_or(0);
        jpeg.extend_from_slice(&len.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend(t);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn exif_date_offset_and_place() {
        let e = exif(&jpeg_with_exif()).unwrap_or_default();
        assert_eq!(e.taken.as_deref(), Some("2026:03:03 21:14:05"));
        assert_eq!(e.offset.as_deref(), Some("+01:00"));
        let (lat, lon) = e.gps.unwrap_or_default();
        assert!((lat - 47.375).abs() < 1e-9 && (lon - 8.533_333_333).abs() < 1e-6);
        let zone = (jiff::tz::TimeZone::UTC, "UTC".to_string());
        assert_eq!(
            exif_time(&e, &zone).map(|c| (c.ms, c.tz)),
            Some((1_772_568_845_000, Some("+01:00".into())))
        );
        assert_eq!(exif(b"\x89PNG\r\n\x1a\n\0\0\0\0IEND"), None);
    }

    #[test]
    fn signatures() {
        assert_eq!(mime(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
        assert_eq!(mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(mime(b"\0\0\0\x18ftypheic"), Some("image/heic"));
        assert_eq!(mime(b"%PDF-1.4"), None);
    }
}
