//! Reading an audio briefing aloud (02 §6.2): the [`Voice`] seam, the local macOS voice
//! ([`SystemVoice`]: `say` renders each line to AIFF, `afconvert` makes AAC 128 kbit/s), and the
//! container work around it — joining AIFF pieces so every chapter's start is known to the sample,
//! and Nero chapter marks (`chpl`) written into the `.m4a` so players show them.
//!
//! Nothing here touches the network: `say` and `afconvert` are system programs that render on this
//! Mac. An external voice (`ElevenLabs` with the owner's own key) is only ever reached through the
//! same trait after the checks of [`super::audio`] (TTS way out on, no Medical content); this build
//! ships none.

use crate::error::{Error, Result};
use std::path::Path;
use std::process::Command;

/// Something that turns a line of text into speech.
pub trait Voice {
    /// `local_macos`, `local_model`, `external_elevenlabs`.
    fn engine(&self) -> String;
    /// The text leaves this Mac (a cloud voice).
    fn is_external(&self) -> bool;
    /// Render `text` as `voice` (`VOICE_A` / `VOICE_B`) at about `wpm` words a minute into an AIFF
    /// (16-bit PCM) at `out`.
    fn render(&self, text: &str, voice: &str, wpm: u32, out: &Path) -> Result<()>;
}

/// The macOS speech system (`/usr/bin/say`), offline.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemVoice;

/// Where `say` lives.
pub const SAY: &str = "/usr/bin/say";
/// Where `afconvert` lives.
pub const AFCONVERT: &str = "/usr/bin/afconvert";

impl SystemVoice {
    /// The system voice can run here.
    #[must_use]
    pub fn available() -> bool {
        Path::new(SAY).is_file() && Path::new(AFCONVERT).is_file()
    }
}

impl Voice for SystemVoice {
    fn engine(&self) -> String {
        "local_macos".into()
    }

    fn is_external(&self) -> bool {
        false
    }

    fn render(&self, text: &str, voice: &str, wpm: u32, out: &Path) -> Result<()> {
        // the second voice is the same system voice, pitched down ([[pbas]] is say's own command)
        let body = if voice == "VOICE_B" {
            format!("[[pbas 34]] {text}")
        } else {
            text.to_string()
        };
        let st = Command::new(SAY)
            .arg("-r")
            .arg(wpm.clamp(90, 320).to_string())
            .arg("--data-format=BEI16@22050")
            .arg("-o")
            .arg(out)
            .arg("--")
            .arg(body)
            .output()?;
        if !st.status.success() {
            return Err(Error::Invalid(format!(
                "the system voice failed: {}",
                String::from_utf8_lossy(&st.stderr).trim()
            )));
        }
        Ok(())
    }
}

/// 16-bit PCM audio as read from an AIFF file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pcm {
    /// Channels.
    pub channels: u16,
    /// Samples a second.
    pub rate: u32,
    /// Interleaved big-endian 16-bit samples, as stored.
    pub data: Vec<u8>,
}

impl Pcm {
    /// Length in milliseconds.
    #[must_use]
    pub fn millis(&self) -> i64 {
        let frames = self.data.len() / (2 * usize::from(self.channels.max(1)));
        i64::try_from(frames).unwrap_or(0) * 1000 / i64::from(self.rate.max(1))
    }

