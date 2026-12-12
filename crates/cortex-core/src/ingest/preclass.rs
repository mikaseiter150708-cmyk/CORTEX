//! Rule-based kind (04 §S12), no AI. The first matching rule wins.

const CORRECTION: &[&str] = &[
    "nein",
    "no",
    "nicht so",
    "falsch",
    "wrong",
    "that's not",
    "that\u{2019}s not",
    "stop",
    "wtf",
    "[request interrupted",
];
const PRAISE: &[&str] = &[
    "perfekt", "perfect", "genau so", "exactly", "great", "super", "danke", "thanks",
];
const QUESTION_WORDS: &[&str] = &[
    "wie", "was", "warum", "wann", "wo", "how", "what", "why", "when", "where", "can", "could",
    "kannst",
];

fn starts_with_word(lower: &str, w: &str) -> bool {
    lower.starts_with(w)
        && lower[w.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric())
}

fn is_error_output(text: &str) -> bool {
    let head: String = text.chars().take(400).collect();
    let lower = head.to_lowercase();
    lower.contains("error")
        || head.contains("Traceback")
        || head.contains("panicked at")
        || head.contains("FAILED")
        || {
            let mut found = false;
            if let Some(i) = lower.find("exit code ") {
                found = lower[i + 10..]
                    .chars()
                    .next()
                    .is_some_and(|c| ('1'..='9').contains(&c));
            }
            found
        }
}

fn mostly_code(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return false;
    }
    let mut inside = false;
    let mut code = 0usize;
    for l in &lines {
        if l.trim_start().starts_with("```") {
            inside = !inside;
            code += 1;
        } else if inside {
            code += 1;
        }
    }
    code * 2 >= lines.len()
}

/// Kind for a record.
#[must_use]
pub fn kind(speaker: &str, author: &str, text: &str, hint: Option<&str>, is_file: bool) -> String {
    if let Some(h) = hint {
        return h.to_string();
    }
    if speaker == "machine" {
        return if is_error_output(text) {
            "error"
        } else {
            "log"
        }
        .into();
    }
    if mostly_code(text) {
        return "code".into();
    }
    let t = text.trim();
    let lower = t.to_lowercase();
    if speaker == "user" {
        let head: String = lower.chars().take(14).collect();
        if CORRECTION
            .iter()
            .any(|w| starts_with_word(&head, w) || (w.starts_with('[') && head.starts_with(w)))
        {
            return "correction".into();
        }
        if t.chars().count() <= 120 && PRAISE.iter().any(|w| starts_with_word(&lower, w)) {
            return "praise".into();
        }
    }
    if t.ends_with('?') || QUESTION_WORDS.iter().any(|w| starts_with_word(&lower, w)) {
        return "question".into();
    }
    if speaker == "assistant" {
        return "answer".into();
    }
    if is_file {
        return "file".into();
    }
    if author == "human" && t.chars().count() <= 600 {
        "idea".into()
    } else {
        "plan".into()
    }
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn t57_rules() {
        assert_eq!(
            kind("user", "human", "nein, nicht so", None, false),
            "correction"
        );
        assert_eq!(kind("user", "human", "perfekt!", None, false), "praise");
        assert_eq!(
            kind("user", "human", "Wie geht das?", None, false),
            "question"
        );
        assert_eq!(
            kind(
                "machine",
                "machine",
                "Traceback (most recent call last):",
                None,
                false
            ),
            "error"
        );
        assert_eq!(
            kind("machine", "machine", "Compiling atlas v0.1.0", None, false),
            "log"
        );
        assert_eq!(
            kind(
                "assistant",
                "machine",
                "The loop stops one row early.",
                None,
                false
            ),
            "answer"
        );
        assert_eq!(
            kind(
                "user",
                "human",
                "Order the queue by vector clocks.",
                None,
                false
            ),
            "idea"
        );
        assert_eq!(
            kind("user", "human", "now that's wrong", None, false),
            "idea"
        );
    }
}
