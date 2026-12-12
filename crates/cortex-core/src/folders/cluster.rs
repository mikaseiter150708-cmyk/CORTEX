//! Clustering for folder proposals (05 §17.2): HDBSCAN over the cosine distance of unit vectors, the
//! cohesion of a cluster, and the matching of new clusters with the folders that exist.
//!
//! Everything here is plain arithmetic on vectors that are already loaded: no store, no clock, no
//! randomness. The same vectors in the same order give the same clusters.

use std::collections::{BTreeMap, BTreeSet};

/// `min_cluster_size` of §17.2.
pub const MIN_CLUSTER_SIZE: usize = 6;
/// `min_samples` of §17.2.
pub const MIN_SAMPLES: usize = 3;
/// Jaccard of members from which a new cluster is the same folder as before (§17.2).
pub const SAME_FOLDER_JACCARD: f64 = 0.5;

/// Dot product of two vectors of the same length (the cosine, for unit vectors).
#[must_use]
pub fn dot(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum()
}

/// The normalised mean of unit vectors; `None` for no vectors or a mean without direction.
#[must_use]
pub fn centroid<'a, I: IntoIterator<Item = &'a [f32]>>(vectors: I) -> Option<Vec<f32>> {
    let mut sum: Vec<f64> = Vec::new();
    for v in vectors {
        if sum.is_empty() {
            sum = vec![0.0; v.len()];
        }
        if v.len() != sum.len() {
            continue;
        }
        for (s, x) in sum.iter_mut().zip(v) {
            *s += f64::from(*x);
        }
    }
    let norm = sum.iter().map(|x| x * x).sum::<f64>().sqrt();
    if sum.is_empty() || !norm.is_finite() || norm <= 0.0 {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a component of a unit vector fits f32"
    )]
    let out = sum.iter().map(|x| (x / norm) as f32).collect();
    Some(out)
}

/// Cohesion of a cluster (§17.2): the mean cosine of its members to their centroid.
#[must_use]
pub fn cohesion(members: &[&[f32]]) -> f64 {
    let Some(c) = centroid(members.iter().copied()) else {
        return 0.0;
    };
    #[allow(clippy::cast_precision_loss, reason = "a member count")]
    let n = members.len() as f64;
    members.iter().map(|m| dot(m, &c)).sum::<f64>() / n
}

/// Largest finite lambda (1 / distance): two identical points part at this value.
const LAMBDA_MAX: f64 = 1e12;

fn lambda(distance: f64) -> f64 {
    if distance <= 1.0 / LAMBDA_MAX {
        LAMBDA_MAX
    } else {
        1.0 / distance
    }
}

/// One merge of the single-linkage tree: the two nodes joined, at which distance, how many points.
#[derive(Debug, Clone, Copy)]
struct Merge {
    left: usize,
    right: usize,
    distance: f64,
    size: usize,
}

struct Tree {
    n: usize,
    merges: Vec<Merge>,
}

impl Tree {
    fn size(&self, node: usize) -> usize {
        if node < self.n {
            1
        } else {
            self.merges[node - self.n].size
        }
    }

    fn leaves(&self, node: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![node];
        while let Some(x) = stack.pop() {
            if x < self.n {
                out.push(x);
            } else {
                let m = self.merges[x - self.n];
                stack.push(m.left);
                stack.push(m.right);
            }
        }
        out
    }
}

fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

