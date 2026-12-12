//! `OpenTimestamps` detached files (06 §4.3): parse, serialize byte-identically, apply operations,
//! and check a Bitcoin block header. Only standard hashes; no own cryptography.

use sha2::{Digest, Sha256};
use thiserror::Error;

/// File magic.
pub const MAGIC: &[u8] = b"\x00OpenTimestamps\x00\x00Proof\x00\xbf\x89\xe2\xe8\x84\xe8\x92\x94";
const TAG_PENDING: [u8; 8] = [0x83, 0xdf, 0xe3, 0x0d, 0x2e, 0xf9, 0x0c, 0x8e];
const TAG_BITCOIN: [u8; 8] = [0x05, 0x88, 0x96, 0x0d, 0x73, 0xd7, 0x19, 0x01];
const MAX_DEPTH: usize = 256;
const MAX_ARG: usize = 4096;
const MAX_MSG: usize = 4096;
const MAX_FILE: usize = 1024 * 1024;
const MAX_ATTESTATIONS: usize = 64;
const MAX_PAYLOAD: usize = 8192;
const MAX_URI: usize = 1000;

/// Parsing or checking failed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OtsError {
    /// Not an `.ots` file.
    #[error("not an OpenTimestamps file")]
    Magic,
    /// Truncated or malformed.
    #[error("malformed OpenTimestamps data: {0}")]
    Malformed(&'static str),
    /// A parser limit was hit (06 §4.3).
    #[error("OpenTimestamps file exceeds parser limits")]
    Limits,
    /// Unknown operation tag.
    #[error("unknown operation 0x{0:02x}")]
    UnknownOp(u8),
}

/// One operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// `08`
    Sha256,
    /// `02`
    Sha1,
    /// `03`
    Ripemd160,
    /// `67`
    Keccak256,
    /// `f2`
    Reverse,
    /// `f3`
    Hexlify,
    /// `f0` append argument
    Append(Vec<u8>),
    /// `f1` prepend argument
    Prepend(Vec<u8>),
}

impl Op {
    fn tag(&self) -> u8 {
        match self {
            Self::Sha256 => 0x08,
            Self::Sha1 => 0x02,
            Self::Ripemd160 => 0x03,
            Self::Keccak256 => 0x67,
            Self::Reverse => 0xf2,
            Self::Hexlify => 0xf3,
            Self::Append(_) => 0xf0,
            Self::Prepend(_) => 0xf1,
        }
    }

    /// Apply to a message.
    #[must_use]
    pub fn apply(&self, msg: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha256 => Sha256::digest(msg).to_vec(),
            Self::Sha1 => sha1::Sha1::digest(msg).to_vec(),
            Self::Ripemd160 => ripemd::Ripemd160::digest(msg).to_vec(),
            Self::Keccak256 => sha3::Keccak256::digest(msg).to_vec(),
            Self::Reverse => msg.iter().rev().copied().collect(),
            Self::Hexlify => hex::encode(msg).into_bytes(),
            Self::Append(a) => [msg, a].concat(),
            Self::Prepend(a) => [a.as_slice(), msg].concat(),
        }
    }
}

/// An attestation at a leaf of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attestation {
    /// A calendar promises to anchor the message later.
    Pending {
        /// Calendar URI.
        uri: String,
    },
    /// The message is the Merkle root of the Bitcoin block at this height.
    Bitcoin {
        /// Block height.
        height: u64,
    },
    /// Kept as is, shown as "unknown attestation".
    Unknown {
        /// 8-byte tag.
        tag: [u8; 8],
        /// Raw payload.
        payload: Vec<u8>,
    },
}

/// A timestamp: the message at this node, its attestations and branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timestamp {
    /// Message at this node.
    pub msg: Vec<u8>,
    /// Attestations in file order.
    pub attestations: Vec<Attestation>,
    /// Operations with their child timestamps, in file order.
    pub ops: Vec<(Op, Timestamp)>,
}

