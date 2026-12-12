//! The rule line of 04 §10.1: parser into a typed rule and the pure matcher (rule × candidate).
//!
//! ```text
//! rule      := [action ":"] condition (" " condition)*
//! action    := "keep-out" | "hide" | "seal-only"          ; default: keep-out
//! condition := ["-"] field op value                         ; "-" negates
//! op        := ":" (equal / glob)  |  "~" (regex)
//! value     := bare | "quoted value" | /regex/flags
//! ```
//!
//! Choices where the spec is silent: `:` compares without regard to case; `*` and `?` stop at `/` only
//! for `path` and `folder`, where a trailing `/**` also matches the folder itself; `text:` is "contains";
//! `before` / `after` take an ISO date (midnight UTC) or an RFC 3339 instant; `~/` in a path is the home
//! folder.

use regex::Regex;
use std::fmt;

/// What a rule does with what it matches (04 §10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum Action {
    /// Never stored, never sealed; only counted.
    #[serde(rename = "keep-out")]
    KeepOut,
    /// Stored and sealed, but out of graph, search, notes, recall and anything sent to an AI.
    #[serde(rename = "hide")]
    Hide,
    /// Stored, sealed, visible and searchable, but never given to an AI, embedded or extracted.
    #[serde(rename = "seal-only")]
    SealOnly,
}

impl Action {
    const ALL: [(&'static str, Action); 3] = [
        ("keep-out", Action::KeepOut),
        ("hide", Action::Hide),
        ("seal-only", Action::SealOnly),
    ];

    /// The word of the rule syntax (`keep-out`, `hide`, `seal-only`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Action::KeepOut => "keep-out",
            Action::Hide => "hide",
            Action::SealOnly => "seal-only",
        }
    }

    /// The value of `exclusion_rules.action` (`keep_out`, `hide`, `seal_only`).
    #[must_use]
    pub fn db(self) -> &'static str {
        match self {
            Action::KeepOut => "keep_out",
            Action::Hide => "hide",
            Action::SealOnly => "seal_only",
        }
    }

    /// From either spelling.
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        let s = s.replace('_', "-");
        Self::ALL.iter().find(|(n, _)| *n == s).map(|(_, a)| *a)
    }
}

/// The fields a condition can test (04 §10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// Source kind (`claude_code`, `whatsapp`, …).
    Source,
    /// File or project path.
    Path,
    /// Project name.
    Project,
    /// External id of the conversation.
    Conversation,
    /// Title of the conversation or note.
    Title,
    /// `user`, `assistant`, `machine`, `other`.
    Speaker,
    /// Display name in a messenger.
    Sender,
    /// Chat or channel name.
    Chat,
    /// Folder in a vault, notes app or Notion.
    Folder,
    /// Tag or label.
    Tag,
    /// The normalized text.
    Text,
    /// Proxy or extension client.
    App,
    /// Claimed before this date.
    Before,
    /// Claimed on or after this date.
    After,
    /// Detected language (ISO 639-1).
    Lang,
}

impl Field {
    const ALL: [(&'static str, Field); 15] = [
        ("source", Field::Source),
        ("path", Field::Path),
        ("project", Field::Project),
        ("conversation", Field::Conversation),
        ("title", Field::Title),
        ("speaker", Field::Speaker),
        ("sender", Field::Sender),
        ("chat", Field::Chat),
        ("folder", Field::Folder),
        ("tag", Field::Tag),
        ("text", Field::Text),
        ("app", Field::App),
        ("before", Field::Before),
        ("after", Field::After),
        ("lang", Field::Lang),
    ];

    /// The word of the rule syntax.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, f)| *f == self)
            .map_or("", |(n, _)| n)
    }

    fn from_name(s: &str) -> Option<Self> {
        Self::ALL.iter().find(|(n, _)| *n == s).map(|(_, f)| *f)
    }
}

/// The comparison of a condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum Op {
    /// `:` — equal, or a glob with `*`, `**`, `?`.
    #[serde(rename = ":")]
    Is,
    /// `~` — regular expression.
    #[serde(rename = "~")]
    Regex,
}

#[derive(Debug, Clone)]
enum Test {
    Pattern(Regex),
    Before(i64),
    After(i64),
}

/// One condition of a rule.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Condition {
    /// Field under test.
    pub field: Field,
    /// `-` in front: the condition must not hold.
    pub negated: bool,
    /// `:` or `~`.
    pub op: Op,
    /// The value as written (without quotes or slashes).
    pub value: String,
    /// Flags of a `/regex/flags` value.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub flags: String,
    #[serde(skip)]
    test: Test,
}

impl PartialEq for Condition {
    fn eq(&self, o: &Self) -> bool {
        (self.field, self.negated, self.op, &self.value, &self.flags)
            == (o.field, o.negated, o.op, &o.value, &o.flags)
    }
}

/// A parsed rule: all conditions must hold (AND); several rules work independently (OR).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Rule {
    /// What happens to a match.
    pub action: Action,
    /// The conditions, in the order written.
    pub conditions: Vec<Condition>,
}

