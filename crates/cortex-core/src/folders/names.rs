//! Naming folders (05 §17.3): the distinguishing words of a cluster (c-TF-IDF over what the person
//! wrote), the name without a model (the two strongest words), and the name a model gives —
//! schema `folder_names.v1` and its prompt word for word from the spec, through `llm::call`.

use crate::derive::RunTotals;
use crate::llm::call::{CallSpec, FallbackKind, Mixing};
use crate::llm::payload::SourceRecord;
use crate::llm::{AiAccess, Llm, Outcome, Refusal, Route};
use crate::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Prompt version of the naming call.
pub const PROMPT_VERSION: &str = "folder_names.v1";
/// Schema version of the naming call.
pub const SCHEMA_VERSION: &str = "folder_names.v1";
/// Name of the rule set that names folders without a model (`derivation_runs.prompt_version`).
pub const NO_AI_VERSION: &str = "folder_ctfidf.v1";
/// Distinguishing terms handed to the model per cluster.
pub const TERMS: usize = 12;
/// Conversation titles handed to the model per cluster.
pub const TITLES: usize = 6;
/// Longest folder name.
pub const MAX_NAME: usize = 32;
/// Below this confidence a cluster stays unnamed in the Inbox.
pub const MIN_CONFIDENCE: f64 = 0.5;

/// Names a folder never gets (§17.3), compared without case.
pub const BLOCKLIST: [&str; 17] = [
    "misc",
    "general",
    "other",
    "work",
    "personal",
    "stuff",
    "notes",
    "ideas",
    "chat",
    "conversations",
    "questions",
    "projects",
    "tech",
    "ai",
    "coding",
    "business",
    "life",
];

/// The JSON schema of 05 §17.3, word for word.
pub const SCHEMA_JSON: &str = r#"{
  "$id": "cortex/folder_names.v1",
  "type": "object", "required": ["folders"],
  "properties": { "folders": { "type": "array", "items": {
    "type": "object", "additionalProperties": false, "required": ["cluster", "name", "confidence"],
    "properties": {
      "cluster": { "type": "string", "pattern": "^c[0-9]+$" },
      "name": { "type": "string", "minLength": 2, "maxLength": 32 },
      "confidence": { "type": "number", "minimum": 0, "maximum": 1 },
      "same_as_cluster": { "type": ["string","null"] } } } } }
}"#;

/// The system prompt of 05 §17.3, word for word.
pub const SYSTEM: &str = r#"{{PREAMBLE}}

TASK: Name folders for groups of the user's conversations. Each cluster c1, c2, ... comes with the words the
user typically uses in it, conversation titles, project names and frequent entities.

Rules for names:
- Name each folder after what the user is actually working on, in the user's own vocabulary: a project
  name, a client, a product, a concrete activity ("Plane Riot", "LOOMseven site", "Thesis", "Running",
  "Car reels"). Use the user's language and spelling for proper names.
- 1 to 3 words, at most 32 characters, no dates, no emojis, no quotes.
- Never use generic category names: Misc, General, Other, Work, Personal, Stuff, Notes, Ideas, Chat,
  Conversations, Questions, Projects, Tech, AI, Coding, Business, Life.
- Two clusters that are clearly the same project get the same name and same_as_cluster set on the second.
- confidence below 0.5 if the material does not show one clear subject.

Return {"folders": [...]}.
"#;

/// The schema as a value.
pub fn schema() -> Result<Value> {
    Ok(serde_json::from_str(SCHEMA_JSON)?)
}

/// Is this name on the blocklist?
#[must_use]
pub fn blocked(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    BLOCKLIST.contains(&n.as_str())
}

