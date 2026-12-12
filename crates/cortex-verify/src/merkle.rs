//! Merkle tree exactly as RFC 9162 §2.1 (06 §2.4): leaf `H(0x00 ‖ d)`, node `H(0x01 ‖ l ‖ r)`,
//! split at the largest power of two below `n`, never duplicating a node.

use crate::hash::{sha256, Hash};
use sha2::{Digest, Sha256};

/// Leaf hash `H(0x00 ‖ data)`.
#[must_use]
pub fn leaf(data: &[u8]) -> Hash {
    let mut h = Sha256::new();
    h.update([0u8]);
    h.update(data);
    h.finalize().into()
}

/// Interior node `H(0x01 ‖ left ‖ right)`.
#[must_use]
pub fn node(left: &Hash, right: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update([1u8]);
    h.update(left);
    h.update(right);
    h.finalize().into()
}

fn split(n: usize) -> usize {
    let mut k = 1usize;
    while k * 2 < n {
        k *= 2;
    }
    k
}

fn mth_leaves(leaves: &[Hash]) -> Hash {
    match leaves.len() {
        0 => sha256(b""),
        1 => leaves[0],
        n => {
            let k = split(n);
            node(&mth_leaves(&leaves[..k]), &mth_leaves(&leaves[k..]))
        }
    }
}

/// Merkle tree head `MTH(D)` over raw leaf data.
#[must_use]
pub fn mth<T: AsRef<[u8]>>(data: &[T]) -> Hash {
    let leaves: Vec<Hash> = data.iter().map(|d| leaf(d.as_ref())).collect();
    mth_leaves(&leaves)
}

fn path_leaves(m: usize, leaves: &[Hash], out: &mut Vec<Hash>) {
    let n = leaves.len();
    if n <= 1 {
        return;
    }
    let k = split(n);
    if m < k {
        path_leaves(m, &leaves[..k], out);
        out.push(mth_leaves(&leaves[k..]));
    } else {
        path_leaves(m - k, &leaves[k..], out);
        out.push(mth_leaves(&leaves[..k]));
    }
}

/// Audit path `PATH(m, D)` (RFC 9162 §2.1.3.1). Empty when `m` is out of range.
#[must_use]
pub fn path<T: AsRef<[u8]>>(m: usize, data: &[T]) -> Vec<Hash> {
    if m >= data.len() {
        return Vec::new();
    }
    let leaves: Vec<Hash> = data.iter().map(|d| leaf(d.as_ref())).collect();
    let mut out = Vec::new();
    path_leaves(m, &leaves, &mut out);
    out
}

/// Verify an inclusion proof (RFC 9162 §2.1.3.2). `leaf_hash` is `leaf(entry_hash)`.
#[must_use]
pub fn verify_path(index: u64, size: u64, leaf_hash: &Hash, audit: &[Hash], root: &Hash) -> bool {
    if index >= size {
        return false;
    }
    let (mut fnode, mut snode, mut r) = (index, size - 1, *leaf_hash);
    for c in audit {
        if snode == 0 {
            return false;
        }
        if fnode & 1 == 1 || fnode == snode {
            r = node(c, &r);
            if fnode & 1 == 0 {
                loop {
                    fnode >>= 1;
                    snode >>= 1;
                    if fnode & 1 == 1 || fnode == 0 {
                        break;
                    }
                }
            }
        } else {
            r = node(&r, c);
        }
        fnode >>= 1;
        snode >>= 1;
    }
    snode == 0 && r == *root
}