    /// `ms` of silence in this format.
    #[must_use]
    pub fn silence(channels: u16, rate: u32, ms: i64) -> Self {
        let frames = usize::try_from(ms.max(0) * i64::from(rate) / 1000).unwrap_or(0);
        Self {
            channels,
            rate,
            data: vec![0u8; frames * 2 * usize::from(channels)],
        }
    }
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// The 80-bit IEEE extended float AIFF uses for the sample rate.
fn ext80(rate: u32) -> [u8; 10] {
    let mut out = [0u8; 10];
    if rate == 0 {
        return out;
    }
    let shift = rate.leading_zeros();
    let exp = 16_383 + 31 - shift;
    let mant = u64::from(rate) << (32 + shift);
    out[0..2].copy_from_slice(&u16::try_from(exp).unwrap_or(0).to_be_bytes());
    out[2..10].copy_from_slice(&mant.to_be_bytes());
    out
}

fn from_ext80(b: &[u8]) -> u32 {
    let exp = i32::from(u16::from_be_bytes([b[0], b[1]]) & 0x7fff) - 16_383;
    let mant = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if !(0..=31).contains(&exp) {
        return 0;
    }
    u32::try_from(mant >> (63 - exp)).unwrap_or(0)
}

/// Read a 16-bit PCM AIFF.
pub fn read_aiff(bytes: &[u8]) -> Result<Pcm> {
    let bad = || Error::Invalid("not a 16-bit PCM AIFF".into());
    // AIFF, or AIFF-C with uncompressed big-endian samples (`NONE`, `twos`: what `say` writes)
    if bytes.len() < 12 || &bytes[0..4] != b"FORM" || !matches!(&bytes[8..12], b"AIFF" | b"AIFC") {
        return Err(bad());
    }
    let aifc = &bytes[8..12] == b"AIFC";
    let (mut channels, mut rate, mut bits, mut data) = (0u16, 0u32, 0u16, None);
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = be_u32(&bytes[i + 4..i + 8]) as usize;
        let body = i + 8;
        let end = body.saturating_add(size).min(bytes.len());
        if id == b"COMM" && size >= 18 {
            if aifc && (size < 22 || !matches!(&bytes[body + 18..body + 22], b"NONE" | b"twos")) {
                return Err(bad());
            }
            channels = u16::from_be_bytes([bytes[body], bytes[body + 1]]);
            bits = u16::from_be_bytes([bytes[body + 6], bytes[body + 7]]);
            rate = from_ext80(&bytes[body + 8..body + 18]);
        } else if id == b"SSND" && size >= 8 {
            let offset = be_u32(&bytes[body..body + 4]) as usize;
            data = Some(bytes[(body + 8 + offset).min(end)..end].to_vec());
        }
        i = body + size + (size & 1);
    }
    match data {
        Some(d) if bits == 16 && channels > 0 && rate > 0 => Ok(Pcm {
            channels,
            rate,
            data: d,
        }),
        _ => Err(bad()),
    }
}

/// Write a 16-bit PCM AIFF.
#[must_use]
pub fn write_aiff(p: &Pcm) -> Vec<u8> {
    let frames = u32::try_from(p.data.len() / (2 * usize::from(p.channels.max(1)))).unwrap_or(0);
    let ssnd = 8 + p.data.len();
    let total = 4 + (8 + 18) + (8 + ssnd) + (ssnd & 1);
    let mut out = Vec::with_capacity(total + 8);
    out.extend_from_slice(b"FORM");
    out.extend_from_slice(&u32::try_from(total).unwrap_or(0).to_be_bytes());
    out.extend_from_slice(b"AIFF");
    out.extend_from_slice(b"COMM");
    out.extend_from_slice(&18u32.to_be_bytes());
    out.extend_from_slice(&p.channels.to_be_bytes());
    out.extend_from_slice(&frames.to_be_bytes());
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(&ext80(p.rate));
    out.extend_from_slice(b"SSND");
    out.extend_from_slice(&u32::try_from(ssnd).unwrap_or(0).to_be_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&p.data);
    if ssnd & 1 == 1 {
        out.push(0);
    }
    out
}

/// AIFF → AAC 128 kbit/s in an `.m4a` (44.1 kHz, the rate AAC at 128 kbit/s needs).
pub fn to_m4a(aiff: &Path, m4a: &Path) -> Result<()> {
    let st = Command::new(AFCONVERT)
        .args(["-f", "m4af", "-d", "aac@44100", "-b", "128000"])
        .arg(aiff)
        .arg(m4a)
        .output()?;
    if !st.status.success() {
        return Err(Error::Invalid(format!(
            "afconvert failed: {}",
            String::from_utf8_lossy(&st.stderr).trim()
        )));
    }
    Ok(())
}

fn boxes(b: &[u8], from: usize, to: usize) -> Vec<(usize, usize, [u8; 4])> {
    let mut out = Vec::new();
    let mut i = from;
    while i + 8 <= to {
        let size = be_u32(&b[i..i + 4]) as usize;
        if size < 8 || i + size > to {
            break;
        }
        out.push((i, size, [b[i + 4], b[i + 5], b[i + 6], b[i + 7]]));
        i += size;
    }
    out
}

