//! Shared helpers of the chat-export importers (04 §S1, §15.7–§15.9): reading an export (ZIP,
//! unpacked folder or a single file) entry by entry in memory, never unpacking to disk; the archive
//! limits of §S1; a streaming reader for a top-level JSON array; timestamps; and the branch layout
//! of a message tree (active path, inactive branches, reaction signals of §7.3).
//!
//! A large export is never held in memory (04 §S2, 20 §3.2): [`for_each_located`] reads a JSON
//! array element by element and says where each one lies, and [`Input::replay`] hands chosen
//! elements back in another order (oldest conversation first) with at most [`REPLAY_WINDOW`]
//! bytes of them in memory.

use crate::error::{Error, Result};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// At most this many entries in one archive (04 §S1).
const MAX_ENTRIES: usize = 200_000;
/// Unpacked size of the whole archive.
const MAX_TOTAL: u64 = 20 * 1024 * 1024 * 1024;
/// Unpacked size of one entry.
const MAX_SINGLE: u64 = 4 * 1024 * 1024 * 1024;
/// The compression ratio is checked from this unpacked size on.
const RATIO_FROM: u64 = 10 * 1024 * 1024;
/// Highest allowed compression ratio of one entry.
const MAX_RATIO: u64 = 200;
/// Side files (feedback, projects, memories) are read whole, up to this size.
pub(crate) const SIDE_FILE_MAX: u64 = 256 * 1024 * 1024;
/// How much of an entry `sniff` looks at.
const PEEK: u64 = 64 * 1024;
/// Folder inputs are listed down to this depth.
const MAX_DEPTH: u8 = 8;
/// [`Input::replay`] holds at most this many bytes of elements that are read before their turn
/// (04 §S2 allows one conversation plus 64 MiB of buffer; 20 §2 leaves the whole import 200 MB,
/// most of which the pipeline behind the parser needs). They are held packed, so this is several
/// times as much of the export.
pub(crate) const REPLAY_WINDOW: u64 = 16 * 1024 * 1024;
/// Containers nested deeper than this inside one element of the array are refused, exactly where
/// `serde_json` refuses them when it reads the whole array in one go.
const MAX_NESTING: u32 = 126;

/// Counters per warning code (04 §18), e.g. `W_PARSE_UNIT` → 3.
#[derive(Debug, Default, Clone)]
pub(crate) struct Warnings(BTreeMap<String, u64>);

impl Warnings {
    /// Count one occurrence.
    pub(crate) fn add(&mut self, code: &str) {
        self.add_n(code, 1);
    }
    /// Count `n` occurrences.
    pub(crate) fn add_n(&mut self, code: &str, n: u64) {
        if n > 0 {
            *self.0.entry(code.to_string()).or_insert(0) += n;
        }
    }
    /// Nothing counted.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `{"W_PARSE_UNIT": 3, …}`
    pub(crate) fn to_json(&self) -> Value {
        serde_json::json!(self.0)
    }
}

/// One readable file of an input.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// Path inside the input, `/`-separated.
    pub name: String,
    /// Unpacked size in bytes.
    pub size: u64,
    index: usize,
}

impl Entry {
    /// File name without folders.
    pub(crate) fn base(&self) -> &str {
        base_name(&self.name)
    }
    /// Folder part of the name (empty at the top level).
    pub(crate) fn folder(&self) -> &str {
        self.name.rsplit_once('/').map_or("", |(d, _)| d)
    }
}

/// File name without folders.
pub(crate) fn base_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

enum Kind {
    Zip(Box<zip::ZipArchive<std::fs::File>>),
    Dir(PathBuf),
    File(PathBuf),
}

/// An export as the importers read it: a ZIP, an unpacked folder or one file.
pub(crate) struct Input {
    kind: Kind,
    path: PathBuf,
    /// Readable files, sorted by name.
    pub entries: Vec<Entry>,
    /// Entries skipped because their path is unsafe (`W_ARCHIVE_UNSAFE_PATH`).
    pub unsafe_paths: u64,
}

fn limit(what: &str) -> Error {
    Error::Invalid(format!("E_ARCHIVE_LIMIT: {what}"))
}

fn zip_err(e: zip::result::ZipError) -> Error {
    match e {
        zip::result::ZipError::Io(io) => Error::Io(io),
        other => Error::Invalid(format!("E_FORMAT_UNKNOWN: unreadable archive ({other})")),
    }
}

/// No `..`, no absolute path, no drive letter (04 §S1).
fn safe_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.contains('\0') {
        return false;
    }
    let b = name.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return false;
    }
    name.split('/').all(|c| c != "..")
}

/// Stops an entry that unpacks to more than it declares or to more than the limits allow.
struct Guard<R> {
    inner: R,
    declared: u64,
    packed: u64,
    seen: u64,
}

impl<R: Read> Read for Guard<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.seen = self.seen.saturating_add(n as u64);
        if self.seen > self.declared
            || self.seen > MAX_SINGLE
            || (self.seen >= RATIO_FROM && self.seen > self.packed.saturating_mul(MAX_RATIO))
        {
            return Err(std::io::Error::other(
                "E_ARCHIVE_LIMIT: an entry unpacks to more than the archive declares or allows",
            ));
        }
        Ok(n)
    }
}

impl Input {
    /// Open a ZIP (by magic bytes), a folder or a single file. A ZIP is checked against the limits
    /// of 04 §S1 from its table of contents before anything is unpacked.
    pub(crate) fn open(path: &Path) -> Result<Input> {
        let md = std::fs::metadata(path)?;
        if md.is_dir() {
            return Ok(Self::open_dir(path));
        }
        let mut magic = [0_u8; 4];
        let mut got = 0;
        let mut f = std::fs::File::open(path)?;
        while got < magic.len() {
            let n = f.read(&mut magic[got..])?;
            if n == 0 {
                break;
            }
            got += n;
        }
        if got == 4 && (magic == *b"PK\x03\x04" || magic == *b"PK\x05\x06") {
            return Self::open_zip(path);
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Input {
            kind: Kind::File(path.to_path_buf()),
            path: path.to_path_buf(),
            entries: vec![Entry {
                name,
                size: md.len(),
                index: 0,
            }],
            unsafe_paths: 0,
        })
    }

