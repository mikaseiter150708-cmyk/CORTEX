//! Names made comparable (05 §6.1): the normal form, trigram overlap, Jaro-Winkler.

use std::collections::BTreeSet;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Legal forms that say nothing about which organization it is (§6.1).
pub const LEGAL_FORMS: [&str; 8] = ["gmbh", "ag", "inc", "ltd", "llc", "sa", "sàrl", "sarl"];

fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfkd().filter(|c| !is_combining_mark(*c)) {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if c == '.' && out.chars().last().is_some_and(|p| p.is_ascii_digit()) {
            // the dot of a version number stays with its digits
            out.push('.');
        } else {
            out.push(' ');
        }
    }
    out
}

fn is_version(token: &str) -> bool {
    let t = token.strip_prefix('v').unwrap_or(token);
    !t.is_empty()
        && t.split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Lowercase, without diacritics, punctuation as spaces. Version numbers and legal forms stay: this
/// is the form objects of facts are compared in.
#[must_use]
pub fn norm_text(s: &str) -> String {
    fold(s)
        .split_whitespace()
        .map(|t| t.trim_matches('.'))
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `norm` of §6.1: lowercase, no diacritics, no punctuation, legal forms and trailing version
/// numbers removed. A name that consists of nothing else keeps its words.
#[must_use]
pub fn norm_name(s: &str) -> String {
    let full = norm_text(s);
    let mut words: Vec<&str> = full
        .split(' ')
        .filter(|t| !LEGAL_FORMS.contains(t))
        .collect();
    while words.len() > 1 && words.last().is_some_and(|t| is_version(t)) {
        words.pop();
    }
    if words.is_empty() {
        full
    } else {
        words.join(" ")
    }
}

/// The words of a normal form.
#[must_use]
pub fn words(norm: &str) -> Vec<&str> {
    norm.split(' ').filter(|t| !t.is_empty()).collect()
}

fn trigrams(s: &str) -> BTreeSet<[char; 3]> {
    let padded: Vec<char> = format!("  {s} ").chars().collect();
    padded.windows(3).map(|w| [w[0], w[1], w[2]]).collect()
}

/// Jaccard overlap of the character trigrams of two normal forms.
#[must_use]
pub fn trigram_jaccard(a: &str, b: &str) -> f64 {
    let (x, y) = (trigrams(a), trigrams(b));
    let both = x.intersection(&y).count();
    let any = x.union(&y).count();
    if any == 0 {
        0.0
    } else {
        ratio(both, any)
    }
}

/// `a / b` for two small counts.
#[must_use]
pub fn ratio(a: usize, b: usize) -> f64 {
    if b == 0 {
        return 0.0;
    }
    f64::from(u32::try_from(a).unwrap_or(u32::MAX))
        / f64::from(u32::try_from(b).unwrap_or(u32::MAX))
}

/// Jaro similarity.
fn jaro(a: &[char], b: &[char]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let window = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut b_used = vec![false; b.len()];
    let mut a_matched: Vec<char> = Vec::new();
    for (i, ca) in a.iter().enumerate() {
        let lo = i.saturating_sub(window);
        let hi = (i + window + 1).min(b.len());
        for j in lo..hi {
            if !b_used[j] && b[j] == *ca {
                b_used[j] = true;
                a_matched.push(*ca);
                break;
            }
        }
    }
    let m = a_matched.len();
    if m == 0 {
        return 0.0;
    }
    let b_matched: Vec<char> = b
        .iter()
        .zip(&b_used)
        .filter(|(_, used)| **used)
        .map(|(c, _)| *c)
        .collect();
    let transpositions = a_matched
        .iter()
        .zip(&b_matched)
        .filter(|(x, y)| x != y)
        .count()
        / 2;
    (ratio(m, a.len()) + ratio(m, b.len()) + ratio(m - transpositions, m)) / 3.0
}

/// Jaro-Winkler similarity of two normal forms (prefix weight 0.1, up to four characters).
#[must_use]
pub fn jaro_winkler(a: &str, b: &str) -> f64 {
    let (left, right): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let sim = jaro(&left, &right);
    let prefix = left
        .iter()
        .zip(&right)
        .take(4)
        .take_while(|(p, q)| p == q)
        .count();
    sim + ratio(prefix, 10) * (1.0 - sim)
}

/// Does `finer` say what `coarser` says and more: the same words at the start, or every word of
/// `coarser` and at least one more (`Blender` → `Blender 4.2`, §7.2 "Verfeinerung")?
#[must_use]
pub fn refines(finer: &str, coarser: &str) -> bool {
    let (f, c) = (words(finer), words(coarser));
    if c.is_empty() || f.len() <= c.len() {
        return false;
    }
    f.starts_with(&c) || c.iter().all(|w| f.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_forms() {
        assert_eq!(norm_name("Tauri v2"), "tauri");
        assert_eq!(norm_name("tauri 2"), "tauri");
        assert_eq!(norm_name("Blender 4.2"), "blender");
        assert_eq!(norm_name("Clx Visuals GmbH"), "clx visuals");
        assert_eq!(norm_name("Zürich"), "zurich");
        assert_eq!(norm_name("Café  Noir, Sàrl"), "cafe noir");
        assert_eq!(norm_name("Cinema 4D"), "cinema 4d");
        assert_eq!(norm_name("4.2"), "4.2", "a bare version keeps its words");
        assert_eq!(norm_name("AG"), "ag");
        assert_eq!(norm_text("Blender 4.2!"), "blender 4.2");
        assert_eq!(norm_text("  Winterthur. "), "winterthur");
    }

    #[test]
    fn similarities() {
        assert!((jaro_winkler("tauri", "tauri") - 1.0).abs() < 1e-9);
        // the classic pair
        assert!((jaro_winkler("martha", "marhta") - 0.9611).abs() < 1e-3);
        assert!((jaro_winkler("dixon", "dicksonx") - 0.8133).abs() < 1e-3);
        assert!(jaro_winkler("apple", "blender") < 0.6);
        assert!(trigram_jaccard("tauri", "tauri") > 0.99);
        assert!(trigram_jaccard("sara", "sara keller") < 0.5);
        assert!(trigram_jaccard("clx visuals", "clx visual") >= 0.5);
        assert!(trigram_jaccard("blender", "houdini") < 0.1);
    }

    #[test]
    fn refinement() {
        assert!(refines("blender 4.2", "blender"));
        assert!(refines("zurich oerlikon", "zurich"));
        assert!(!refines("blender", "blender 4.2"));
        assert!(!refines("blender", "blender"));
        assert!(!refines("houdini 20", "blender"));
    }
}