/// A Nero chapter box (`chpl`, the one `QuickTime`, VLC and ffmpeg read) for `(start ms, title)`.
fn chpl(chapters: &[(i64, String)]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&0x0100_0000_u32.to_be_bytes()); // version 1, no flags
    body.extend_from_slice(&0u32.to_be_bytes());
    body.push(u8::try_from(chapters.len().min(255)).unwrap_or(255));
    for (ms, title) in chapters.iter().take(255) {
        body.extend_from_slice(
            &u64::try_from(ms.max(&0) * 10_000)
                .unwrap_or(0)
                .to_be_bytes(),
        );
        let t: Vec<u8> = title.bytes().take(255).collect();
        body.push(u8::try_from(t.len()).unwrap_or(255));
        body.extend_from_slice(&t);
    }
    let mut out = (u32::try_from(body.len() + 8).unwrap_or(0))
        .to_be_bytes()
        .to_vec();
    out.extend_from_slice(b"chpl");
    out.extend_from_slice(&body);
    out
}

/// Write chapter marks into an `.m4a` whose `moov` box is followed by a `free` box (what
/// `afconvert` writes): a `chpl` box goes into `moov/udta` (made when missing) and the `free` box
/// shrinks by as much, so no sample moves and the chunk offsets stay valid. `None` when there is no
/// room (the chapters then live in the transcript and the output's JSON only).
#[must_use]
pub fn add_chapters(m4a: &[u8], chapters: &[(i64, String)]) -> Option<Vec<u8>> {
    let top = boxes(m4a, 0, m4a.len());
    let mi = top.iter().position(|b| &b.2 == b"moov")?;
    let (moov_at, moov_size, _) = top[mi];
    let (free_at, free_size, free_kind) = *top.get(mi + 1)?;
    if &free_kind != b"free" || free_at != moov_at + moov_size {
        return None;
    }
    let children = boxes(m4a, moov_at + 8, moov_at + moov_size);
    if let Some(u) = children.iter().find(|b| &b.2 == b"udta") {
        if boxes(m4a, u.0 + 8, u.0 + u.1)
            .iter()
            .any(|b| &b.2 == b"chpl")
        {
            return None;
        }
    }
    let ch = chpl(chapters);
    let existing = children.iter().find(|b| &b.2 == b"udta").copied();
    // what is inserted and where
    let (insert_at, insert): (usize, Vec<u8>) = if let Some((u_at, u_size, _)) = existing {
        (u_at + u_size, ch.clone())
    } else {
        let mut udta = (u32::try_from(ch.len() + 8).ok()?).to_be_bytes().to_vec();
        udta.extend_from_slice(b"udta");
        udta.extend_from_slice(&ch);
        (moov_at + moov_size, udta)
    };
    // the free box keeps at least its 8-byte header
    if insert.len() + 8 > free_size {
        return None;
    }
    let grow = insert.len();
    let mut out = Vec::with_capacity(m4a.len());
    out.extend_from_slice(&m4a[..insert_at]);
    out.extend_from_slice(&insert);
    out.extend_from_slice(&m4a[insert_at..moov_at + moov_size]);
    let new_free = free_size - grow;
    out.extend_from_slice(&(u32::try_from(new_free).ok()?).to_be_bytes());
    out.extend_from_slice(b"free");
    out.extend(std::iter::repeat_n(0u8, new_free - 8));
    out.extend_from_slice(&m4a[free_at + free_size..]);
    // sizes: moov, and udta when it grew in place
    let set = |out: &mut Vec<u8>, at: usize, v: usize| -> Option<()> {
        out[at..at + 4].copy_from_slice(&(u32::try_from(v).ok()?).to_be_bytes());
        Some(())
    };
    set(&mut out, moov_at, moov_size + grow)?;
    if let Some((u_at, u_size, _)) = existing {
        set(&mut out, u_at, u_size + grow)?;
    }
    Some(out)
}