/// The single-linkage tree over the mutual reachability distance.
fn linkage(distance: &dyn Fn(usize, usize) -> f64, n: usize, min_samples: usize) -> Tree {
    // core distance: the distance to the `min_samples`-th nearest point, the point itself included
    let k = min_samples.clamp(1, n) - 1;
    let core: Vec<f64> = (0..n)
        .map(|i| {
            let mut d: Vec<f64> = (0..n)
                .map(|j| if i == j { 0.0 } else { distance(i, j) })
                .collect();
            d.sort_by(f64::total_cmp);
            d[k]
        })
        .collect();
    let reach = |i: usize, j: usize| distance(i, j).max(core[i]).max(core[j]);
    // Prim's minimum spanning tree
    let mut in_tree = vec![false; n];
    let mut best = vec![f64::INFINITY; n];
    let mut from = vec![0usize; n];
    let mut edges: Vec<(f64, usize, usize)> = Vec::with_capacity(n.saturating_sub(1));
    let mut current = 0usize;
    in_tree[0] = true;
    for _ in 1..n {
        for j in 0..n {
            if !in_tree[j] {
                let d = reach(current, j);
                if d < best[j] {
                    best[j] = d;
                    from[j] = current;
                }
            }
        }
        let Some(next) = (0..n)
            .filter(|j| !in_tree[*j])
            .min_by(|a, b| best[*a].total_cmp(&best[*b]).then(a.cmp(b)))
        else {
            break;
        };
        in_tree[next] = true;
        edges.push((best[next], from[next].min(next), from[next].max(next)));
        current = next;
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    // union the edges in rising order: every union is a node of the tree
    let mut parent: Vec<usize> = (0..n).collect();
    let mut node_of: Vec<usize> = (0..n).collect();
    let mut merges: Vec<Merge> = Vec::with_capacity(edges.len());
    for (w, a, b) in edges {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        if ra == rb {
            continue;
        }
        let (left, right) = (node_of[ra], node_of[rb]);
        let size_of = |node: usize| {
            if node < n {
                1
            } else {
                merges[node - n].size
            }
        };
        let size = size_of(left) + size_of(right);
        merges.push(Merge {
            left,
            right,
            distance: w,
            size,
        });
        parent[rb] = ra;
        node_of[ra] = n + merges.len() - 1;
    }
    Tree { n, merges }
}

/// A cluster of the condensed tree.
#[derive(Debug, Clone, Default)]
struct Condensed {
    parent: Option<usize>,
    children: Vec<usize>,
    birth: f64,
    stability: f64,
}

/// HDBSCAN (Campello, Moulavi, Sander 2013) with the "excess of mass" selection.
///
/// `distance(i, j)` is the distance of points `i` and `j` (symmetric, ≥ 0), `n` the number of points.
/// Returns one label per point: `Some(cluster)` or `None` for noise. Clusters are numbered from 0 in
/// the order of their first point.
///
/// When the tree never splits into two clusters of at least `min_cluster_size` there is at most one
/// subject. With `single_epsilon` set, the points that stay together up to that distance then form
/// the one cluster (if they are `min_cluster_size` or more); without it they are all noise.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "the four stages of one algorithm, in order"
)]
pub fn hdbscan(
    distance: &dyn Fn(usize, usize) -> f64,
    n: usize,
    min_cluster_size: usize,
    min_samples: usize,
    single_epsilon: Option<f64>,
) -> Vec<Option<usize>> {
    let mcs = min_cluster_size.max(2);
    if n < mcs {
        return vec![None; n];
    }
    let tree = linkage(distance, n, min_samples);
    let Some(root) = tree.merges.len().checked_sub(1).map(|i| i + n) else {
        return vec![None; n];
    };
    if tree.size(root) < n {
        // cannot happen with finite distances: the spanning tree reaches every point
        return vec![None; n];
    }
    // condense: walk down from the root; a side smaller than `mcs` falls out of its cluster
    let mut clusters: Vec<Condensed> = vec![Condensed::default()];
    let mut point_cluster: Vec<usize> = vec![0; n];
    // the lambda at which each point leaves its cluster
    let mut point_lambda: Vec<f64> = vec![0.0; n];
    let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
    while let Some((node, cid)) = stack.pop() {
        if node < n {
            point_cluster[node] = cid;
            continue;
        }
        let m = tree.merges[node - n];
        let lam = lambda(m.distance);
        let (sl, sr) = (tree.size(m.left), tree.size(m.right));
        #[allow(clippy::cast_precision_loss, reason = "point counts")]
        let leaving = |count: usize| (lam - clusters[cid].birth).max(0.0) * count as f64;
        match (sl >= mcs, sr >= mcs) {
            (true, true) => {
                let gone = leaving(sl + sr);
                clusters[cid].stability += gone;
                for side in [m.left, m.right] {
                    let id = clusters.len();
                    clusters.push(Condensed {
                        parent: Some(cid),
                        birth: lam,
                        ..Condensed::default()
                    });
                    clusters[cid].children.push(id);
                    stack.push((side, id));
                }
            }
            (true, false) | (false, true) => {
                let (keep, drop, dropped) = if sl >= mcs {
                    (m.left, m.right, sr)
                } else {
                    (m.right, m.left, sl)
                };
                let gone = leaving(dropped);
                clusters[cid].stability += gone;
                for p in tree.leaves(drop) {
                    point_cluster[p] = cid;
                    point_lambda[p] = lam;
                }
                stack.push((keep, cid));
            }
            (false, false) => {
                let gone = leaving(sl + sr);
                clusters[cid].stability += gone;
                for p in tree.leaves(node) {
                    point_cluster[p] = cid;
                    point_lambda[p] = lam;
                }
            }
        }
    }
    if clusters.len() == 1 {
        // no split at all: one subject at most
        let Some(eps) = single_epsilon else {
            return vec![None; n];
        };
        let cut = lambda(eps.max(0.0));
        let together = point_lambda.iter().filter(|l| **l >= cut).count();
        return point_lambda
            .iter()
            .map(|l| (together >= mcs && *l >= cut).then_some(0))
            .collect();
    }
    // excess of mass: a cluster is kept when it is more stable than what it splits into
    let mut selected = vec![false; clusters.len()];
    let mut subtree = vec![0f64; clusters.len()];
    for cid in (0..clusters.len()).rev() {
        let children = clusters[cid].children.clone();
        if children.is_empty() {
            selected[cid] = true;
            subtree[cid] = clusters[cid].stability;
            continue;
        }
        let below: f64 = children.iter().map(|c| subtree[*c]).sum();
        if cid != 0 && clusters[cid].stability >= below {
            selected[cid] = true;
            subtree[cid] = clusters[cid].stability;
            let mut down = children;
            while let Some(c) = down.pop() {
                selected[c] = false;
                down.extend(clusters[c].children.iter().copied());
            }
        } else {
            subtree[cid] = below;
        }
    }
    // label: the nearest selected cluster above each point
    let mut renumber: BTreeMap<usize, usize> = BTreeMap::new();
    let mut labels = Vec::with_capacity(n);
    for start in &point_cluster {
        let mut at = Some(*start);
        let mut found = None;
        while let Some(c) = at {
            if selected[c] {
                found = Some(c);
                break;
            }
            at = clusters[c].parent;
        }
        labels.push(found.map(|c| {
            let next = renumber.len();
            *renumber.entry(c).or_insert(next)
        }));
    }
    labels
}