/// A detached `.ots` file for a SHA-256 file digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetachedFile {
    /// SHA-256 of the stamped file (here: `stamped_digest`).
    pub digest: [u8; 32],
    /// The tree.
    pub timestamp: Timestamp,
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
    attestations: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, OtsError> {
        let v = *self.b.get(self.p).ok_or(OtsError::Malformed("truncated"))?;
        self.p += 1;
        Ok(v)
    }
    fn bytes(&mut self, n: usize) -> Result<&[u8], OtsError> {
        let v = self
            .b
            .get(self.p..self.p + n)
            .ok_or(OtsError::Malformed("truncated"))?;
        self.p += n;
        Ok(v)
    }
    fn varuint(&mut self) -> Result<u64, OtsError> {
        let (mut v, mut shift) = (0u64, 0u32);
        loop {
            let c = self.byte()?;
            if shift > 63 {
                return Err(OtsError::Limits);
            }
            v |= u64::from(c & 0x7f) << shift;
            if c & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
        }
    }
    fn varbytes(&mut self, max: usize) -> Result<Vec<u8>, OtsError> {
        let n = usize::try_from(self.varuint()?).map_err(|_| OtsError::Limits)?;
        if n > max {
            return Err(OtsError::Limits);
        }
        Ok(self.bytes(n)?.to_vec())
    }

    fn attestation(&mut self) -> Result<Attestation, OtsError> {
        self.attestations += 1;
        if self.attestations > MAX_ATTESTATIONS {
            return Err(OtsError::Limits);
        }
        let tag: [u8; 8] = self
            .bytes(8)?
            .try_into()
            .map_err(|_| OtsError::Malformed("tag"))?;
        let payload = self.varbytes(MAX_PAYLOAD)?;
        let mut r = Reader {
            b: &payload,
            p: 0,
            attestations: 0,
        };
        let att = match tag {
            TAG_PENDING => {
                let uri = r.varbytes(MAX_URI)?;
                let uri = String::from_utf8(uri).map_err(|_| OtsError::Malformed("uri"))?;
                if !uri.bytes().all(|c| c.is_ascii_graphic()) {
                    return Err(OtsError::Malformed("uri"));
                }
                Attestation::Pending { uri }
            }
            TAG_BITCOIN => Attestation::Bitcoin {
                height: r.varuint()?,
            },
            _ => return Ok(Attestation::Unknown { tag, payload }),
        };
        if r.p != payload.len() {
            return Err(OtsError::Malformed("trailing attestation bytes"));
        }
        Ok(att)
    }

    fn op(&mut self, tag: u8) -> Result<Op, OtsError> {
        Ok(match tag {
            0x08 => Op::Sha256,
            0x02 => Op::Sha1,
            0x03 => Op::Ripemd160,
            0x67 => Op::Keccak256,
            0xf2 => Op::Reverse,
            0xf3 => Op::Hexlify,
            0xf0 => Op::Append(self.varbytes(MAX_ARG)?),
            0xf1 => Op::Prepend(self.varbytes(MAX_ARG)?),
            t => return Err(OtsError::UnknownOp(t)),
        })
    }

    fn timestamp(&mut self, msg: Vec<u8>, depth: usize) -> Result<Timestamp, OtsError> {
        if depth > MAX_DEPTH || msg.len() > MAX_MSG {
            return Err(OtsError::Limits);
        }
        let mut ts = Timestamp {
            msg,
            attestations: Vec::new(),
            ops: Vec::new(),
        };
        let mut tag = self.byte()?;
        while tag == 0xff {
            let t = self.byte()?;
            self.item(&mut ts, t, depth)?;
            tag = self.byte()?;
        }
        self.item(&mut ts, tag, depth)?;
        Ok(ts)
    }

    fn item(&mut self, ts: &mut Timestamp, tag: u8, depth: usize) -> Result<(), OtsError> {
        if tag == 0x00 {
            ts.attestations.push(self.attestation()?);
        } else {
            let op = self.op(tag)?;
            let next = op.apply(&ts.msg);
            let child = self.timestamp(next, depth + 1)?;
            ts.ops.push((op, child));
        }
        Ok(())
    }
}

fn put_varuint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = u8::try_from(v & 0x7f).unwrap_or(0);
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn put_varbytes(out: &mut Vec<u8>, b: &[u8]) {
    put_varuint(out, b.len() as u64);
    out.extend_from_slice(b);
}

fn put_attestation(out: &mut Vec<u8>, a: &Attestation) {
    let mut payload = Vec::new();
    let tag = match a {
        Attestation::Pending { uri } => {
            put_varbytes(&mut payload, uri.as_bytes());
            TAG_PENDING
        }
        Attestation::Bitcoin { height } => {
            put_varuint(&mut payload, *height);
            TAG_BITCOIN
        }
        Attestation::Unknown { tag, payload: p } => {
            payload.clone_from(p);
            *tag
        }
    };
    out.extend_from_slice(&tag);
    put_varbytes(out, &payload);
}

fn put_op(out: &mut Vec<u8>, op: &Op) {
    out.push(op.tag());
    if let Op::Append(a) | Op::Prepend(a) = op {
        put_varbytes(out, a);
    }
}

impl Timestamp {
    fn serialize_into(&self, out: &mut Vec<u8>) {
        let n_att = self.attestations.len();
        let n_ops = self.ops.len();
        for (i, a) in self.attestations.iter().enumerate() {
            let last_item = i + 1 == n_att && n_ops == 0;
            if !last_item {
                out.push(0xff);
            }
            out.push(0x00);
            put_attestation(out, a);
        }
        for (i, (op, child)) in self.ops.iter().enumerate() {
            if i + 1 < n_ops {
                out.push(0xff);
            }
            put_op(out, op);
            child.serialize_into(out);
        }
    }

    /// Every attestation with the message it attests, depth first.
    #[must_use]
    pub fn all_attestations(&self) -> Vec<(Vec<u8>, Attestation)> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<(Vec<u8>, Attestation)>) {
        for a in &self.attestations {
            out.push((self.msg.clone(), a.clone()));
        }
        for (_, c) in &self.ops {
            c.collect(out);
        }
    }
}