/// Why a rule line is not a rule. Columns count characters from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    /// Nothing but white space or a comment.
    Empty,
    /// The word before the first `: ` is no action.
    UnknownAction {
        /// As written.
        name: String,
        /// Where it starts.
        column: usize,
        /// The nearest action, if one is close.
        suggestion: Option<&'static str>,
    },
    /// The word before `:` or `~` is no field.
    UnknownField {
        /// As written.
        name: String,
        /// Where it starts.
        column: usize,
        /// The nearest field, if one is close.
        suggestion: Option<&'static str>,
    },
    /// A condition without `:` or `~`.
    MissingOperator {
        /// Where the condition starts.
        column: usize,
    },
    /// A field without a value.
    EmptyValue {
        /// The field.
        field: &'static str,
        /// Where the value should start.
        column: usize,
    },
    /// An action without any condition.
    NoCondition {
        /// The action.
        action: &'static str,
    },
    /// A `"` that never closes.
    UnterminatedQuote {
        /// Where the quote opens.
        column: usize,
    },
    /// A `/regex/` that never closes.
    UnterminatedRegex {
        /// Where the regex opens.
        column: usize,
    },
    /// Text directly after a closing quote or after regex flags.
    UnexpectedText {
        /// Where it starts.
        column: usize,
    },
    /// The regular expression does not compile, or a flag is unknown.
    InvalidRegex {
        /// Where the value starts.
        column: usize,
        /// The compiler's message.
        detail: String,
    },
    /// A value the field does not accept (speaker, date, `~` on a date).
    InvalidValue {
        /// The field.
        field: &'static str,
        /// Where the value starts.
        column: usize,
        /// What is accepted.
        expected: &'static str,
    },
}

impl RuleError {
    /// The column the editor underlines (characters from 1), if the error has a place.
    #[must_use]
    pub fn column(&self) -> Option<usize> {
        match self {
            RuleError::Empty | RuleError::NoCondition { .. } => None,
            RuleError::UnknownAction { column, .. }
            | RuleError::UnknownField { column, .. }
            | RuleError::MissingOperator { column }
            | RuleError::EmptyValue { column, .. }
            | RuleError::UnterminatedQuote { column }
            | RuleError::UnterminatedRegex { column }
            | RuleError::UnexpectedText { column }
            | RuleError::InvalidRegex { column, .. }
            | RuleError::InvalidValue { column, .. } => Some(*column),
        }
    }
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hint = |s: Option<&'static str>| {
            s.map_or_else(String::new, |s| format!(" Did you mean `{s}`?"))
        };
        match self {
            RuleError::Empty => write!(f, "The rule is empty."),
            RuleError::UnknownAction {
                name,
                column,
                suggestion,
            } => write!(
                f,
                "Unknown action `{name}` at column {column}.{}",
                hint(*suggestion)
            ),
            RuleError::UnknownField {
                name,
                column,
                suggestion,
            } => write!(
                f,
                "Unknown field `{name}` at column {column}.{}",
                hint(*suggestion)
            ),
            RuleError::MissingOperator { column } => write!(
                f,
                "Expected `field:value` at column {column}. Put quotes around values with spaces."
            ),
            RuleError::EmptyValue { field, column } => {
                write!(f, "`{field}` needs a value at column {column}.")
            }
            RuleError::NoCondition { action } => {
                write!(f, "`{action}:` needs at least one condition.")
            }
            RuleError::UnterminatedQuote { column } => {
                write!(f, "The quote opened at column {column} is never closed.")
            }
            RuleError::UnterminatedRegex { column } => write!(
                f,
                "The regular expression opened at column {column} is never closed."
            ),
            RuleError::UnexpectedText { column } => write!(
                f,
                "Unexpected text at column {column}. Separate conditions with a space."
            ),
            RuleError::InvalidRegex { column, detail } => {
                write!(f, "Invalid regular expression at column {column}: {detail}")
            }
            RuleError::InvalidValue {
                field,
                column,
                expected,
            } => write!(f, "`{field}` at column {column} expects {expected}."),
        }
    }
}

impl std::error::Error for RuleError {}

/// Is the line empty or a comment (`#` at the start)?
#[must_use]
pub fn is_comment(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

/// Parse one rule line; `~/` in paths is the home folder of this user.
pub fn parse(line: &str) -> Result<Rule, RuleError> {
    let home = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned());
    parse_in(line, home.as_deref())
}

/// Every rule of a text with several lines: `(line number from 1, result)`, comments and empty lines
/// left out.
#[must_use]
pub fn parse_lines(text: &str, home: Option<&str>) -> Vec<(usize, Result<Rule, RuleError>)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !is_comment(l))
        .map(|(i, l)| (i + 1, parse_in(l, home)))
        .collect()
}