    fn open_zip(path: &Path) -> Result<Input> {
        let mut z = zip::ZipArchive::new(std::fs::File::open(path)?).map_err(zip_err)?;
        if z.len() > MAX_ENTRIES {
            return Err(limit("more than 200,000 entries"));
        }
        let mut entries = Vec::new();
        let mut unsafe_paths = 0_u64;
        let mut total = 0_u64;
        for i in 0..z.len() {
            let e = z.by_index_raw(i).map_err(zip_err)?;
            if e.is_dir() {
                continue;
            }
            if e.encrypted() {
                return Err(Error::Invalid(
                    "E_ARCHIVE_PASSWORD: this archive is password-protected".into(),
                ));
            }
            let name = match e.name() {
                Ok(n) => n.into_owned(),
                Err(_) => String::from_utf8_lossy(e.name_raw()).into_owned(),
            }
            .replace('\\', "/");
            if e.is_symlink() || !safe_name(&name) {
                unsafe_paths += 1;
                continue;
            }
            let (size, packed) = (e.size(), e.compressed_size());
            if size > MAX_SINGLE {
                return Err(limit("one entry is larger than 4 GiB"));
            }
            if size >= RATIO_FROM && size > packed.saturating_mul(MAX_RATIO) {
                return Err(limit("one entry is compressed more than 200:1"));
            }
            total = total.saturating_add(size);
            if total > MAX_TOTAL {
                return Err(limit("more than 20 GiB unpacked"));
            }
            entries.push(Entry {
                name,
                size,
                index: i,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Input {
            kind: Kind::Zip(Box::new(z)),
            path: path.to_path_buf(),
            entries,
            unsafe_paths,
        })
    }

    fn open_dir(path: &Path) -> Input {
        let mut entries = Vec::new();
        let mut stack = vec![(path.to_path_buf(), 0_u8)];
        'walk: while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                let p = e.path();
                if ft.is_dir() {
                    if depth < MAX_DEPTH {
                        stack.push((p, depth + 1));
                    }
                    continue;
                }
                let Ok(rel) = p.strip_prefix(path) else {
                    continue;
                };
                let name = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let size = e.metadata().map_or(0, |m| m.len());
                entries.push(Entry {
                    name,
                    size,
                    index: 0,
                });
                if entries.len() >= MAX_ENTRIES {
                    break 'walk;
                }
            }
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Input {
            kind: Kind::Dir(path.to_path_buf()),
            path: path.to_path_buf(),
            entries,
            unsafe_paths: 0,
        }
    }

    /// A second, independent handle on the same input (to read attachments while a stream is open).
    pub(crate) fn reopen(&self) -> Result<Input> {
        Self::open(&self.path)
    }

    /// The input is one plain file (not a ZIP, not a folder).
    pub(crate) fn is_single_file(&self) -> bool {
        matches!(self.kind, Kind::File(_))
    }

    /// Indexes of the entries a predicate accepts, in name order.
    pub(crate) fn find(&self, pred: impl Fn(&Entry) -> bool) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&i| pred(&self.entries[i]))
            .collect()
    }

    /// The entry with this file name that lies nearest to the top.
    pub(crate) fn by_base(&self, base: &str) -> Option<usize> {
        self.find(|e| e.base() == base)
            .into_iter()
            .min_by_key(|&i| self.entries[i].name.matches('/').count())
    }

    /// Stream one entry. ZIP entries are unpacked in memory and stopped at the limits of 04 §S1.
    pub(crate) fn reader(&mut self, i: usize) -> Result<Box<dyn Read + '_>> {
        let e = self
            .entries
            .get(i)
            .ok_or_else(|| Error::NotFound(format!("entry {i}")))?;
        match &mut self.kind {
            Kind::Zip(z) => {
                let f = z.by_index(e.index).map_err(zip_err)?;
                let packed = f.compressed_size();
                Ok(Box::new(BufReader::with_capacity(
                    64 * 1024,
                    Guard {
                        inner: f,
                        declared: e.size,
                        packed,
                        seen: 0,
                    },
                )))
            }
            Kind::Dir(root) => Ok(Box::new(BufReader::with_capacity(
                64 * 1024,
                std::fs::File::open(root.join(&e.name))?,
            ))),
            Kind::File(p) => Ok(Box::new(BufReader::with_capacity(
                64 * 1024,
                std::fs::File::open(p)?,
            ))),
        }
    }

    /// Read one entry whole, or `None` when it is larger than `cap`.
    pub(crate) fn read_all(&mut self, i: usize, cap: u64) -> Result<Option<Vec<u8>>> {
        if self.entries.get(i).is_none_or(|e| e.size > cap) {
            return Ok(None);
        }
        let mut buf = Vec::new();
        self.reader(i)?
            .take(cap.saturating_add(1))
            .read_to_end(&mut buf)?;
        Ok((buf.len() as u64 <= cap).then_some(buf))
    }

    /// The first 64 KiB of one entry.
    pub(crate) fn peek(&mut self, i: usize) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        self.reader(i)?.take(PEEK).read_to_end(&mut buf)?;
        Ok(buf)
    }

    /// Hand the elements at `spans` to `f` in the order given (`f` gets the position in `spans`
    /// and the bytes of the element), without holding the input in memory.
    ///
    /// A folder or a plain file is read in place, one element at a time. A ZIP entry cannot be
    /// read backwards: it is unpacked again from its start for every stretch of the order, and
    /// only elements that are met before their turn are kept until it comes, packed, at most
    /// [`REPLAY_WINDOW`] bytes of them. Elements that already lie in the order asked for cost
    /// one pass and no buffer.
    pub(crate) fn replay(
        &mut self,
        spans: &[Span],
        f: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        self.replay_within(spans, REPLAY_WINDOW, f)
    }

    /// [`Input::replay`] with a chosen limit for the elements that wait for their turn.
    fn replay_within(
        &mut self,
        spans: &[Span],
        window: u64,
        mut f: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        if matches!(self.kind, Kind::Zip(_)) {
            return self.replay_packed(spans, window, f);
        }
        {
            let mut open: Option<(usize, std::fs::File)> = None;
            let mut buf = Vec::new();
            for (k, s) in spans.iter().enumerate() {
                if open.as_ref().is_none_or(|(e, _)| *e != s.entry) {
                    let file = match &self.kind {
                        Kind::Dir(root) => {
                            let e = self.entries.get(s.entry);
                            let e =
                                e.ok_or_else(|| Error::NotFound(format!("entry {}", s.entry)))?;
                            std::fs::File::open(root.join(&e.name))?
                        }
                        _ => std::fs::File::open(&self.path)?,
                    };
                    open = Some((s.entry, file));
                }
                let Some((_, file)) = open.as_mut() else {
                    continue;
                };
                buf.clear();
                buf.resize(s.size()?, 0);
                file.seek(SeekFrom::Start(s.offset))?;
                file.read_exact(&mut buf)?;
                f(k, &buf)?;
            }
        }
        Ok(())
    }

    /// [`Input::replay`] for an entry that can only be read from its start (a ZIP entry).
    fn replay_packed(
        &mut self,
        spans: &[Span],
        window: u64,
        mut f: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let place = |k: usize| (spans[k].entry, spans[k].offset);
        // Elements that wait are kept packed; how well they pack is learned from pass to pass.
        let mut packed_per_mille = 250_u64;
        // one buffer for the element being read and one for packing: only what waits is allocated
        let (mut raw, mut scratch) = (Vec::new(), Vec::new());
        let mut next = 0;
        while next < spans.len() {
            // the stretch of the order one pass can serve
            let mut end = next + 1;
            let mut furthest = place(next);
            let mut expected = 0_u64;
            while end < spans.len() {
                if place(end) > furthest {
                    furthest = place(end);
                } else {
                    // lies before something that is due earlier: waits in memory for its turn
                    expected += spans[end].len.saturating_mul(packed_per_mille) / 1000;
                    if expected > window {
                        break;
                    }
                }
                end += 1;
            }
            let mut by_place: Vec<usize> = (next..end).collect();
            by_place.sort_by_key(|&k| place(k));
            let mut held: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
            let (mut held_bytes, mut seen_raw, mut seen_packed) = (0_u64, 0_u64, 0_u64);
            let mut at = 0;
            while at < by_place.len() {
                let entry = spans[by_place[at]].entry;
                let mut reader = self.reader(entry)?;
                let mut pos = 0_u64;
                while at < by_place.len() && spans[by_place[at]].entry == entry {
                    let k = by_place[at];
                    at += 1;
                    if k >= end {
                        // the stretch was cut short below: this one is read in a later pass
                        continue;
                    }
                    let s = &spans[k];
                    let gap = s.offset.checked_sub(pos).ok_or_else(changed)?;
                    if std::io::copy(&mut reader.by_ref().take(gap), &mut std::io::sink())? != gap {
                        return Err(changed());
                    }
                    raw.clear();
                    raw.resize(s.size()?, 0);
                    reader.read_exact(&mut raw)?;
                    pos = s.offset + s.len;
                    if k != next {
                        pack(&raw, &mut scratch)?;
                        let packed = scratch.clone();
                        seen_raw += s.len;
                        seen_packed += packed.len() as u64;
                        held_bytes += packed.len() as u64;
                        held.insert(k, packed);
                        // more than was planned for: the ones due last give way
                        while held_bytes > window {
                            let Some((last, gone)) = held.pop_last() else {
                                break;
                            };
                            held_bytes -= gone.len() as u64;
                            end = last;
                        }
                        continue;
                    }
                    f(k, &raw)?;
                    next += 1;
                    while let Some(b) = held.remove(&next) {
                        held_bytes -= b.len() as u64;
                        unpack(&b, &mut raw)?;
                        drop(b);
                        f(next, &raw)?;
                        next += 1;
                    }
                }
            }
            if next != end {
                return Err(changed());
            }
            if let Some(share) = seen_packed.saturating_mul(1000).checked_div(seen_raw) {
                packed_per_mille = share.clamp(10, 1000);
            }
        }
        Ok(())
    }

    /// SHA-256 (hex) and length of one entry, streamed.
    pub(crate) fn sha256(&mut self, i: usize) -> Result<(String, u64)> {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        let mut r = self.reader(i)?;
        let mut buf = vec![0_u8; 64 * 1024];
        let mut total = 0_u64;
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            total += n as u64;
        }
        Ok((hex::encode(h.finalize()), total))
    }
}