/// The chapter marks of an `.m4a` (`moov/udta/chpl`), as `(start ms, title)`.
#[must_use]
pub fn read_chapters(m4a: &[u8]) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    for (at, size, kind) in boxes(m4a, 0, m4a.len()) {
        if &kind != b"moov" {
            continue;
        }
        for (u_at, u_size, uk) in boxes(m4a, at + 8, at + size) {
            if &uk != b"udta" {
                continue;
            }
            for (c_at, c_size, ck) in boxes(m4a, u_at + 8, u_at + u_size) {
                if &ck != b"chpl" || c_size < 17 {
                    continue;
                }
                let b = &m4a[c_at + 8..c_at + c_size];
                let n = usize::from(b[8]);
                let mut i = 9;
                for _ in 0..n {
                    if i + 9 > b.len() {
                        break;
                    }
                    let t = u64::from_be_bytes([
                        b[i],
                        b[i + 1],
                        b[i + 2],
                        b[i + 3],
                        b[i + 4],
                        b[i + 5],
                        b[i + 6],
                        b[i + 7],
                    ]);
                    let len = usize::from(b[i + 8]);
                    let title =
                        String::from_utf8_lossy(&b[i + 9..(i + 9 + len).min(b.len())]).to_string();
                    out.push((i64::try_from(t / 10_000).unwrap_or(0), title));
                    i += 9 + len;
                }
            }
        }
    }
    out
}

/// Length of an audio file in ms, by `afinfo` (macOS) — for checks.
pub fn duration_ms(path: &Path) -> Result<i64> {
    let out = Command::new("/usr/bin/afinfo").arg(path).output()?;
    let s = String::from_utf8_lossy(&out.stdout);
    for line in s.lines() {
        if let Some(rest) = line.trim().strip_prefix("estimated duration:") {
            let secs: f64 = rest
                .trim()
                .trim_end_matches("sec")
                .trim()
                .parse()
                .map_err(|_| Error::Invalid("afinfo gave no duration".into()))?;
            #[allow(clippy::cast_possible_truncation, reason = "milliseconds of a file")]
            return Ok((secs * 1000.0).round() as i64);
        }
    }
    Err(Error::Invalid("afinfo gave no duration".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aiff_round_trip_and_rate() {
        let p = Pcm::silence(1, 22_050, 1_500);
        let b = write_aiff(&p);
        let q = read_aiff(&b).unwrap();
        assert_eq!(q, p);
        assert_eq!(q.millis(), 1_500);
        assert_eq!(from_ext80(&ext80(44_100)), 44_100);
    }

    #[test]
    fn chapters_go_into_the_free_box() {
        // ftyp, moov (with a trak stub), free, mdat
        let mut f = Vec::new();
        let push = |f: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]| {
            f.extend_from_slice(&u32::try_from(body.len() + 8).unwrap().to_be_bytes());
            f.extend_from_slice(kind);
            f.extend_from_slice(body);
        };
        push(&mut f, b"ftyp", b"M4A \0\0\0\0");
        let mut trak = Vec::new();
        push(&mut trak, b"trak", &[1, 2, 3, 4]);
        push(&mut f, b"moov", &trak);
        push(&mut f, b"free", &[0u8; 400]);
        push(&mut f, b"mdat", &[9u8; 64]);
        let ch = vec![
            (0, "Intro".to_string()),
            (61_500, "The sync server".to_string()),
        ];
        let out = add_chapters(&f, &ch).unwrap();
        assert_eq!(out.len(), f.len(), "nothing moves");
        assert_eq!(&out[out.len() - 72..], &f[f.len() - 72..], "mdat unchanged");
        assert_eq!(read_chapters(&out), ch);
        // a moov that already has udta/meta (what afconvert writes): chpl goes inside it
        let mut g = Vec::new();
        push(&mut g, b"ftyp", b"M4A \0\0\0\0");
        let mut inner = Vec::new();
        push(&mut inner, b"trak", &[1, 2, 3, 4]);
        let mut udta = Vec::new();
        push(&mut udta, b"meta", &[0u8; 12]);
        push(&mut inner, b"udta", &udta);
        push(&mut g, b"moov", &inner);
        push(&mut g, b"free", &[0u8; 400]);
        push(&mut g, b"mdat", &[9u8; 64]);
        let out = add_chapters(&g, &ch).unwrap();
        assert_eq!(out.len(), g.len());
        assert_eq!(read_chapters(&out), ch);
        assert!(add_chapters(&out, &ch).is_none(), "marks are written once");
    }
}