fn nearest(name: &str, words: impl Iterator<Item = &'static str>) -> Option<&'static str> {
    let a: Vec<char> = name.chars().collect();
    let mut best: Option<(usize, &'static str)> = None;
    for w in words {
        let b: Vec<char> = w.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let cur = row[j + 1];
                row[j + 1] = (prev + usize::from(ca != cb)).min(cur + 1).min(row[j] + 1);
                prev = cur;
            }
        }
        let d = row[b.len()];
        if d <= 2 && d < b.len() && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, w));
        }
    }
    best.map(|(_, w)| w)
}

/// Glob to an anchored, case-insensitive regex. For paths `*` and `?` stop at `/`, `**` crosses folders,
/// a trailing `/**` also matches the folder itself and `**/` matches no folder at all.
fn glob_regex(pattern: &str, pathlike: bool) -> Result<Regex, regex::Error> {
    let cs: Vec<char> = pattern.chars().collect();
    let mut re = String::from("(?is)^");
    let mut i = 0;
    while i < cs.len() {
        match cs[i] {
            '*' if !pathlike => {
                re.push_str(".*");
                while cs.get(i) == Some(&'*') {
                    i += 1;
                }
            }
            '*' if cs.get(i + 1) == Some(&'*') => {
                let after_slash = i == 0 || cs[i - 1] == '/';
                if i + 2 == cs.len() && i > 0 && after_slash {
                    re.pop();
                    re.push_str("(?:/.*)?");
                    i += 2;
                } else if after_slash && cs.get(i + 2) == Some(&'/') {
                    re.push_str("(?:.*/)?");
                    i += 3;
                } else {
                    re.push_str(".*");
                    i += 2;
                }
            }
            '*' => {
                re.push_str("[^/]*");
                i += 1;
            }
            '?' => {
                re.push_str(if pathlike { "[^/]" } else { "." });
                i += 1;
            }
            c => {
                let mut buf = [0u8; 4];
                re.push_str(&regex::escape(c.encode_utf8(&mut buf)));
                i += 1;
            }
        }
    }
    re.push('$');
    Regex::new(&re)
}

fn date_ms(value: &str) -> Option<i64> {
    if let Ok(t) = value.parse::<jiff::Timestamp>() {
        return Some(t.as_millisecond());
    }
    let day = value.parse::<jiff::civil::Date>().ok()?;
    format!("{day}T00:00:00Z")
        .parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}

const SPEAKERS: [&str; 4] = ["user", "assistant", "machine", "other"];

fn compile(
    field: Field,
    op: Op,
    value: &str,
    flags: &str,
    column: usize,
    home: Option<&str>,
) -> Result<Test, RuleError> {
    let bad_regex = |e: &regex::Error| RuleError::InvalidRegex {
        column,
        detail: e.to_string().lines().last().unwrap_or_default().to_string(),
    };
    if matches!(field, Field::Before | Field::After) {
        let ms =
            (op == Op::Is)
                .then(|| date_ms(value))
                .flatten()
                .ok_or(RuleError::InvalidValue {
                    field: field.as_str(),
                    column,
                    expected: "a date like 2020-01-01",
                })?;
        return Ok(if field == Field::Before {
            Test::Before(ms)
        } else {
            Test::After(ms)
        });
    }
    if op == Op::Regex {
        if let Some(bad) = flags.chars().find(|c| !"imsxU".contains(*c)) {
            return Err(RuleError::InvalidRegex {
                column,
                detail: format!("unknown flag `{bad}` (allowed: i, m, s, x, U)"),
            });
        }
        let src = if flags.is_empty() {
            value.to_string()
        } else {
            format!("(?{flags}){value}")
        };
        return Regex::new(&src)
            .map(Test::Pattern)
            .map_err(|e| bad_regex(&e));
    }
    let glob = match field {
        Field::Speaker => {
            let v = value.to_lowercase();
            if !v.contains(['*', '?']) && !SPEAKERS.contains(&v.as_str()) {
                return Err(RuleError::InvalidValue {
                    field: "speaker",
                    column,
                    expected: "user, assistant, machine or other",
                });
            }
            glob_regex(&v, false)
        }
        Field::Text => Regex::new(&format!("(?i){}", regex::escape(value))),
        Field::Tag => glob_regex(value.trim_start_matches('#'), false),
        Field::Path => {
            let v = match (home, value.strip_prefix("~/"), value) {
                (Some(h), Some(rest), _) => format!("{}/{rest}", h.trim_end_matches('/')),
                (Some(h), None, "~") => h.to_string(),
                _ => value.to_string(),
            };
            let v = if v.len() > 1 {
                v.trim_end_matches('/')
            } else {
                v.as_str()
            };
            glob_regex(v, true)
        }
        Field::Folder => glob_regex(value.trim_matches('/'), true),
        _ => glob_regex(value, false),
    };
    glob.map(Test::Pattern).map_err(|e| bad_regex(&e))
}

struct Lexer {
    cs: Vec<char>,
    i: usize,
}