/// Call `f` for every element of a top-level JSON array, one element in memory at a time (04 §S2).
pub(crate) fn for_each_item<R: Read>(
    reader: R,
    mut f: impl FnMut(Value),
) -> std::result::Result<(), serde_json::Error> {
    struct Each<'a>(&'a mut dyn FnMut(Value));
    impl<'de> serde::de::Visitor<'de> for Each<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON array")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<(), A::Error> {
            while let Some(v) = seq.next_element::<Value>()? {
                (self.0)(v);
            }
            Ok(())
        }
    }
    let mut de = serde_json::Deserializer::from_reader(reader);
    serde::Deserializer::deserialize_seq(&mut de, Each(&mut f))?;
    de.end()
}

/// Pack an element that waits for its turn in [`Input::replay`] into `out` (its earlier content
/// is dropped).
fn pack(raw: &[u8], out: &mut Vec<u8>) -> Result<()> {
    use std::io::Write as _;
    out.clear();
    let mut z = flate2::write::DeflateEncoder::new(out, flate2::Compression::fast());
    z.write_all(raw)?;
    z.finish()?;
    Ok(())
}

/// Unpack what [`pack`] packed into `out` (its earlier content is dropped).
fn unpack(packed: &[u8], out: &mut Vec<u8>) -> Result<()> {
    out.clear();
    flate2::read::DeflateDecoder::new(packed).read_to_end(out)?;
    Ok(())
}