const STOPWORDS: &[&str] = &[
    // German
    "aber", "alle", "allen", "aller", "alles", "als", "also", "auch", "auf", "aus", "bei", "bin",
    "bis", "bitte", "da", "damit", "dann", "das", "dass", "dein", "deine", "dem", "den", "denn",
    "der", "des", "die", "dies", "diese", "diesem", "diesen", "dieser", "dieses", "dir", "doch",
    "dort", "du", "durch", "ein", "eine", "einem", "einen", "einer", "eines", "er", "es", "euch",
    "für", "gegen", "hab", "habe", "haben", "hat", "hatte", "hier", "ich", "ihr", "ihre", "im",
    "immer", "in", "ist", "ja", "jetzt", "kann", "kein", "keine", "können", "mach", "mache",
    "machen", "mal", "man", "mehr", "mein", "meine", "mich", "mir", "mit", "muss", "nach", "nein",
    "nicht", "noch", "nun", "nur", "ob", "oder", "ohne", "schon", "sein", "seine", "sich", "sie",
    "sind", "so", "soll", "über", "um", "und", "uns", "unser", "unter", "vom", "von", "vor",
    "wann", "war", "was", "weil", "wenn", "wer", "werden", "wie", "wieder", "will", "wir", "wird",
    "wurde", "zu", "zum", "zur", // English
    "about", "after", "again", "all", "also", "an", "and", "any", "are", "as", "at", "be",
    "because", "been", "before", "being", "but", "by", "can", "could", "did", "do", "does",
    "doing", "done", "each", "for", "from", "get", "had", "has", "have", "he", "her", "here",
    "him", "his", "how", "if", "in", "into", "is", "it", "its", "just", "let", "make", "me",
    "more", "most", "my", "need", "no", "not", "now", "of", "on", "only", "or", "other", "our",
    "out", "over", "please", "should", "so", "some", "such", "than", "that", "the", "their",
    "them", "then", "there", "these", "they", "this", "those", "through", "to", "too", "under",
    "until", "up", "us", "very", "want", "was", "we", "were", "what", "when", "where", "which",
    "while", "who", "why", "will", "with", "would", "yes", "you", "your",
];

/// Is this a function word that says nothing about a subject?
#[must_use]
pub fn is_stopword(word: &str) -> bool {
    STOPWORDS.contains(&word)
}

/// The content words of a text in order, lower case: letters and digits, at least three characters,
/// not a number, not a stop word. `None` marks a place where a stop word or a break stood, so that
/// bi-grams are not formed across it.
#[must_use]
pub fn content_words(text: &str) -> Vec<Option<String>> {
    let mut out = Vec::new();
    for sentence in text.split(['.', '!', '?', '\n', ';', ':', ',', '(', ')']) {
        for raw in sentence.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')) {
            let w = raw.trim_matches(|c| c == '-' || c == '_').to_lowercase();
            if w.is_empty() {
                continue;
            }
            let keep = w.chars().count() >= 3
                && !w.chars().all(|c| c.is_ascii_digit())
                && !is_stopword(&w);
            out.push(keep.then_some(w));
        }
        out.push(None);
    }
    out
}

/// Term counts of a text: single content words and bi-grams of neighbouring ones.
#[must_use]
pub fn term_counts(texts: &[String]) -> (BTreeMap<String, f64>, f64) {
    let mut counts: BTreeMap<String, f64> = BTreeMap::new();
    let mut words = 0f64;
    for text in texts {
        let ws = content_words(text);
        for (i, w) in ws.iter().enumerate() {
            let Some(w) = w else { continue };
            words += 1.0;
            *counts.entry(w.clone()).or_default() += 1.0;
            if let Some(Some(next)) = ws.get(i + 1) {
                if next != w {
                    *counts.entry(format!("{w} {next}")).or_default() += 1.0;
                }
            }
        }
    }
    (counts, words)
}

/// c-TF-IDF (§17.3): for every class the terms with the highest `tf(term, class) · log(1 + A / f(term))`,
/// where `A` is the mean number of words per class and `f` the frequency of the term over all classes.
/// `classes` are the texts of each class (what the person wrote in it). Returns, per class, up to `n`
/// terms, strongest first; equal scores in alphabetical order. A bi-gram only counts when it occurs
/// at least twice.
#[must_use]
pub fn ctfidf(classes: &[Vec<String>], n: usize) -> Vec<Vec<String>> {
    let counted: Vec<(BTreeMap<String, f64>, f64)> =
        classes.iter().map(|texts| term_counts(texts)).collect();
    let mut total: BTreeMap<&str, f64> = BTreeMap::new();
    for (counts, _) in &counted {
        for (term, c) in counts {
            *total.entry(term.as_str()).or_default() += c;
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "a class count")]
    let mean_words = counted.iter().map(|c| c.1).sum::<f64>() / (counted.len().max(1) as f64);
    counted
        .iter()
        .map(|(counts, words)| {
            let mut scored: Vec<(f64, &String)> = counts
                .iter()
                .filter(|(term, c)| !term.contains(' ') || **c >= 2.0)
                .map(|(term, c)| {
                    let f = total.get(term.as_str()).copied().unwrap_or(*c);
                    let tf = if *words > 0.0 { c / words } else { 0.0 };
                    (tf * (1.0 + mean_words / f).ln(), term)
                })
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
            scored.into_iter().take(n).map(|(_, t)| t.clone()).collect()
        })
        .collect()
}