impl DetachedFile {
    /// Parse an `.ots` file (limits of 06 §4.3).
    pub fn parse(b: &[u8]) -> Result<Self, OtsError> {
        if b.len() > MAX_FILE {
            return Err(OtsError::Limits);
        }
        let rest = b.strip_prefix(MAGIC).ok_or(OtsError::Magic)?;
        let mut r = Reader {
            b: rest,
            p: 0,
            attestations: 0,
        };
        if r.varuint()? != 1 {
            return Err(OtsError::Malformed("major version"));
        }
        if r.byte()? != 0x08 {
            return Err(OtsError::Malformed("file hash is not SHA-256"));
        }
        let digest: [u8; 32] = r
            .bytes(32)?
            .try_into()
            .map_err(|_| OtsError::Malformed("digest"))?;
        let timestamp = r.timestamp(digest.to_vec(), 0)?;
        if r.p != rest.len() {
            return Err(OtsError::Malformed("trailing bytes"));
        }
        Ok(Self { digest, timestamp })
    }

    /// Serialize; byte-identical to the parsed input.
    #[must_use]
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        put_varuint(&mut out, 1);
        out.push(0x08);
        out.extend_from_slice(&self.digest);
        self.timestamp.serialize_into(&mut out);
        out
    }
}

/// Parse a serialized timestamp (no file header) that starts at `msg`, as calendars return it
/// (06 §4.3 steps 1 and 2). Same limits as [`DetachedFile::parse`].
pub fn parse_timestamp(msg: &[u8], body: &[u8]) -> Result<Timestamp, OtsError> {
    if body.len() > MAX_FILE {
        return Err(OtsError::Limits);
    }
    let mut r = Reader {
        b: body,
        p: 0,
        attestations: 0,
    };
    let t = r.timestamp(msg.to_vec(), 0)?;
    if r.p != body.len() {
        return Err(OtsError::Malformed("trailing bytes"));
    }
    Ok(t)
}

/// Facts read from an 80-byte Bitcoin block header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockHeader {
    /// Block hash, display order (hex).
    pub hash_hex: String,
    /// Merkle root in header byte order.
    pub merkle_root: [u8; 32],
    /// Block time, seconds.
    pub time: u32,
    /// Proof of work meets the target in `nBits`.
    pub pow_ok: bool,
}

/// Parse a header and check its proof of work (06 §4.3 step 3).
pub fn parse_header(h: &[u8]) -> Result<BlockHeader, OtsError> {
    if h.len() != 80 {
        return Err(OtsError::Malformed("header is not 80 bytes"));
    }
    let hash: [u8; 32] = Sha256::digest(Sha256::digest(h)).into();
    let merkle_root: [u8; 32] = h[36..68]
        .try_into()
        .map_err(|_| OtsError::Malformed("header"))?;
    let time = u32::from_le_bytes([h[68], h[69], h[70], h[71]]);
    let bits = u32::from_le_bytes([h[72], h[73], h[74], h[75]]);
    // target = mantissa * 256^(exponent-3), as 32 big-endian bytes
    let exp = (bits >> 24) as usize;
    let mant = bits & 0x007f_ffff;
    let mut target = [0u8; 32];
    let pow_ok = if bits & 0x0080_0000 != 0 || !(3..=32).contains(&exp) || mant == 0 {
        false
    } else {
        let m = mant.to_be_bytes(); // [0, b1, b2, b3]
        for (i, byte) in m[1..].iter().enumerate() {
            let pos = 32 - exp + i;
            if let Some(t) = target.get_mut(pos) {
                *t = *byte;
            }
        }
        let mut be = hash;
        be.reverse();
        be <= target
    };
    let mut disp = hash;
    disp.reverse();
    Ok(BlockHeader {
        hash_hex: hex::encode(disp),
        merkle_root,
        time,
        pow_ok,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_recursion_hits_limits_not_stack() {
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&[1, 0x08]);
        b.extend_from_slice(&[0u8; 32]);
        b.extend(std::iter::repeat_n(0xf2u8, 10_000));
        assert_eq!(DetachedFile::parse(&b), Err(OtsError::Limits));
        let big = vec![0u8; 2 * 1024 * 1024];
        assert_eq!(DetachedFile::parse(&big), Err(OtsError::Limits));
    }

    #[test]
    fn round_trip_built_tree() {
        let d = [7u8; 32];
        let leaf = Timestamp {
            msg: vec![],
            attestations: vec![Attestation::Pending {
                uri: "https://a.example".into(),
            }],
            ops: vec![],
        };
        let mut t = Timestamp {
            msg: d.to_vec(),
            attestations: vec![],
            ops: vec![],
        };
        let child_msg = Op::Append(vec![1, 2]).apply(&d);
        t.ops.push((
            Op::Append(vec![1, 2]),
            Timestamp {
                msg: child_msg,
                ..leaf
            },
        ));
        let f = DetachedFile {
            digest: d,
            timestamp: t,
        };
        let b = f.serialize();
        assert_eq!(DetachedFile::parse(&b).ok(), Some(f));
    }
}