/// Where one element of a top-level JSON array lies inside its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    /// Index of the entry in [`Input::entries`].
    pub entry: usize,
    /// First byte of the element, counted from the start of the unpacked entry.
    pub offset: u64,
    /// Length of the element in bytes.
    pub len: u64,
}

impl Span {
    /// The length as a buffer size.
    fn size(&self) -> Result<usize> {
        usize::try_from(self.len).map_err(|_| limit("one element is too large"))
    }
}

/// The input is not what it was when its elements were located.
pub(crate) fn changed() -> Error {
    Error::Invalid("E_NOT_READABLE: the export changed while it was being read".into())
}

/// What stopped [`for_each_located`].
#[derive(Debug)]
pub(crate) enum ScanError {
    /// Reading failed (I/O, archive limit).
    Io(std::io::Error),
    /// The JSON is broken or cut off at this point; everything before it was handed over.
    Syntax,
}

/// Reads a top-level JSON array and cuts it into its elements without building them.
struct Scanner<R> {
    inner: R,
    buf: Vec<u8>,
    pos: usize,
    end: usize,
    /// Bytes of the stream before `buf[0]`.
    before: u64,
}

impl<R: Read> Scanner<R> {
    /// The next byte without taking it; `None` at the end of the stream.
    fn peek(&mut self) -> std::result::Result<Option<u8>, ScanError> {
        while self.pos == self.end {
            self.before += self.end as u64;
            self.pos = 0;
            self.end = 0;
            match self.inner.read(&mut self.buf) {
                Ok(0) => return Ok(None),
                Ok(n) => self.end = n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(ScanError::Io(e)),
            }
        }
        Ok(Some(self.buf[self.pos]))
    }

    /// The first byte that is not white space, not taken.
    fn skip_space(&mut self) -> std::result::Result<Option<u8>, ScanError> {
        while let Some(b) = self.peek()? {
            if !matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                return Ok(Some(b));
            }
            self.pos += 1;
        }
        Ok(None)
    }

    /// Position of the next byte in the stream.
    fn offset(&self) -> u64 {
        self.before + self.pos as u64
    }

    /// Copy one JSON value into `out`: a container up to its closing bracket, a string up to its
    /// closing quote, anything else up to the next delimiter. The value is not checked here.
    fn element(&mut self, out: &mut Vec<u8>) -> std::result::Result<(), ScanError> {
        out.clear();
        let Some(first) = self.peek()? else {
            return Err(ScanError::Syntax);
        };
        if !matches!(first, b'{' | b'[' | b'"') {
            while let Some(b) = self.peek()? {
                if matches!(b, b',' | b']' | b' ' | b'\t' | b'\n' | b'\r') {
                    break;
                }
                out.push(b);
                self.pos += 1;
            }
            return Ok(());
        }
        let (mut depth, mut in_string, mut escaped) = (0_u32, false, false);
        loop {
            if self.peek()?.is_none() {
                return Err(ScanError::Syntax);
            }
            let chunk = &self.buf[self.pos..self.end];
            let mut taken = 0;
            let mut done = false;
            for &b in chunk {
                taken += 1;
                if in_string {
                    if escaped {
                        escaped = false;
                    } else if b == b'\\' {
                        escaped = true;
                    } else if b == b'"' {
                        in_string = false;
                        done = depth == 0;
                    }
                } else {
                    match b {
                        b'"' => in_string = true,
                        b'{' | b'[' => {
                            depth += 1;
                            if depth > MAX_NESTING {
                                return Err(ScanError::Syntax);
                            }
                        }
                        b'}' | b']' => {
                            depth = depth.saturating_sub(1);
                            done = depth == 0;
                        }
                        _ => {}
                    }
                }
                if done {
                    break;
                }
            }
            out.extend_from_slice(&chunk[..taken]);
            self.pos += taken;
            if done {
                return Ok(());
            }
        }
    }
}

/// A number or literal at the start of `raw` (the bytes up to the next delimiter): the value, its
/// length, and whether it is all of `raw`. Where such a value ends is a matter of the grammar
/// (`12a` is the number 12 and then an error), so the whole-array reader is asked.
fn scalar(raw: &[u8]) -> Option<(Value, usize, bool)> {
    let mut text = Vec::with_capacity(raw.len() + 2);
    text.push(b'[');
    text.extend_from_slice(raw);
    text.push(b']');
    let mut first = None;
    let res = for_each_item(&text[..], |v| {
        first.get_or_insert(v);
    });
    let v = first?;
    if res.is_ok() {
        return Some((v, raw.len(), true));
    }
    let len = (1..raw.len())
        .find(|&n| serde_json::from_slice::<Value>(&raw[..n]).is_ok_and(|head| head == v))?;
    Some((v, len, false))
}