impl Lexer {
    fn skip_space(&mut self) {
        while self.cs.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
    }
    fn at_end_of_token(&self) -> bool {
        self.cs.get(self.i).is_none_or(|c| c.is_whitespace())
    }
    fn word(&mut self) -> String {
        let start = self.i;
        while self
            .cs
            .get(self.i)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        {
            self.i += 1;
        }
        self.cs[start..self.i].iter().collect()
    }
    fn quoted(&mut self) -> Result<String, RuleError> {
        let open = self.i + 1;
        self.i += 1;
        let mut out = String::new();
        loop {
            match self.cs.get(self.i) {
                None => return Err(RuleError::UnterminatedQuote { column: open }),
                Some('"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some('\\') if matches!(self.cs.get(self.i + 1), Some('"' | '\\')) => {
                    out.push(self.cs[self.i + 1]);
                    self.i += 2;
                }
                Some(c) => {
                    out.push(*c);
                    self.i += 1;
                }
            }
        }
    }
    fn regex(&mut self) -> Result<(String, String), RuleError> {
        let open = self.i + 1;
        self.i += 1;
        let mut out = String::new();
        loop {
            match self.cs.get(self.i) {
                None => return Err(RuleError::UnterminatedRegex { column: open }),
                Some('/') => {
                    self.i += 1;
                    break;
                }
                Some('\\') if self.cs.get(self.i + 1) == Some(&'/') => {
                    out.push('/');
                    self.i += 2;
                }
                Some('\\') if self.cs.get(self.i + 1).is_some() => {
                    out.push('\\');
                    out.push(self.cs[self.i + 1]);
                    self.i += 2;
                }
                Some(c) => {
                    out.push(*c);
                    self.i += 1;
                }
            }
        }
        let start = self.i;
        while self.cs.get(self.i).is_some_and(char::is_ascii_alphabetic) {
            self.i += 1;
        }
        Ok((out, self.cs[start..self.i].iter().collect()))
    }
    fn bare(&mut self) -> String {
        let start = self.i;
        while !self.at_end_of_token() {
            self.i += 1;
        }
        self.cs[start..self.i].iter().collect()
    }
}

/// Parse one rule line with an explicit home folder for `~/` (tests, other users).
pub fn parse_in(line: &str, home: Option<&str>) -> Result<Rule, RuleError> {
    if is_comment(line) {
        return Err(RuleError::Empty);
    }
    let mut lx = Lexer {
        cs: cortex_verify::hash::normalize(line).chars().collect(),
        i: 0,
    };
    lx.skip_space();
    // optional action: a word, a colon, then either white space or the first condition
    let mut action = None;
    let start = lx.i;
    let first = lx.word();
    if lx.cs.get(lx.i) == Some(&':') && !first.is_empty() && !first.starts_with('-') {
        let lower = first.to_lowercase();
        if let Some(a) = Action::from_name(&lower).filter(|_| !lower.contains('_')) {
            action = Some(a);
            lx.i += 1;
        } else if Field::from_name(&lower).is_none()
            && lx.cs.get(lx.i + 1).is_none_or(|c| c.is_whitespace())
        {
            return Err(RuleError::UnknownAction {
                name: first,
                column: start + 1,
                suggestion: nearest(&lower, Action::ALL.iter().map(|(n, _)| *n)),
            });
        }
    }
    if action.is_none() {
        lx.i = start;
    }
    let mut conditions = Vec::new();
    loop {
        lx.skip_space();
        if lx.i >= lx.cs.len() {
            break;
        }
        let cond_start = lx.i;
        let negated = lx.cs[lx.i] == '-';
        if negated {
            lx.i += 1;
        }
        let name_at = lx.i;
        let name = lx.word();
        let op = match lx.cs.get(lx.i) {
            Some(':') => Op::Is,
            Some('~') => Op::Regex,
            _ => {
                return Err(RuleError::MissingOperator {
                    column: cond_start + 1,
                })
            }
        };
        let lower = name.to_lowercase();
        let Some(field) = Field::from_name(&lower) else {
            return Err(RuleError::UnknownField {
                name,
                column: name_at + 1,
                suggestion: nearest(&lower, Field::ALL.iter().map(|(n, _)| *n)),
            });
        };
        lx.i += 1;
        let value_at = lx.i + 1;
        let (value, flags) = match lx.cs.get(lx.i) {
            Some('"') => (lx.quoted()?, String::new()),
            Some('/') if op == Op::Regex => lx.regex()?,
            _ => (lx.bare(), String::new()),
        };
        if !lx.at_end_of_token() {
            return Err(RuleError::UnexpectedText { column: lx.i + 1 });
        }
        if value.is_empty() {
            return Err(RuleError::EmptyValue {
                field: field.as_str(),
                column: value_at,
            });
        }
        let test = compile(field, op, &value, &flags, value_at, home)?;
        conditions.push(Condition {
            field,
            negated,
            op,
            value,
            flags,
            test,
        });
    }
    if conditions.is_empty() {
        return Err(match action {
            Some(a) => RuleError::NoCondition { action: a.as_str() },
            None => RuleError::Empty,
        });
    }
    Ok(Rule {
        action: action.unwrap_or(Action::KeepOut),
        conditions,
    })
}