/// Cluster unit vectors by cosine distance with the values of §17.2.
#[must_use]
pub fn cluster_vectors(vectors: &[&[f32]], single_epsilon: Option<f64>) -> Vec<Option<usize>> {
    let distance = |i: usize, j: usize| (1.0 - dot(vectors[i], vectors[j])).max(0.0);
    hdbscan(
        &distance,
        vectors.len(),
        MIN_CLUSTER_SIZE,
        MIN_SAMPLES,
        single_epsilon,
    )
}

/// Jaccard of two sets of member ids.
#[must_use]
pub fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let union = a.union(b).count();
    if union == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss, reason = "member counts")]
    let j = a.intersection(b).count() as f64 / union as f64;
    j
}

/// Match new clusters with existing folders by the Jaccard of their members (§17.2): pairs with at
/// least [`SAME_FOLDER_JACCARD`], each cluster and each folder at most once, the best pairs first.
///
/// Folders are disjoint and clusters are disjoint, so a cluster can reach the threshold with two
/// folders only when it is exactly their union (and the other way round); taking the pairs in falling
/// order — ties by folder id, then cluster index — then gives an assignment of the largest total, as
/// the Hungarian method would. Returns `cluster index → folder id`.
#[must_use]
pub fn match_folders(
    clusters: &[BTreeSet<String>],
    folders: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<usize, String> {
    let mut pairs: Vec<(f64, &String, usize)> = Vec::new();
    for (ci, members) in clusters.iter().enumerate() {
        for (fid, old) in folders {
            let j = jaccard(members, old);
            if j >= SAME_FOLDER_JACCARD {
                pairs.push((j, fid, ci));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)).then(a.2.cmp(&b.2)));
    let mut out: BTreeMap<usize, String> = BTreeMap::new();
    let mut used: BTreeSet<&String> = BTreeSet::new();
    for (_, fid, ci) in pairs {
        if out.contains_key(&ci) || used.contains(fid) {
            continue;
        }
        used.insert(fid);
        out.insert(ci, fid.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    /// Points on a line: three tight groups, two stragglers between them and one far away.
    fn line() -> Vec<f64> {
        let mut xs = Vec::new();
        for g in [0.0, 10.0, 20.0] {
            for i in 0..7 {
                xs.push(g + f64::from(i) * 0.1);
            }
        }
        xs.push(5.0);
        xs.push(15.2);
        xs.push(100.0);
        xs
    }

    #[test]
    fn three_groups_and_noise() {
        let xs = line();
        let d = |i: usize, j: usize| (xs[i] - xs[j]).abs();
        let labels = hdbscan(&d, xs.len(), 6, 3, None);
        assert_eq!(&labels[0..7], &[Some(0); 7]);
        assert_eq!(&labels[7..14], &[Some(1); 7]);
        assert_eq!(&labels[14..21], &[Some(2); 7]);
        // a straggler that leaves a kept cluster belongs to it (HDBSCAN*: a cluster holds every point
        // that is still in it at its birth); the far point leaves the root and is noise (label −1)
        assert_eq!(&labels[21..], &[Some(0), Some(1), None]);
        // the same input gives the same labels
        assert_eq!(labels, hdbscan(&d, xs.len(), 6, 3, None));
    }

    #[test]
    fn too_few_points_are_noise_and_one_group_is_one_cluster() {
        let xs: [f64; 5] = [0.0, 0.1, 0.2, 0.3, 0.4];
        let d = |i: usize, j: usize| (xs[i] - xs[j]).abs();
        assert_eq!(hdbscan(&d, 5, 6, 3, Some(1.0)), vec![None; 5]);
        assert_eq!(hdbscan(&d, 0, 6, 3, Some(1.0)), Vec::new());
        // eight points that never split into two clusters of six: one cluster, the far point outside
        let ys: [f64; 9] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 50.0];
        let d = |i: usize, j: usize| (ys[i] - ys[j]).abs();
        let labels = hdbscan(&d, ys.len(), 6, 3, Some(1.0));
        assert_eq!(&labels[..8], &[Some(0); 8]);
        assert_eq!(labels[8], None, "the far point is not part of it");
        // without the allowance, or when too few stay together, there is no cluster
        assert_eq!(hdbscan(&d, ys.len(), 6, 3, None), vec![None; 9]);
        assert_eq!(hdbscan(&d, ys.len(), 6, 3, Some(0.01)), vec![None; 9]);
        // identical points do not divide by zero
        let d0 = |_: usize, _: usize| 0.0;
        assert_eq!(hdbscan(&d0, 7, 6, 3, Some(1.0)), vec![Some(0); 7]);
    }

    #[test]
    fn cosine_clusters_of_unit_vectors() {
        // two bundles of directions in the plane, 90° apart
        let mut vs: Vec<Vec<f32>> = Vec::new();
        for base in [0.0f32, std::f32::consts::FRAC_PI_2] {
            for i in 0..6u8 {
                let a = base + f32::from(i) * 0.02;
                vs.push(vec![a.cos(), a.sin()]);
            }
        }
        let refs: Vec<&[f32]> = vs.iter().map(Vec::as_slice).collect();
        let labels = cluster_vectors(&refs, None);
        assert_eq!(&labels[..6], &[Some(0); 6]);
        assert_eq!(&labels[6..], &[Some(1); 6]);
        assert!(cohesion(&refs[..6]) > 0.99);
        assert!(cohesion(&refs) < 0.8);
        let c = centroid(refs[..6].iter().copied()).unwrap();
        assert!((dot(&c, &c) - 1.0).abs() < 1e-6);
        assert!(centroid(std::iter::empty::<&[f32]>()).is_none());
        assert!(cohesion(&[]).abs() < f64::EPSILON);
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn clusters_keep_their_folder_by_jaccard() {
        let folders: BTreeMap<String, BTreeSet<String>> = [
            ("fld_A".to_string(), set(&["a", "b", "c", "d"])),
            ("fld_B".to_string(), set(&["e", "f", "g", "h"])),
        ]
        .into();
        let clusters = vec![
            set(&["e", "f", "g", "x"]),      // 3/5 with B
            set(&["a", "b", "c", "d", "y"]), // 4/5 with A
            set(&["p", "q"]),                // new
        ];
        let m = match_folders(&clusters, &folders);
        assert_eq!(m.get(&0).map(String::as_str), Some("fld_B"));
        assert_eq!(m.get(&1).map(String::as_str), Some("fld_A"));
        assert!(!m.contains_key(&2));
        // one cluster that is exactly two folders: it takes one of them, deterministically
        let both = vec![set(&["a", "b", "c", "d", "e", "f", "g", "h"])];
        assert_eq!(
            match_folders(&both, &folders).get(&0).map(String::as_str),
            Some("fld_A")
        );
        // below one half: no match
        assert_eq!(
            match_folders(&[set(&["a", "z", "y", "x"])], &folders),
            BTreeMap::new()
        );
        assert!((jaccard(&set(&["a"]), &set(&["a", "b"])) - 0.5).abs() < 1e-12);
        assert!(jaccard(&set(&[]), &set(&[])).abs() < f64::EPSILON);
    }
}