/// Like [`for_each_item`], and tells where every element lies (offset and length in the stream),
/// so that it can be read again later without the ones around it. Elements are handed over, and
/// the stream ends with an error, exactly as [`for_each_item`] does it.
pub(crate) fn for_each_located<R: Read>(
    reader: R,
    mut f: impl FnMut(u64, u64, Value),
) -> std::result::Result<(), ScanError> {
    let mut s = Scanner {
        inner: reader,
        buf: vec![0_u8; 64 * 1024],
        pos: 0,
        end: 0,
        before: 0,
    };
    if s.skip_space()? != Some(b'[') {
        return Err(ScanError::Syntax);
    }
    s.pos += 1;
    let mut raw = Vec::new();
    if s.skip_space()? == Some(b']') {
        s.pos += 1;
    } else {
        loop {
            if s.skip_space()?.is_none() {
                return Err(ScanError::Syntax);
            }
            let offset = s.offset();
            s.element(&mut raw)?;
            if matches!(raw.first(), Some(b'{' | b'[' | b'"')) {
                let v: Value = serde_json::from_slice(&raw).map_err(|_| ScanError::Syntax)?;
                f(offset, raw.len() as u64, v);
            } else {
                let (v, len, clean) = scalar(&raw).ok_or(ScanError::Syntax)?;
                f(offset, len as u64, v);
                if !clean {
                    return Err(ScanError::Syntax);
                }
            }
            match s.skip_space()? {
                Some(b',') => s.pos += 1,
                Some(b']') => {
                    s.pos += 1;
                    break;
                }
                _ => return Err(ScanError::Syntax),
            }
        }
    }
    // nothing but white space may follow the array
    match s.skip_space()? {
        None => Ok(()),
        Some(_) => Err(ScanError::Syntax),
    }
}

/// Turn the error of [`for_each_located`] into a hard error when it is one (I/O, archive limit),
/// the same way [`stream_error`] does. `Ok(())`: the JSON is broken or cut off.
pub(crate) fn scan_error(e: ScanError) -> Result<()> {
    /// Gives back the error it was made with: the way to wrap an I/O error as `serde_json` does.
    struct Failed(Option<std::io::Error>);
    impl Read for Failed {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(self
                .0
                .take()
                .unwrap_or_else(|| std::io::Error::other("read failed")))
        }
    }
    match e {
        ScanError::Syntax => Ok(()),
        ScanError::Io(io) => {
            match serde_json::from_reader::<_, serde::de::IgnoredAny>(Failed(Some(io))) {
                Err(e) => stream_error(e),
                Ok(_) => Ok(()),
            }
        }
    }
}

/// Turn the error of [`for_each_item`] into a hard error when it is one (I/O, archive limit).
/// `Ok(())` means: the JSON itself is broken or cut off, the caller counts a warning.
pub(crate) fn stream_error(e: serde_json::Error) -> Result<()> {
    let text = e.to_string();
    if text.contains("E_ARCHIVE_LIMIT") {
        return Err(limit(
            "an entry unpacks to more than the archive declares or allows",
        ));
    }
    if e.is_io() {
        return Err(Error::Json(e));
    }
    Ok(())
}

/// Position of `"key":` in the first bytes of a JSON text (a key, never text inside a string:
/// inside a string the quote would be escaped).
pub(crate) fn key_pos(head: &[u8], key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    let nb = needle.as_bytes();
    let mut from = 0;
    while from + nb.len() <= head.len() {
        let off = head[from..].windows(nb.len()).position(|w| w == nb)?;
        let at = from + off;
        let escaped = at > 0 && head[at - 1] == b'\\';
        let colon = head[at + nb.len()..]
            .iter()
            .find(|b| !b.is_ascii_whitespace())
            == Some(&b':');
        if !escaped && colon {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// Recognise a `conversations.json` export by content: its first conversation carries `key` (and
/// not, earlier, the key of the other chat product). `companions` are files that only this
/// product ships beside it.
pub(crate) fn sniff_conversations(
    s: &crate::ingest::Sniff,
    key: &str,
    other_key: &str,
    companions: &[&str],
) -> Option<f32> {
    let own = |head: &[u8]| match (key_pos(head, key), key_pos(head, other_key)) {
        (Some(a), Some(b)) => a < b,
        (Some(_), None) => true,
        _ => false,
    };
    if s.zip_entries.is_empty() && s.dir_entries.is_empty() {
        let first = s.head.iter().find(|b| !b.is_ascii_whitespace());
        return (first == Some(&b'[') && own(&s.head)).then_some(0.85);
    }
    let names: Vec<&str> = if s.zip_entries.is_empty() {
        s.dir_entries.iter().map(String::as_str).collect()
    } else {
        s.zip_entries.iter().map(|(n, _)| n.as_str()).collect()
    };
    if !names.iter().any(|n| is_conversations(base_name(n))) {
        return None;
    }
    let friends = names
        .iter()
        .any(|n| companions.contains(&base_name(&n.replace('\\', "/"))));
    let head = Input::open(&s.path).ok().and_then(|mut input| {
        let i = input
            .find(|e| is_conversations(e.base()))
            .into_iter()
            .min_by_key(|&i| input.entries[i].name.matches('/').count())?;
        input.peek(i).ok()
    });
    match head {
        Some(h) if own(&h) => Some(if friends { 0.97 } else { 0.9 }),
        Some(h) if key_pos(&h, other_key).is_some() => None,
        _ => friends.then_some(0.5),
    }
}

/// `conversations.json`, or one part of a split export (`conversations-001.json`).
pub(crate) fn is_conversations(base: &str) -> bool {
    base.starts_with("conversations")
        && std::path::Path::new(base)
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("json"))
}

/// RFC 3339 → (ms since epoch UTC, original offset when it is not UTC).
pub(crate) fn rfc3339(s: &str) -> Option<(i64, Option<String>)> {
    let s = s.trim();
    let t: jiff::Timestamp = s.parse().ok()?;
    let tz = s
        .len()
        .checked_sub(6)
        .and_then(|i| s.get(i..))
        .filter(|o| {
            (o.starts_with('+') || o.starts_with('-'))
                && o.as_bytes().get(3) == Some(&b':')
                && *o != "+00:00"
                && *o != "-00:00"
        })
        .map(str::to_string);
    Some((t.as_millisecond(), tz))
}

/// A JSON string field holding RFC 3339.
pub(crate) fn time_field(v: &Value, key: &str) -> Option<(i64, Option<String>)> {
    v.get(key).and_then(Value::as_str).and_then(rfc3339)
}

/// Unix seconds as a float (`1718128961.51`) → ms since epoch.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the value is checked to lie between 0 and the year 3000"
)]
pub(crate) fn unix_seconds_ms(v: &Value) -> Option<i64> {
    let f = v.as_f64()?;
    if !f.is_finite() || f <= 0.0 || f > 32_503_680_000.0 {
        return None;
    }
    Some((f * 1000.0).round() as i64)
}