/// The rule line for the menus and tools that offer rules without syntax (04 §10.3 "Keep out from now
/// on", "Hide from memory", "Never send to AI"; 07 `add_exclusion`). `kind` is a field name, or
/// `keyword` (text contains) or `regex` (text matches). The line is checked before it is returned.
pub fn line_for(action: Action, kind: &str, value: &str) -> Result<String, RuleError> {
    let quoted = |v: &str| {
        if v.is_empty() || v.starts_with('"') || v.contains(char::is_whitespace) {
            format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
        } else {
            v.to_string()
        }
    };
    let value = value.trim();
    let condition = match kind {
        "keyword" => format!("text:{}", quoted(value)),
        "regex" => format!("text~/{}/", value.replace("\\/", "/").replace('/', "\\/")),
        k if Field::from_name(k).is_some() => format!("{k}:{}", quoted(value)),
        k => {
            return Err(RuleError::UnknownField {
                name: k.to_string(),
                column: 1,
                suggestion: nearest(k, Field::ALL.iter().map(|(n, _)| *n)),
            })
        }
    };
    let line = if action == Action::KeepOut {
        condition
    } else {
        format!("{}: {condition}", action.as_str())
    };
    parse_in(&line, None).map(|_| line)
}

/// What a rule can see of a conversation, document or chat. Built once per conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConvFacts {
    /// Source kind (`claude_code`, `obsidian`, `whatsapp`, …).
    pub source: String,
    /// Absolute paths that belong to it: working directory, file, project folder.
    pub paths: Vec<String>,
    /// Project names (derived from the path, the stored project, a hint of the source).
    pub projects: Vec<String>,
    /// External id of the conversation.
    pub conversation: Option<String>,
    /// Title of the conversation or note.
    pub title: Option<String>,
    /// Chat or channel name.
    pub chat: Option<String>,
    /// Folders inside a vault or notes app, without leading or trailing `/`.
    pub folders: Vec<String>,
    /// Tags without `#`.
    pub tags: Vec<String>,
    /// Proxy or extension client.
    pub app: Option<String>,
    /// Language of the whole conversation, when the source names one.
    pub lang: Option<String>,
}

/// One message or record in front of the rules.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    /// Its conversation.
    pub conv: &'a ConvFacts,
    /// `user`, `assistant`, `machine`, `other`.
    pub speaker: &'a str,
    /// Display name (messenger sender, author of a quote).
    pub sender: Option<&'a str>,
    /// Normalized text.
    pub text: &'a str,
    /// Claimed time in ms (for a live message: now).
    pub at_ms: Option<i64>,
    /// Tags of the message itself, without `#`.
    pub tags: &'a [String],
    /// Client of the message itself.
    pub app: Option<&'a str>,
    /// Language of the message itself.
    pub lang: Option<&'a str>,
}

/// Names a source kind answers to: its own, and the other spelling of the same thing (the spec's list
/// in 04 §15 and `source_kinds` differ for a few kinds).
fn source_names(kind: &str) -> Vec<&str> {
    const SAME: [(&str, &str); 14] = [
        ("markdown_vault", "markdown"),
        ("markdown_vault", "obsidian"),
        ("file_pdf", "pdf"),
        ("file_docx", "docx"),
        ("file_docx", "word"),
        ("word", "docx"),
        ("file_txt", "text"),
        ("file_csv", "csv"),
        ("file_image", "image"),
        ("quick_capture", "manual"),
        ("proxy_anthropic", "proxy"),
        ("proxy_openai", "proxy"),
        ("browser_ext_claude", "browser_ext"),
        ("browser_ext_chatgpt", "browser_ext"),
    ];
    let mut out = vec![kind];
    for (a, b) in SAME {
        if a == kind {
            out.push(b);
        } else if b == kind {
            out.push(a);
        }
    }
    if kind == "browser_ext_gemini" {
        out.push("browser_ext");
    }
    out
}

impl Condition {
    /// Does the condition hold for the candidate (negation applied)?
    #[must_use]
    pub fn holds(&self, c: &Candidate<'_>) -> bool {
        let one = |re: &Regex, v: Option<&str>| v.is_some_and(|v| re.is_match(v));
        let hit = match &self.test {
            Test::Before(t) => c.at_ms.is_some_and(|a| a < *t),
            Test::After(t) => c.at_ms.is_some_and(|a| a >= *t),
            Test::Pattern(re) => match self.field {
                Field::Source => source_names(&c.conv.source).iter().any(|n| re.is_match(n)),
                Field::Path => c.conv.paths.iter().any(|p| re.is_match(p)),
                Field::Project => c.conv.projects.iter().any(|p| re.is_match(p)),
                Field::Conversation => one(re, c.conv.conversation.as_deref()),
                Field::Title => one(re, c.conv.title.as_deref()),
                Field::Speaker => re.is_match(c.speaker),
                Field::Sender => one(re, c.sender),
                Field::Chat => one(re, c.conv.chat.as_deref()),
                Field::Folder => c.conv.folders.iter().any(|p| re.is_match(p)),
                Field::Tag => c.conv.tags.iter().chain(c.tags).any(|t| re.is_match(t)),
                Field::Text => re.is_match(c.text),
                Field::App => one(re, c.app.or(c.conv.app.as_deref())),
                Field::Lang => one(re, c.lang.or(c.conv.lang.as_deref())),
                Field::Before | Field::After => false,
            },
        };
        hit != self.negated
    }