fn title_case(term: &str) -> String {
    term.split(' ')
        .map(|w| {
            let mut cs = w.chars();
            cs.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + cs.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn clip_name(name: &str) -> String {
    name.chars()
        .take(MAX_NAME)
        .collect::<String>()
        .trim()
        .to_string()
}

/// The name without a model (§17.3): the two strongest distinguishing terms, capitalised
/// ("Pricing Unifolio"). Terms on the blocklist and terms that repeat a word already in the name are
/// passed over; a name longer than 32 characters keeps its first term only. `None` when no term is
/// left.
#[must_use]
pub fn no_ai_name(terms: &[String]) -> Option<String> {
    let mut picked: Vec<&String> = Vec::new();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for t in terms {
        if blocked(t) || t.split(' ').any(|w| used.contains(w)) {
            continue;
        }
        used.extend(t.split(' '));
        picked.push(t);
        if picked.len() == 2 {
            break;
        }
    }
    let first = picked.first()?;
    let both = picked
        .iter()
        .map(|t| title_case(t))
        .collect::<Vec<_>>()
        .join(" ");
    let name = if both.chars().count() <= MAX_NAME {
        both
    } else {
        clip_name(&title_case(first))
    };
    (name.chars().count() >= 2 && !blocked(&name)).then_some(name)
}

/// A name that collides with another folder gets a suffix from the strongest term not yet in it
/// (§17.3: "Thesis · Interviews"). `None` when no term is left to tell them apart.
#[must_use]
pub fn with_suffix(name: &str, terms: &[String]) -> Option<String> {
    let lower = name.to_lowercase();
    let in_name: BTreeSet<&str> = lower.split(|c: char| !c.is_alphanumeric()).collect();
    let extra = terms
        .iter()
        .find(|t| !blocked(t) && !t.split(' ').any(|w| in_name.contains(w)))?;
    let full = format!("{name} \u{b7} {}", title_case(extra));
    Some(if full.chars().count() <= MAX_NAME {
        full
    } else {
        clip_name(&full)
    })
}

/// What is known about one cluster when it is named.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterInfo {
    /// Label in the call: `c1`, `c2`, …
    pub label: String,
    /// Distinguishing terms, strongest first.
    pub terms: Vec<String>,
    /// Up to six conversation titles.
    pub titles: Vec<String>,
    /// Names of the projects its conversations belong to, most frequent first.
    pub projects: Vec<String>,
    /// Names of the entities mentioned most.
    pub entities: Vec<String>,
    /// The strictest `ai_access` of its conversations.
    pub access: AiAccess,
}

impl ClusterInfo {
    /// The material of the cluster as the model sees it.
    #[must_use]
    pub fn text(&self) -> String {
        let mut s = format!("cluster: {}\nwords: {}", self.label, self.terms.join(", "));
        for (name, list) in [
            ("titles", &self.titles),
            ("projects", &self.projects),
            ("entities", &self.entities),
        ] {
            if !list.is_empty() {
                s.push('\n');
                s.push_str(name);
                s.push_str(": ");
                s.push_str(&list.join(" | "));
            }
        }
        s
    }
}

/// A name a model gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    /// The name.
    pub name: String,
    /// Its confidence.
    pub confidence: f64,
    /// The label of an earlier cluster that is the same project.
    pub same_as: Option<String>,
}

/// The step's own checks on a schema-valid answer: known cluster labels, each once, no name from the
/// blocklist (the message goes into the repair turn of 05 §3.4).
#[must_use]
pub fn name_checks(answer: &Value, labels: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for f in answer
        .get("folders")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let cluster = f.get("cluster").and_then(Value::as_str).unwrap_or_default();
        if !labels.iter().any(|l| l == cluster) {
            errors.push(format!("{cluster} is not one of the clusters"));
        } else if !seen.insert(cluster) {
            errors.push(format!("{cluster} is named more than once"));
        }
        let name = f.get("name").and_then(Value::as_str).unwrap_or_default();
        if blocked(name) {
            errors.push(format!(
                "\"{name}\" is a generic category name; name {cluster} after what the user works on"
            ));
        }
        if let Some(same) = f.get("same_as_cluster").and_then(Value::as_str) {
            if same == cluster || !labels.iter().any(|l| l == same) {
                errors.push(format!(
                    "same_as_cluster of {cluster} names no other cluster"
                ));
            }
        }
    }
    errors
}