/// The first 8 hex characters of SHA-256 (`sha8` of 04 §6.1).
pub(crate) fn sha8(text: &str) -> String {
    hex::encode(&cortex_verify::hash::sha256(text.as_bytes())[..4])
}

/// A non-empty string field.
pub(crate) fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

/// The first `n` characters of the first line that is not empty.
pub(crate) fn short(text: &str, n: usize) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(n)
        .collect()
}

/// Media type from a file name.
pub(crate) fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "heic" => "image/heic",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/m4a",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// A tool call in one line: `<name>: <the main argument>`.
pub(crate) fn tool_text(name: &str, input: &Value) -> String {
    let main = [
        "command",
        "query",
        "url",
        "path",
        "file_path",
        "code",
        "prompt",
        "description",
        "title",
    ]
    .iter()
    .find_map(|k| input.get(*k).and_then(Value::as_str));
    match main {
        Some(m) => format!("{name}: {m}"),
        None if input.is_null() => format!("{name}:"),
        None => format!("{name}: {input}"),
    }
}

/// Who wrote a node of a message tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// The person.
    User,
    /// The model.
    Assistant,
    /// System, tool or structural node.
    Other,
}

/// One node of a message tree.
#[derive(Debug, Clone)]
pub(crate) struct TreeNode {
    /// Node id of the source.
    pub id: String,
    /// Parent node id; unknown ids count as "no parent".
    pub parent: Option<String>,
    /// Who wrote it.
    pub role: Role,
    /// Time according to the source, ms.
    pub time: Option<i64>,
    /// Carries a message (structural nodes do not and are never chosen as the newest leaf).
    pub real: bool,
}

/// Where a node sits after [`layout`].
#[derive(Debug, Clone, Default)]
pub(crate) struct Placed {
    /// On the active path.
    pub active: bool,
    /// Its chain of parents never reaches a root (a cycle): not imported.
    pub broken: bool,
    /// For the first node of an inactive branch: the sibling on the active path.
    pub sibling_of: Option<String>,
    /// For inactive nodes: `regenerated`, `edited` or `other`.
    pub reason: Option<&'static str>,
    /// Reaction signal of 04 §7.3 for an answer on an inactive branch.
    pub reaction: Option<(&'static str, f64)>,
}

/// Result of [`layout`].
#[derive(Debug)]
pub(crate) struct Layout {
    /// Node indexes in reading order: the active path in its order, inactive nodes by time.
    pub order: Vec<usize>,
    /// One entry per node.
    pub placed: Vec<Placed>,
}

/// The walk from the leaf to the root runs in a circle (`E_FORMAT_CYCLE`).
#[derive(Debug)]
pub(crate) struct Cycle;

/// Rebuild the active path of a message tree (04 §15.8): start at `current` (or, without one, at
/// the leaf with the latest time), walk up over `parent`, and mark everything else as an inactive
/// branch with its reason and reaction signal.
#[allow(
    clippy::too_many_lines,
    reason = "the four steps of 04 §15.8 share their index tables"
)]
pub(crate) fn layout(
    nodes: &[TreeNode],
    current: Option<&str>,
) -> std::result::Result<Layout, Cycle> {
    let n = nodes.len();
    let index: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, x)| (x.id.as_str(), i))
        .collect();
    let parent: Vec<Option<usize>> = nodes
        .iter()
        .map(|x| x.parent.as_deref().and_then(|p| index.get(p).copied()))
        .collect();
    // Depth of every node; `None` when its parents run in a circle.
    let mut depth: Vec<Option<u32>> = vec![None; n];
    let mut state = vec![0_u8; n]; // 0 unknown, 1 on the current walk, 2 done
    for start in 0..n {
        if state[start] == 2 {
            continue;
        }
        let mut chain = Vec::new();
        let mut cur = Some(start);
        let base = loop {
            match cur {
                None => break Some(0_u32),
                Some(c) if state[c] == 2 => break depth[c].map(|d| d.saturating_add(1)),
                Some(c) if state[c] == 1 => break None,
                Some(c) => {
                    state[c] = 1;
                    chain.push(c);
                    cur = parent[c];
                }
            }
        };
        let mut d = base;
        for &c in chain.iter().rev() {
            depth[c] = d;
            state[c] = 2;
            d = d.map(|x| x.saturating_add(1));
        }
    }
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, p) in parent.iter().enumerate() {
        if let Some(p) = p {
            kids[*p].push(i);
        }
    }
    let mut placed = vec![Placed::default(); n];
    for (i, p) in placed.iter_mut().enumerate() {
        p.broken = depth[i].is_none();
    }
    // A node with a message somewhere below it is no leaf, even when only structural nodes hang
    // directly under it.
    let mut below = vec![false; n];
    let mut deepest_first: Vec<usize> = (0..n).filter(|&i| depth[i].is_some()).collect();
    deepest_first.sort_by_key(|&i| std::cmp::Reverse(depth[i]));
    for &i in &deepest_first {
        if nodes[i].real || below[i] {
            if let Some(p) = parent[i] {
                below[p] = true;
            }
        }
    }
    let leaf = current.and_then(|c| index.get(c).copied()).or_else(|| {
        (0..n)
            .filter(|&i| nodes[i].real && !below[i])
            .max_by_key(|&i| (nodes[i].time.unwrap_or(i64::MIN), depth[i].unwrap_or(0), i))
    });
    let Some(leaf) = leaf else {
        return Ok(Layout {
            order: Vec::new(),
            placed,
        });
    };
    if placed[leaf].broken {
        return Err(Cycle);
    }
    let mut cur = Some(leaf);
    let mut steps = 0_u32;
    let mut active_child: HashMap<Option<usize>, usize> = HashMap::new();
    while let Some(c) = cur {
        placed[c].active = true;
        active_child.insert(parent[c], c);
        cur = parent[c];
        steps += 1;
        if steps > 100_000 {
            return Err(Cycle);
        }
    }
    // Inactive branches: the first node of each one hangs under an active node (or under no node).
    for root in 0..n {
        if placed[root].active
            || placed[root].broken
            || parent[root].is_some_and(|p| !placed[p].active)
        {
            continue;
        }
        let sibling = active_child.get(&parent[root]).copied();
        let role = nodes[root].role;
        let reason = match (sibling, role) {
            (None, _) => "other",
            (Some(_), Role::User) => "edited",
            (Some(_), _) => "regenerated",
        };
        let conf = match (role, sibling.map(|s| nodes[s].role)) {
            (Role::Assistant, Some(Role::Assistant)) => Some(0.9),
            (Role::User, Some(Role::User)) => Some(0.7),
            _ => None,
        };
        placed[root].sibling_of = sibling.map(|s| nodes[s].id.clone());
        // Answers up to the next message of the person belong to the rejected attempt.
        let mut stack = vec![(root, true)];
        while let Some((x, open)) = stack.pop() {
            placed[x].reason = Some(reason);
            if open && nodes[x].role == Role::Assistant {
                placed[x].reaction = conf.map(|c| ("rejected", c));
            }
            for &k in &kids[x] {
                stack.push((k, open && nodes[k].role != Role::User));
            }
        }
    }
    let mut order: Vec<usize> = (0..n).filter(|&i| !placed[i].broken).collect();
    order.sort_by_key(|&i| (depth[i], i));
    let mut key = vec![i64::MIN; n];
    for &i in &order {
        let up = parent[i].map_or(i64::MIN, |p| key[p]);
        key[i] = nodes[i].time.unwrap_or(up).max(up);
    }
    order.sort_by_key(|&i| (key[i], depth[i], i));
    Ok(Layout { order, placed })
}