    /// The time bound of a `before` / `after` condition: (is `before`, ms).
    pub(super) fn bound(&self) -> Option<(bool, i64)> {
        match self.test {
            Test::Before(t) => Some((true, t)),
            Test::After(t) => Some((false, t)),
            Test::Pattern(_) => None,
        }
    }

    /// Does the condition look only at the conversation (not at a single message)?
    #[must_use]
    pub fn conversation_level(&self) -> bool {
        matches!(
            self.field,
            Field::Source
                | Field::Path
                | Field::Project
                | Field::Conversation
                | Field::Title
                | Field::Chat
                | Field::Folder
        )
    }
}

impl Rule {
    /// Does the rule match the candidate? Pure: no clock, no database.
    #[must_use]
    pub fn matches(&self, c: &Candidate<'_>) -> bool {
        self.conditions.iter().all(|k| k.holds(c))
    }

    /// Does any condition read the text?
    #[must_use]
    pub fn needs_text(&self) -> bool {
        self.conditions.iter().any(|k| k.field == Field::Text)
    }

    /// `exclusion_rules.kind` (03): the field of a rule with one plain condition, else `rule`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self.conditions.as_slice() {
            [c] if !c.negated => match c.field {
                Field::Source => "source",
                Field::Folder | Field::Path => "folder",
                Field::Project => "project",
                Field::Text => "keyword",
                Field::Chat => "chat",
                _ => "rule",
            },
            _ => "rule",
        }
    }

    /// The JSON AST stored in `exclusion_rules.parsed`.
    #[must_use]
    pub fn ast(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Option<&str> = Some("/Users/lena");

    fn rule(line: &str) -> Rule {
        parse_in(line, HOME).unwrap()
    }

    fn conv(source: &str) -> ConvFacts {
        ConvFacts {
            source: source.into(),
            ..ConvFacts::default()
        }
    }

    fn msg<'a>(conv: &'a ConvFacts, speaker: &'a str, text: &'a str) -> Candidate<'a> {
        Candidate {
            conv,
            speaker,
            sender: None,
            text,
            at_ms: None,
            tags: &[],
            app: None,
            lang: None,
        }
    }

    // 04 test 41
    #[test]
    fn unknown_field_names_the_column_and_the_nearest_field() {
        let e = parse_in("foldr:Journal/**", HOME).unwrap_err();
        assert_eq!(
            e.to_string(),
            "Unknown field `foldr` at column 1. Did you mean `folder`?"
        );
        assert_eq!(e.column(), Some(1));
        let e = parse_in("hide: source:telegram -chatt:Familie", HOME).unwrap_err();
        assert_eq!(
            e.to_string(),
            "Unknown field `chatt` at column 24. Did you mean `chat`?"
        );
        let e = parse_in("zzzzzz:1", HOME).unwrap_err();
        assert_eq!(e.to_string(), "Unknown field `zzzzzz` at column 1.");
    }

    #[test]
    fn invalid_regex_is_an_error() {
        let e = parse_in("text~/[/", HOME).unwrap_err();
        assert!(
            matches!(e, RuleError::InvalidRegex { column: 6, .. }),
            "{e:?}"
        );
        assert!(e
            .to_string()
            .starts_with("Invalid regular expression at column 6"));
        assert!(matches!(
            parse_in("text~/abc", HOME).unwrap_err(),
            RuleError::UnterminatedRegex { column: 6 }
        ));
        assert!(matches!(
            parse_in("text~/abc/q", HOME).unwrap_err(),
            RuleError::InvalidRegex { .. }
        ));
    }

    #[test]
    fn action_and_negation_reach_the_ast() {
        let r = rule(r#"hide: source:telegram chat:"Familie""#);
        assert_eq!(r.action, Action::Hide);
        assert_eq!(
            r.ast(),
            serde_json::json!({"action": "hide", "conditions": [
                {"field": "source", "negated": false, "op": ":", "value": "telegram"},
                {"field": "chat", "negated": false, "op": ":", "value": "Familie"}]})
        );
        let r = rule("tag:#private -tag:#share");
        assert_eq!(r.action, Action::KeepOut);
        assert_eq!(
            r.conditions.iter().map(|c| c.negated).collect::<Vec<_>>(),
            [false, true]
        );
        assert_eq!(r.conditions[1].value, "#share");
        assert_eq!(r.kind(), "rule");
        assert_eq!(rule("source:whatsapp").kind(), "source");
    }

    #[test]
    fn other_syntax_errors() {
        assert_eq!(parse_in("   ", HOME).unwrap_err(), RuleError::Empty);
        assert_eq!(parse_in("# a comment", HOME).unwrap_err(), RuleError::Empty);
        let e = parse_in("hidee: source:telegram", HOME).unwrap_err();
        assert_eq!(
            e.to_string(),
            "Unknown action `hidee` at column 1. Did you mean `hide`?"
        );
        assert!(matches!(
            parse_in("hide:", HOME).unwrap_err(),
            RuleError::NoCondition { action: "hide" }
        ));
        assert!(matches!(
            parse_in("source:", HOME).unwrap_err(),
            RuleError::EmptyValue {
                field: "source",
                column: 8
            }
        ));
        assert!(matches!(
            parse_in("source:x secret words", HOME).unwrap_err(),
            RuleError::MissingOperator { column: 10 }
        ));
        assert!(matches!(
            parse_in(r#"chat:"Familie"#, HOME).unwrap_err(),
            RuleError::UnterminatedQuote { column: 6 }
        ));
        assert!(matches!(
            parse_in(r#"chat:"Familie"x"#, HOME).unwrap_err(),
            RuleError::UnexpectedText { column: 15 }
        ));
        assert!(matches!(
            parse_in("speaker:robot", HOME).unwrap_err(),
            RuleError::InvalidValue {
                field: "speaker",
                ..
            }
        ));
        assert!(matches!(
            parse_in("before:yesterday", HOME).unwrap_err(),
            RuleError::InvalidValue {
                field: "before",
                ..
            }
        ));
        assert!(matches!(
            parse_in("after~/2020/", HOME).unwrap_err(),
            RuleError::InvalidValue { field: "after", .. }
        ));
    }

    #[test]
    fn comments_and_lines() {
        let all = parse_lines(
            "# Firmenkunde bleibt komplett draussen\nsource:claude_code path:~/work/client-x/**\n\nfoldr:x\n",
            HOME,
        );
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, 2);
        assert!(all[0].1.is_ok());
        assert_eq!(all[1].0, 4);
        assert!(all[1].1.is_err());
    }

    // ---- 04 §10.2: every example ----

    #[test]
    fn example_client_path_stays_out() {
        let r = rule("source:claude_code path:~/work/client-x/**");
        assert_eq!(r.action, Action::KeepOut);
        let mut c = conv("claude_code");
        c.paths = vec!["/Users/lena/work/client-x".into()];
        assert!(r.matches(&msg(&c, "user", "hello")), "the folder itself");
        c.paths = vec!["/Users/lena/work/client-x/api/src".into()];
        assert!(r.matches(&msg(&c, "assistant", "hello")));
        c.paths = vec!["/Users/lena/work/client-xy".into()];
        assert!(!r.matches(&msg(&c, "user", "hello")), "a sibling folder");
        c.paths = vec!["/Users/lena/work/client-x/api".into()];
        c.source = "codex_cli".into();
        assert!(!r.matches(&msg(&c, "user", "hello")), "another source");
    }

    #[test]
    fn example_whole_messenger() {
        let r = rule("source:whatsapp");
        assert_eq!(r.action, Action::KeepOut);
        assert!(r.matches(&msg(&conv("whatsapp"), "user", "bis gleich")));
        assert!(!r.matches(&msg(&conv("telegram"), "user", "bis gleich")));
    }

    #[test]
    fn example_family_chat_hidden() {
        let r = rule(r#"hide: source:telegram chat:"Familie""#);
        assert_eq!(r.action, Action::Hide);
        let mut c = conv("telegram");
        c.chat = Some("Familie".into());
        assert!(r.matches(&msg(&c, "other", "Essen um 7")));
        c.chat = Some("Familie Müller".into());
        assert!(!r.matches(&msg(&c, "other", "Essen um 7")));
        c.chat = None;
        assert!(!r.matches(&msg(&c, "other", "Essen um 7")));
    }

    #[test]
    fn example_journal_folder_sealed_only() {
        let r = rule("seal-only: source:obsidian folder:Journal/**");
        assert_eq!(r.action, Action::SealOnly);
        let mut c = conv("obsidian");
        c.folders = vec!["Journal/2026".into()];
        assert!(r.matches(&msg(&c, "user", "heute")));
        c.folders = vec!["Journal".into()];
        assert!(r.matches(&msg(&c, "user", "heute")));
        c.folders = vec!["Projects/Journal".into()];
        assert!(!r.matches(&msg(&c, "user", "heute")));
        // the stored kind of a vault answers to the spec's name
        let mut c = conv("markdown_vault");
        c.folders = vec!["Journal/Private".into()];
        assert!(r.matches(&msg(&c, "user", "heute")));
    }

    #[test]
    fn example_tool_output_of_one_project() {
        let r = rule(r#"keep-out: project:"Render Farm" speaker:machine"#);
        assert_eq!(r.action, Action::KeepOut);
        let mut c = conv("claude_code");
        c.projects = vec!["render-farm".into(), "Render Farm".into()];
        assert!(r.matches(&msg(&c, "machine", "frame 12 done")));
        assert!(!r.matches(&msg(&c, "user", "start the render")));
        assert!(!r.matches(&msg(&c, "assistant", "started")));
        c.projects = vec!["atlas".into()];
        assert!(!r.matches(&msg(&c, "machine", "frame 12 done")));
    }

    #[test]
    fn example_private_unless_shared() {
        let r = rule("tag:#private -tag:#share");
        let mut c = conv("obsidian");
        c.tags = vec!["private".into()];
        assert!(r.matches(&msg(&c, "user", "x")));
        c.tags = vec!["private".into(), "share".into()];
        assert!(!r.matches(&msg(&c, "user", "x")));
        c.tags = vec!["work".into()];
        assert!(!r.matches(&msg(&c, "user", "x")));
        // a tag of the message itself counts too
        let own = ["private".to_string()];
        let mut m = msg(&c, "user", "x");
        m.tags = &own;
        assert!(r.matches(&m));
    }

    #[test]
    fn example_health_words_sealed_only() {
        let r = rule(r"seal-only: text~/(?i)\b(diagnose|befund|therapie|medikament)\b/");
        assert_eq!(r.action, Action::SealOnly);
        assert!(r.needs_text());
        let c = conv("chatgpt_export");
        assert!(r.matches(&msg(&c, "user", "Der Befund kam heute.")));
        assert!(r.matches(&msg(&c, "assistant", "Eine THERAPIE wäre möglich.")));
        assert!(!r.matches(&msg(&c, "user", "Befundlos ist kein Wort hier.")));
    }

    #[test]
    fn lines_built_for_menus_parse_back() {
        assert_eq!(
            line_for(Action::KeepOut, "source", "whatsapp").unwrap(),
            "source:whatsapp"
        );
        let l = line_for(Action::Hide, "chat", "Familie \"Süd\"").unwrap();
        assert_eq!(l, r#"hide: chat:"Familie \"Süd\"""#);
        assert_eq!(rule(&l).conditions[0].value, "Familie \"Süd\"");
        let l = line_for(Action::SealOnly, "keyword", "Befund").unwrap();
        assert_eq!(l, "seal-only: text:Befund");
        let l = line_for(Action::SealOnly, "regex", r"(?i)\bhttps?://intern").unwrap();
        assert_eq!(rule(&l).conditions[0].value, r"(?i)\bhttps?://intern");
        assert!(rule(&l).matches(&msg(&conv("web"), "user", "siehe http://intern/wiki")));
        assert!(line_for(Action::Hide, "foldr", "x").is_err());
        assert!(line_for(Action::Hide, "regex", "[").is_err());
        assert!(line_for(Action::Hide, "speaker", "robot").is_err());
    }

    // ---- fields without an example ----

    #[test]
    fn dates_text_and_message_fields() {
        let c = conv("chatgpt_export");
        let day = date_ms("2020-01-01").unwrap();
        let mut m = msg(&c, "user", "Meine Kündigung ist raus");
        m.at_ms = Some(day - 1);
        assert!(rule("before:2020-01-01").matches(&m));
        assert!(!rule("after:2020-01-01").matches(&m));
        m.at_ms = Some(day);
        assert!(!rule("before:2020-01-01").matches(&m));
        assert!(rule("after:2020-01-01").matches(&m));
        assert!(rule("after:2019-12-31T23:00:00Z").matches(&m));
        m.at_ms = None;
        assert!(!rule("before:2020-01-01").matches(&m), "unknown date");
        assert!(rule("text:kündigung").matches(&m), "contains, any case");
        assert!(rule(r"text~/(?i)\bkündigung\b/").matches(&m));
        assert!(rule("text~/KÜNDIGUNG/i").matches(&m));
        assert!(!rule("text~/KÜNDIGUNG/").matches(&m));
        m.sender = Some("Anna K.");
        m.app = Some("cursor");
        m.lang = Some("fr");
        assert!(rule(r#"sender:"Anna K.""#).matches(&m));
        assert!(rule("app:cursor lang:fr").matches(&m));
        assert!(!rule("app:cursor lang:de").matches(&m));
        assert!(rule("-lang:de").matches(&m));
    }

    #[test]
    fn globs_and_titles() {
        let mut c = conv("claude_export");
        c.title = Some("Bewerbung Atlas GmbH".into());
        c.conversation = Some("6650a1f2-0000".into());
        let m = msg(&c, "user", "x");
        assert!(rule(r#"title:"Bewerbung*""#).matches(&m));
        assert!(rule(r#"title:"bewerbung*""#).matches(&m));
        assert!(!rule("title:Bewerbung").matches(&m));
        assert!(rule("conversation:6650a1f2-0000").matches(&m));
        assert!(!rule("conversation:6650a1f2").matches(&m));
        c.paths = vec!["/Users/lena/code/atlas/src/main.rs".into()];
        let m = msg(&c, "user", "x");
        assert!(rule("path:/Users/lena/code/*/src/main.rs").matches(&m));
        assert!(
            !rule("path:/Users/lena/*/main.rs").matches(&m),
            "* stops at /"
        );
        assert!(rule("path:/Users/lena/**/main.rs").matches(&m));
        assert!(rule("path:**/main.r?").matches(&m));
        assert!(rule("path:~/code/atlas/**").matches(&m));
    }
}