/// What the naming call gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Naming {
    /// Names by cluster label; a cluster the model did not name (or was not allowed to see) is missing.
    Names(BTreeMap<String, Named>),
    /// No model answered: a gate refused or the answer stayed invalid. The reason.
    NoAi(String),
    /// The budget does not allow the call.
    Wait(String),
}

/// Ask a model for folder names. The clusters travel as derived records (their words, titles and
/// project names), so every gate of `llm::call` applies; a cluster whose conversations may not go to
/// the provider is taken out and keeps its name without a model.
pub fn ask(
    llm: &Llm<'_>,
    route: &Route<'_>,
    clusters: &[ClusterInfo],
    ids: (Option<&str>, Option<&str>),
) -> Result<(Naming, RunTotals)> {
    let records: Vec<SourceRecord> = clusters
        .iter()
        .map(|c| SourceRecord::derived(&c.label, "other", &c.text(), c.access))
        .collect();
    let labels: Vec<String> = clusters.iter().map(|c| c.label.clone()).collect();
    let schema = schema()?;
    let semantic = |v: &Value| name_checks(v, &labels);
    let mut spec = CallSpec::new(
        super::STEP,
        PROMPT_VERSION,
        SCHEMA_VERSION,
        SYSTEM,
        &schema,
        &records,
    );
    spec.mixing = Mixing::Filter;
    spec.priority = 6;
    spec.run_id = ids.0;
    spec.job_id = ids.1;
    spec.semantic = Some(&semantic);
    let mut totals = RunTotals::default();
    let result = match llm.call(&spec, route)? {
        Outcome::Refused(Refusal::Budget(why)) => {
            return Ok((Naming::Wait(why.to_string()), totals))
        }
        Outcome::Refused(why) => return Ok((Naming::NoAi(why.to_string()), totals)),
        Outcome::Answered(r) => r,
    };
    totals.tokens_in = result.usage.tokens_in;
    totals.tokens_cached = result.usage.tokens_cached;
    totals.tokens_out = result.usage.tokens_out;
    totals.cost_usd = result.cost;
    let mut names: BTreeMap<String, Named> = BTreeMap::new();
    for part in &result.parts {
        for f in part
            .value
            .get("folders")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let (Some(cluster), Some(name)) = (
                f.get("cluster").and_then(Value::as_str),
                f.get("name").and_then(Value::as_str),
            ) else {
                continue;
            };
            names.insert(
                cluster.to_string(),
                Named {
                    name: clip_name(name),
                    confidence: f.get("confidence").and_then(Value::as_f64).unwrap_or(0.0),
                    same_as: f
                        .get("same_as_cluster")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                },
            );
        }
    }
    if names.is_empty() {
        let waiting = result.fallback.iter().find_map(|f| match &f.kind {
            FallbackKind::Budget(b) => Some(b.to_string()),
            _ => None,
        });
        return Ok((
            waiting.map_or_else(|| Naming::NoAi("no valid answer".to_string()), Naming::Wait),
            totals,
        ));
    }
    Ok((Naming::Names(names), totals))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;
    use crate::llm::validate::{check_schema, unsupported_keywords};
    use serde_json::json;

    #[test]
    fn prompt_and_schema_are_the_spec_text() {
        let spec = std::fs::read_to_string(format!(
            "{}/../../spec/05_gedaechtnis_recall.md",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert!(
            spec.contains(SYSTEM.trim_end()),
            "folder_names.v1 prompt differs from 05 §17.3"
        );
        assert!(
            spec.contains(SCHEMA_JSON.trim_end()),
            "folder_names.v1 schema differs from 05 §17.3"
        );
        assert!(SYSTEM.starts_with("{{PREAMBLE}}"));
        let s = schema().unwrap();
        assert_eq!(unsupported_keywords(&s), Vec::<String>::new());
        let ok = json!({"folders": [{"cluster": "c1", "name": "Plane Riot", "confidence": 0.9, "same_as_cluster": null}]});
        assert_eq!(check_schema(&s, &ok), Vec::<String>::new());
        let bad = json!({"folders": [{"cluster": "x1", "name": "P", "confidence": 2}]});
        assert_eq!(check_schema(&s, &bad).len(), 3);
        // every word of the prompt's list is on the blocklist
        for w in "Misc, General, Other, Work, Personal, Stuff, Notes, Ideas, Chat, Conversations, Questions, Projects, Tech, AI, Coding, Business, Life".split(", ") {
            assert!(blocked(w), "{w}");
        }
        assert!(blocked(" MISC ") && !blocked("Plane Riot"));
    }

    #[test]
    fn the_distinguishing_words_of_each_class() {
        let pricing: Vec<String> = [
            "Wie soll das Pricing für Unifolio aussehen? Pricing pro Seat oder pauschal?",
            "Unifolio pricing page: three tiers, and the pricing table needs a toggle.",
            "Das Unifolio Pricing nochmal: Rabatt für Jahresabo",
        ]
        .map(String::from)
        .to_vec();
        let running: Vec<String> = [
            "Trainingsplan für den Halbmarathon, vier Läufe pro Woche",
            "Halbmarathon pace: intervals on Tuesday, long run on Sunday",
            "long run war zäh, Trainingsplan anpassen?",
        ]
        .map(String::from)
        .to_vec();
        let terms = ctfidf(&[pricing, running], TERMS);
        assert_eq!(&terms[0][..2], ["pricing", "unifolio"]);
        assert!(terms[1][..3].contains(&"halbmarathon".to_string()));
        assert!(terms[1].contains(&"long run".to_string()), "{:?}", terms[1]);
        // stop words, short words and numbers never appear
        assert!(terms
            .iter()
            .flatten()
            .all(|t| !t.split(' ').any(is_stopword)));
        assert_eq!(no_ai_name(&terms[0]).unwrap(), "Pricing Unifolio");
        // one class alone still ranks its words
        let alone = ctfidf(&[vec!["pricing unifolio pricing hangar pricing".into()]], 1);
        assert_eq!(alone, [["pricing"]]);
    }

    #[test]
    fn names_without_a_model() {
        let t = |list: &[&str]| -> Vec<String> { list.iter().map(|s| (*s).to_string()).collect() };
        assert_eq!(
            no_ai_name(&t(&["plane riot", "riot", "hangar"])).unwrap(),
            "Plane Riot Hangar"
        );
        // blocklisted terms are passed over
        assert_eq!(
            no_ai_name(&t(&["ideas", "thesis", "interviews"])).unwrap(),
            "Thesis Interviews"
        );
        assert!(no_ai_name(&t(&["misc"])).is_none());
        assert!(no_ai_name(&[]).is_none());
        // too long for two terms: the first alone
        let long = no_ai_name(&t(&["donaudampfschifffahrt", "kapitänsmützenabzeichen"])).unwrap();
        assert_eq!(long, "Donaudampfschifffahrt");
        assert_eq!(
            with_suffix("Thesis", &t(&["thesis", "interviews"])).unwrap(),
            "Thesis \u{b7} Interviews"
        );
        assert!(with_suffix("Thesis", &t(&["thesis"])).is_none());
    }

    #[test]
    fn the_checks_of_an_answer() {
        let labels = vec!["c1".to_string(), "c2".to_string()];
        let ok = json!({"folders": [{"cluster": "c1", "name": "Thesis", "confidence": 0.8},
            {"cluster": "c2", "name": "Thesis", "confidence": 0.7, "same_as_cluster": "c1"}]});
        assert_eq!(name_checks(&ok, &labels), Vec::<String>::new());
        let bad = json!({"folders": [{"cluster": "c1", "name": "Misc", "confidence": 0.8},
            {"cluster": "c1", "name": "General", "confidence": 0.8},
            {"cluster": "c9", "name": "Thesis", "confidence": 0.8},
            {"cluster": "c2", "name": "Running", "confidence": 0.8, "same_as_cluster": "c2"}]});
        let errors = name_checks(&bad, &labels);
        assert_eq!(errors.len(), 5, "{errors:?}");
        assert!(errors[0].contains("generic category name"));
    }
}