/// Attach the file-level counters to the first conversation (`conv.meta.file_warnings`): the
/// shared structs have no place for warnings that concern the whole input.
pub(crate) fn attach_file_warnings(parsed: &mut [crate::ingest::Parsed], warn: &Warnings) {
    if warn.is_empty() {
        return;
    }
    if let Some(first) = parsed.first_mut() {
        if !first.conv.meta.is_object() {
            first.conv.meta = serde_json::json!({});
        }
        first.conv.meta["file_warnings"] = warn.to_json();
    }
}

/// `E_FORMAT_DRIFT` (04 §S2): more than 20 % of the units are broken, and at least 50.
pub(crate) fn drift(units: u64, skipped: u64, warn: &mut Warnings) {
    if skipped >= 50 && skipped.saturating_mul(5) > units {
        warn.add("E_FORMAT_DRIFT");
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_raw_string_hashes,
    clippy::cast_possible_truncation,
    clippy::too_many_lines,
    reason = "tests"
)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// What [`for_each_item`] hands over and whether it ends with an error.
    fn whole(text: &[u8]) -> (Vec<Value>, bool) {
        let mut seen = Vec::new();
        let res = for_each_item(text, |v| seen.push(v));
        (seen, res.is_err())
    }

    /// The same for [`for_each_located`], with the place of every element.
    fn located(text: &[u8]) -> (Vec<Value>, bool, Vec<(u64, u64)>) {
        let (mut seen, mut places) = (Vec::new(), Vec::new());
        let res = for_each_located(text, |offset, len, v| {
            seen.push(v);
            places.push((offset, len));
        });
        (seen, res.is_err(), places)
    }

    fn nested(depth: usize) -> String {
        format!("[{}1{}]", "[".repeat(depth), "]".repeat(depth))
    }

    #[test]
    fn located_reading_hands_over_what_the_whole_array_reader_does() {
        let mut cases: Vec<String> = [
            r#"[]"#,
            r#"  [ ]  "#,
            r#"[{"a":1},{"b":[1,2,{"c":"]}"}]}]"#,
            r#"[ {"a":"x\"y\\"} , "s" , 12.5e3 , true , null , [] , {} ]"#,
            "[\n  {\"a\": \"zürich \\u00e9 \\\\\"},\r\n\t{\"b\": 2}\n]\n",
            r#"[{"a":1} {"b":2}]"#,
            r#"[{"a":1},]"#,
            r#"[{"a":1},,{"b":2}]"#,
            r#"[{"a":1},{"b":2}"#,
            r#"[{"a":1},{"b":"#,
            r#"[{"a":1},{"b":[}]"#,
            r#"[{"a":1}]]"#,
            r#"[{"a":1}] x"#,
            r#"[{"a":1}]{"b":2}"#,
            r#"[1 2]"#,
            r#"[1"#,
            r#"[1,2"#,
            r#"[12a, 3]"#,
            r#"["open"#,
            r#"["a" "b"]"#,
            r#"[tru]"#,
            r#"{"a":[1]}"#,
            r#""text""#,
            r#""#,
            r#"   "#,
            r#"[{"a":1},{"a":1,}]"#,
            r#"[{"k":"\ud800"}]"#,
            r#"[{"a":1}}"#,
            r#"[[1,2},3]"#,
            r#"[}]"#,
            r#"[,1]"#,
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        // the nesting limit of serde_json lies at the same depth in both readers
        for depth in 120..132 {
            cases.push(nested(depth));
        }
        cases.push(format!("[1,{}", &nested(126)[1..]));
        cases.push(format!("[1,{}", &nested(127)[1..]));
        for text in &cases {
            let (a, a_err) = whole(text.as_bytes());
            let (b, b_err, places) = located(text.as_bytes());
            assert_eq!(a, b, "elements of {text}");
            assert_eq!(a_err, b_err, "error of {text}");
            for (v, (offset, len)) in b.iter().zip(&places) {
                let (from, to) = (*offset as usize, (*offset + *len) as usize);
                let again: Value = serde_json::from_slice(&text.as_bytes()[from..to]).unwrap();
                assert_eq!(&again, v, "place of an element of {text}");
            }
        }
        // a stream that is cut at any byte: the same elements, the same verdict
        let text = r#"[{"a":"x\"]"},[1,[2]],"s",3,{"b":{"c":[]}}]"#.as_bytes();
        for cut in 0..=text.len() {
            let (a, a_err) = whole(&text[..cut]);
            let (b, b_err, _) = located(&text[..cut]);
            assert_eq!((a, a_err), (b, b_err), "cut at {cut}");
        }
    }

    #[test]
    fn located_reading_tells_a_failed_read_from_broken_json() {
        struct Fails(&'static str, bool);
        impl Read for Fails {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.1 {
                    return Err(std::io::Error::other(self.0));
                }
                self.1 = true;
                let head = br#"[{"a":1},"#;
                buf[..head.len()].copy_from_slice(head);
                Ok(head.len())
            }
        }
        let mut seen = 0;
        let e = for_each_located(Fails("disk gone", false), |_, _, _| seen += 1).unwrap_err();
        assert_eq!(seen, 1);
        assert!(matches!(scan_error(e), Err(Error::Json(_))));
        let e =
            for_each_located(Fails("E_ARCHIVE_LIMIT: too much", false), |_, _, _| {}).unwrap_err();
        assert!(
            matches!(scan_error(e), Err(Error::Invalid(m)) if m.starts_with("E_ARCHIVE_LIMIT"))
        );
        let e = for_each_located(&b"[1,"[..], |_, _, _| {}).unwrap_err();
        assert!(scan_error(e).is_ok());
    }

    /// An array of `n` elements of different sizes, as one file, a folder and a ZIP.
    fn inputs(dir: &Path, n: usize) -> (Vec<Value>, [PathBuf; 3]) {
        let items: Vec<Value> = (0..n)
            .map(|i| serde_json::json!({"i": i, "pad": "x".repeat(7 * (i % 13))}))
            .collect();
        let text = serde_json::to_vec_pretty(&Value::Array(items.clone())).unwrap();
        let file = dir.join("bare.json");
        std::fs::write(&file, &text).unwrap();
        let folder = dir.join("folder");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::write(folder.join("sub/conversations.json"), &text).unwrap();
        std::fs::write(folder.join("other.txt"), b"not it").unwrap();
        let archive = dir.join("export.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let opt = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        z.start_file("other.txt", opt).unwrap();
        z.write_all(b"not it").unwrap();
        z.start_file("sub/conversations.json", opt).unwrap();
        z.write_all(&text).unwrap();
        z.finish().unwrap();
        (items, [file, folder, archive])
    }

    #[test]
    fn replay_hands_elements_back_in_any_order_from_every_kind_of_input() {
        let dir = tempfile::tempdir().unwrap();
        let n = 60;
        let (items, paths) = inputs(dir.path(), n);
        let orders: Vec<Vec<usize>> = vec![
            (0..n).collect(),
            (0..n).rev().collect(),
            (0..n).map(|i| (i * 37 + 11) % n).collect(),
            (0..n)
                .map(|i| if i % 2 == 0 { i / 2 } else { n - 1 - i / 2 })
                .collect(),
            vec![5],
            vec![],
        ];
        for path in &paths {
            let mut input = Input::open(path).unwrap();
            let entry = input
                .find(|e| is_conversations(e.base()))
                .first()
                .copied()
                .unwrap_or(0);
            let mut spans = Vec::new();
            for_each_located(input.reader(entry).unwrap(), |offset, len, _| {
                spans.push(Span { entry, offset, len });
            })
            .unwrap();
            assert_eq!(spans.len(), n);
            for order in &orders {
                // windows from "nothing may wait" to "everything may"
                for window in [0, 64, 500, u64::MAX] {
                    let asked: Vec<Span> = order.iter().map(|&i| spans[i]).collect();
                    let mut got = Vec::new();
                    input
                        .replay_within(&asked, window, |k, raw| {
                            assert_eq!(k, got.len(), "in the order asked for");
                            got.push(serde_json::from_slice::<Value>(raw).unwrap());
                            Ok(())
                        })
                        .unwrap();
                    let want: Vec<Value> = order.iter().map(|&i| items[i].clone()).collect();
                    assert_eq!(got, want, "{} window {window}", path.display());
                }
            }
            // an error of the callback stops the replay and comes back
            let mut calls = 0;
            let res = input.replay(&spans, |_, _| {
                calls += 1;
                Err(Error::Invalid("stop".into()))
            });
            assert!(matches!(res, Err(Error::Invalid(m)) if m == "stop"));
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn replay_notices_an_input_that_is_not_what_was_located() {
        let dir = tempfile::tempdir().unwrap();
        let (_, [file, _, archive]) = inputs(dir.path(), 8);
        for path in [file, archive] {
            let mut input = Input::open(&path).unwrap();
            let entry = input.entries.len() - 1;
            let beyond = Span {
                entry,
                offset: input.entries[entry].size + 10,
                len: 4,
            };
            assert!(input.replay(&[beyond], |_, _| Ok(())).is_err());
        }
    }
}
