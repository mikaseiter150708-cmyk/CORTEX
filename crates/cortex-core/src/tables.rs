//! Table builder, Saved Tables and exports (08 §5.15, §5.1 items 9–10; Grundlage §12c; 03 §22).
//!
//! Two properties of the record go across and down, a third one filters, and every cell is the
//! number of entries that have both values. The numbers come from one aggregate query over the
//! visible records (the set the canvas shows: current, not hidden, not in a conversation marked
//! "Not mine"); nothing of the record is copied, only the counts per pair of values are held.
//! How the numbers are drawn (Table, Columns, Bars, Heatmap, Waves, Dots) is the page's business.
//!
//! Folding happens in the query, so every number stays exact, also for properties an entry can
//! have more than once (tags): merged values and "Other" (all but the largest *n*) are mapped by a
//! `CASE` before counting, and entries are counted once per cell (`COUNT(DISTINCT r.num)`).
//!
//! Saved tables are rows of `saved_tables` (03 §19, Grundlage §3) holding the view configuration as
//! JSON: `{"kind":"table", …Config}` for the table builder, `{"kind":"view", …}` for a view of the
//! lens (whatever the page needs to open it again).
//!
//! Exports are written only into the record's `exports/` folder under a name the service makes;
//! a caller never chooses a path.

use crate::{Error, Result};
use rusqlite::{params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The most values one axis shows; beyond it the smallest are folded into "Other".
pub const MAX_VALUES: usize = 400;
/// Longest name of a saved table.
pub const MAX_NAME: usize = 80;
/// Largest view configuration a saved table may hold.
pub const MAX_CONFIG_BYTES: usize = 16 * 1024;
/// Largest picture the page may hand over (PNG 2× of a large window, SVG with many cells).
pub const MAX_PICTURE_BYTES: usize = 32 * 1024 * 1024;
/// Most rows / columns of a counts export the page may hand over.
pub const MAX_ROWS: usize = 20_000;
/// Most columns of a counts export.
pub const MAX_COLS: usize = 200;

/// Key of the folded rest ("Other"). Real keys never start with `~`.
const OTHER: &str = "~other";

// ------------------------------------------------------------------------------------------------
// dimensions
// ------------------------------------------------------------------------------------------------

/// A property of the record that can go across, down or into the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dim {
    /// Calendar month of the entry's local day (`2026-03`).
    Month,
    /// Week (Monday) of the entry's local day.
    Week,
    /// Local day.
    Day,
    /// Year.
    Year,
    /// Day of the week (1 = Monday).
    Weekday,
    /// Hour of the day (local).
    Hour,
    /// Space.
    Space,
    /// Project.
    Project,
    /// Folder (primary membership).
    Folder,
    /// Source kind (Claude Code, `ChatGPT`, …).
    Source,
    /// Speaker (user, assistant, machine, other).
    Speaker,
    /// What it is (question, answer, idea, …): the "intent" of the START FROM templates.
    Kind,
    /// Who wrote it (human, machine, quoted).
    Author,
    /// Tag (an entry with two tags counts under both).
    Tag,
}

impl Dim {
    /// Every dimension, in the order the page lists them.
    pub const ALL: [Self; 14] = [
        Self::Month,
        Self::Week,
        Self::Day,
        Self::Year,
        Self::Weekday,
        Self::Hour,
        Self::Space,
        Self::Project,
        Self::Folder,
        Self::Source,
        Self::Speaker,
        Self::Kind,
        Self::Author,
        Self::Tag,
    ];

    /// Name as in the API.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Month => "month",
            Self::Week => "week",
            Self::Day => "day",
            Self::Year => "year",
            Self::Weekday => "weekday",
            Self::Hour => "hour",
            Self::Space => "space",
            Self::Project => "project",
            Self::Folder => "folder",
            Self::Source => "source",
            Self::Speaker => "speaker",
            Self::Kind => "kind",
            Self::Author => "author",
            Self::Tag => "tag",
        }
    }

    /// Label in the page (dropdowns, CSV head).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Month => "Month",
            Self::Week => "Week",
            Self::Day => "Day",
            Self::Year => "Year",
            Self::Weekday => "Weekday",
            Self::Hour => "Hour",
            Self::Space => "Space",
            Self::Project => "Project",
            Self::Folder => "Folder",
            Self::Source => "Source",
            Self::Speaker => "Speaker",
            Self::Kind => "What it is",
            Self::Author => "Author",
            Self::Tag => "Tag",
        }
    }

    /// Plural noun for the answer sentence ("over 9 months and 6 projects").
    fn noun(self, n: usize) -> &'static str {
        let (one, many) = match self {
            Self::Month => ("month", "months"),
            Self::Week => ("week", "weeks"),
            Self::Day => ("day", "days"),
            Self::Year => ("year", "years"),
            Self::Weekday => ("weekday", "weekdays"),
            Self::Hour => ("hour", "hours"),
            Self::Space => ("space", "spaces"),
            Self::Project => ("project", "projects"),
            Self::Folder => ("folder", "folders"),
            Self::Source => ("source", "sources"),
            Self::Speaker => ("speaker", "speakers"),
            Self::Kind => ("kind", "kinds"),
            Self::Author => ("author", "authors"),
            Self::Tag => ("tag", "tags"),
        };
        if n == 1 {
            one
        } else {
            many
        }
    }

    /// True for the dimensions of time (ordered by date, drawn as an axis of time).
    #[must_use]
    pub fn is_time(self) -> bool {
        matches!(
            self,
            Self::Month | Self::Week | Self::Day | Self::Year | Self::Weekday | Self::Hour
        )
    }

    /// True where the number of values is small by nature (never more than an axis shows).
    fn bounded(self) -> bool {
        matches!(
            self,
            Self::Month
                | Self::Year
                | Self::Weekday
                | Self::Hour
                | Self::Speaker
                | Self::Kind
                | Self::Author
                | Self::Source
        )
    }

    /// True where an entry can have more than one value.
    fn multi(self) -> bool {
        matches!(self, Self::Folder | Self::Tag)
    }

    /// The `JOIN` this dimension needs on an axis (alias suffix `x`), if any.
    fn join(self, x: &str) -> String {
        match self {
            Self::Folder => format!(
                " LEFT JOIN folder_membership fm_{x} ON fm_{x}.object_type = 'record' \
                 AND fm_{x}.object_id = r.id AND fm_{x}.is_primary = 1"
            ),
            Self::Tag => format!(
                " LEFT JOIN taggings tg_{x} ON tg_{x}.object_type = 'record' AND tg_{x}.object_id = r.id"
            ),
            _ => String::new(),
        }
    }

    /// The key of an entry on an axis (always TEXT; `''` = none).
    fn key(self, x: &str) -> String {
        match self {
            Self::Month => "substr(r.local_day, 1, 7)".into(),
            Self::Week => "date(r.local_day, '-6 days', 'weekday 1')".into(),
            Self::Day => "r.local_day".into(),
            Self::Year => "substr(r.local_day, 1, 4)".into(),
            Self::Weekday => "CAST(r.weekday AS TEXT)".into(),
            Self::Hour => "printf('%02d', r.hour)".into(),
            Self::Space => "COALESCE(r.space_id, '')".into(),
            Self::Project => "COALESCE(r.project_id, '')".into(),
            Self::Folder => format!("COALESCE(fm_{x}.folder_id, '')"),
            Self::Source => "src.kind".into(),
            Self::Speaker => "r.speaker".into(),
            Self::Kind => "COALESCE(r.kind, '')".into(),
            Self::Author => "r.author".into(),
            Self::Tag => format!("COALESCE(tg_{x}.tag_id, '')"),
        }
    }

    /// SQL condition "the entry has one of these values" for the filter (`?` per value).
    fn filter_sql(self, n: usize, has_none: bool) -> String {
        let marks = vec!["?"; n].join(", ");
        match self {
            Self::Folder | Self::Tag => {
                let (table, col, extra) = if self == Self::Folder {
                    ("folder_membership", "folder_id", " AND f.is_primary = 1")
                } else {
                    ("taggings", "tag_id", "")
                };
                let base = format!(
                    "SELECT 1 FROM {table} f WHERE f.object_type = 'record' AND f.object_id = r.id{extra}"
                );
                let mut parts = Vec::new();
                if n > 0 {
                    parts.push(format!("EXISTS ({base} AND f.{col} IN ({marks}))"));
                }
                if has_none {
                    parts.push(format!("NOT EXISTS ({base})"));
                }
                format!("({})", parts.join(" OR "))
            }
            _ => {
                let mut all = n;
                if has_none {
                    all += 1;
                }
                format!("{} IN ({})", self.key(""), vec!["?"; all].join(", "))
            }
        }
    }
}

impl std::str::FromStr for Dim {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|d| d.name() == s)
            .ok_or_else(|| Error::Invalid(format!("unknown property `{s}`")))
    }
}

// ------------------------------------------------------------------------------------------------
// configuration
// ------------------------------------------------------------------------------------------------

/// How the values of an axis are ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Time axes by date, others by when the value first appeared.
    #[default]
    Date,
    /// Largest first.
    Count,
    /// Alphabetical by label.
    Name,
}

/// Values merged into one (MERGE AND FOLD).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merge {
    /// Keys of the values (two or more).
    pub keys: Vec<String>,
    /// Label of the merged value; default "A + B".
    #[serde(default)]
    pub label: Option<String>,
}

/// One axis of the table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Axis {
    /// The property.
    pub dim: Dim,
    /// Order of its values.
    #[serde(default)]
    pub order: Option<Order>,
    /// Keys hidden from the table (SHOW OR HIDE); they are not counted in the totals shown.
    #[serde(default)]
    pub hide: Vec<String>,
    /// Values merged into one.
    #[serde(default)]
    pub merge: Vec<Merge>,
    /// Show only the largest *n* values, the rest as "Other" (0 = all).
    #[serde(default)]
    pub largest: usize,
}

impl Axis {
    /// An axis with the defaults.
    #[must_use]
    pub fn of(dim: Dim) -> Self {
        Self {
            dim,
            order: None,
            hide: Vec::new(),
            merge: Vec::new(),
            largest: 0,
        }
    }
    fn order(&self) -> Order {
        self.order.unwrap_or(if self.dim.is_time() {
            Order::Date
        } else {
            Order::Count
        })
    }
}

/// The third property: only entries with one of these values count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    /// The property.
    pub dim: Dim,
    /// Keys allowed (`""` = entries without a value).
    pub keys: Vec<String>,
}

/// What the table builder shows (the numbers part of a saved table's `view_config`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// Across (columns).
    pub across: Axis,
    /// Down (rows); none = one row "All entries".
    #[serde(default)]
    pub down: Option<Axis>,
    /// Third property as a filter.
    #[serde(default)]
    pub filter: Option<Filter>,
    /// First local day counted (`YYYY-MM-DD`).
    #[serde(default)]
    pub from: Option<String>,
    /// Last local day counted (`YYYY-MM-DD`).
    #[serde(default)]
    pub to: Option<String>,
}

fn check_day(d: &str) -> Result<()> {
    let b = d.as_bytes();
    let ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(format!("`{d}` is not a day (YYYY-MM-DD)")))
    }
}

impl Config {
    /// Refuse what cannot be counted.
    pub fn check(&self) -> Result<()> {
        if let Some(d) = &self.down {
            if d.dim == self.across.dim {
                return Err(Error::Invalid(
                    "across and down must be two different properties".into(),
                ));
            }
        }
        for a in std::iter::once(&self.across).chain(self.down.as_ref()) {
            if a.hide.len() > 10_000 || a.merge.len() > 100 {
                return Err(Error::Invalid("too many hidden or merged values".into()));
            }
            for m in &a.merge {
                if m.keys.len() < 2 {
                    return Err(Error::Invalid("a merge needs two or more values".into()));
                }
            }
        }
        if let Some(f) = &self.filter {
            if f.keys.is_empty() || f.keys.len() > 1000 {
                return Err(Error::Invalid("a filter needs 1 to 1000 values".into()));
            }
        }
        for d in [&self.from, &self.to].into_iter().flatten() {
            check_day(d)?;
        }
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------
// counting
// ------------------------------------------------------------------------------------------------

/// One value of an axis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Value1 {
    /// Key (`~other` for the folded rest, `~m<i>` for a merge).
    pub key: String,
    /// Label in the page.
    pub label: String,
    /// Entries with this value (over the shown values of the other axis).
    pub count: i64,
}

/// One axis as counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AxisOut {
    /// The property (`null` for the single row of a table without "down").
    pub dim: Option<Dim>,
    /// Its label.
    pub label: String,
    /// Shown values in order.
    pub values: Vec<Value1>,
    /// Values hidden by SHOW OR HIDE, with their counts (so the page can list them).
    pub hidden: Vec<Value1>,
}

/// A counted table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table {
    /// Across.
    pub across: AxisOut,
    /// Down.
    pub down: AxisOut,
    /// `cells[i][j]`: entries with down value *i* and across value *j*.
    pub cells: Vec<Vec<i64>>,
    /// Sum of the shown cells.
    pub total: i64,
    /// Entries that pass the filter, each once (hidden values included; with tags or folders the
    /// cells can add up to more).
    pub entries: i64,
    /// Largest cell.
    pub max: i64,
    /// The question in plain words.
    pub question: String,
    /// The answer in plain words, from these numbers.
    pub answer: String,
}

/// Build the `CASE` that maps raw keys to merged keys and folds the rest into "Other".
fn mapped(expr: &str, a: &Axis, keep: Option<&[String]>, params: &mut Vec<String>) -> String {
    let mut s = String::from("CASE");
    let mut inner_params = Vec::new();
    for (i, m) in a.merge.iter().enumerate() {
        let marks = vec!["?"; m.keys.len()].join(", ");
        let _ = write!(s, " WHEN {expr} IN ({marks}) THEN '~m{i}'");
        inner_params.extend(m.keys.iter().cloned());
    }
    let inner = if a.merge.is_empty() {
        expr.to_string()
    } else {
        format!("{s} ELSE {expr} END")
    };
    match keep {
        Some(k) if !k.is_empty() => {
            // the inner expression appears twice, so its values are bound twice, in SQL order
            let marks = vec!["?"; k.len()].join(", ");
            params.extend(inner_params.iter().cloned());
            params.extend(k.iter().cloned());
            params.extend(inner_params);
            format!("CASE WHEN ({inner}) IN ({marks}) THEN ({inner}) ELSE '{OTHER}' END")
        }
        Some(_) => format!("'{OTHER}'"),
        None => {
            params.extend(inner_params);
            inner
        }
    }
}

/// `FROM … WHERE …` over the visible records with the joins of both axes and the filter.
fn base(c: &Config, params: &mut Vec<String>) -> String {
    let mut s = String::from(
        " FROM records r JOIN sources src ON src.id = r.source_id \
          LEFT JOIN conversations cv ON cv.id = r.conversation_id",
    );
    s.push_str(&c.across.dim.join("a"));
    if let Some(d) = &c.down {
        s.push_str(&d.dim.join("d"));
    }
    s.push_str(" WHERE r.is_current = 1 AND r.hidden = 0 AND COALESCE(cv.not_mine, 0) = 0");
    if let Some(f) = &c.filter {
        let has_none = f.keys.iter().any(String::is_empty);
        let vals: Vec<String> = f.keys.iter().filter(|k| !k.is_empty()).cloned().collect();
        let _ = write!(s, " AND {}", f.dim.filter_sql(vals.len(), has_none));
        params.extend(vals);
        // single-valued: "none" is the empty key in the same `IN`
        if has_none && !f.dim.multi() {
            params.push(String::new());
        }
    }
    if let Some(d) = &c.from {
        s.push_str(" AND r.local_day >= ?");
        params.push(d.clone());
    }
    if let Some(d) = &c.to {
        s.push_str(" AND r.local_day <= ?");
        params.push(d.clone());
    }
    s
}

fn counter(c: &Config) -> &'static str {
    let multi = c.across.dim.multi() || c.down.as_ref().is_some_and(|d| d.dim.multi());
    if multi {
        "COUNT(DISTINCT r.num)"
    } else {
        "COUNT(*)"
    }
}

/// The keys to keep on an axis with `largest`: its merged values by total, the largest *n*.
fn largest_keys(conn: &Connection, c: &Config, which: char) -> Result<Option<Vec<String>>> {
    let a = if which == 'a' {
        &c.across
    } else {
        c.down
            .as_ref()
            .ok_or_else(|| Error::Invalid("no down".into()))?
    };
    let auto = a.largest == 0;
    // properties with few values never need folding to fit an axis: skip the extra query
    if auto && a.dim.bounded() {
        return Ok(None);
    }
    let n = if auto { MAX_VALUES } else { a.largest };
    let mut params = Vec::new();
    let key = mapped(&a.dim.key(&which.to_string()), a, None, &mut params);
    let mut p2 = Vec::new();
    let from = base(c, &mut p2);
    params.extend(p2);
    // the joins of both axes are in `from`: count each entry once wherever one is multi-valued
    let sql = format!(
        "SELECT {key} AS k, {} AS n{from} GROUP BY k ORDER BY n DESC, k",
        counter(c)
    );
    let mut st = conn.prepare(&sql)?;
    let mut rows = st.query(params_from_iter(params.iter()))?;
    let mut keys = Vec::new();
    let mut more = false;
    while let Some(r) = rows.next()? {
        if keys.len() >= n {
            more = true;
            break;
        }
        keys.push(r.get::<_, String>(0)?);
    }
    // fold only when there are more values than kept ("all" = more than an axis can show)
    Ok(more.then_some(keys))
}

/// Labels of keys from a lookup table.
fn names(conn: &Connection, sql: &str) -> Result<HashMap<String, String>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut m = HashMap::new();
    for r in rows {
        let (k, v) = r?;
        m.insert(k, v);
    }
    Ok(m)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn month_name(m: &str) -> Option<&'static str> {
    m.parse::<usize>()
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| MONTHS.get(i).copied())
}

/// "12 Mar 2026" from `2026-03-12`.
fn day_label(d: &str) -> String {
    if d.len() == 10 {
        if let Some(m) = month_name(&d[5..7]) {
            let day = d[8..10].trim_start_matches('0');
            return format!("{day} {m} {}", &d[..4]);
        }
    }
    d.to_string()
}

/// Label of each key of a dimension (only for the keys asked about).
struct Labels {
    lookup: HashMap<String, String>,
    dim: Dim,
}

impl Labels {
    fn new(conn: &Connection, dim: Dim) -> Result<Self> {
        let lookup = match dim {
            Dim::Space => names(conn, "SELECT id, name FROM spaces")?,
            Dim::Project => names(conn, "SELECT id, name FROM projects")?,
            Dim::Folder => names(conn, "SELECT id, name FROM folders")?,
            Dim::Tag => names(conn, "SELECT id, name FROM tags")?,
            Dim::Source => names(conn, "SELECT kind, label FROM source_kinds")?,
            _ => HashMap::new(),
        };
        Ok(Self { lookup, dim })
    }

    fn label(&self, key: &str) -> String {
        if let Some(l) = self.lookup.get(key) {
            return l.clone();
        }
        match self.dim {
            Dim::Month if key.len() == 7 => month_name(&key[5..7])
                .map_or_else(|| key.to_string(), |m| format!("{m} {}", &key[..4])),
            Dim::Week => format!("Week of {}", day_label(key)),
            Dim::Day => day_label(key),
            Dim::Weekday => match key {
                "1" => "Monday",
                "2" => "Tuesday",
                "3" => "Wednesday",
                "4" => "Thursday",
                "5" => "Friday",
                "6" => "Saturday",
                "7" => "Sunday",
                _ => key,
            }
            .to_string(),
            Dim::Hour => format!("{key}:00"),
            Dim::Space if key.is_empty() => "Not in a space".into(),
            Dim::Project if key.is_empty() => "No project".into(),
            Dim::Folder if key.is_empty() => "In no folder".into(),
            Dim::Tag if key.is_empty() => "No tag".into(),
            Dim::Kind if key.is_empty() => "Not sorted yet".into(),
            Dim::Speaker => match key {
                "user" => "You",
                "assistant" => "Assistant",
                "machine" => "Tools",
                "other" => "Other people",
                _ => key,
            }
            .to_string(),
            Dim::Author => match key {
                "human" => "Written by a person",
                "machine" => "Written by a machine",
                "quoted" => "Quoted",
                _ => key,
            }
            .to_string(),
            Dim::Kind => {
                let mut c = key.chars();
                c.next().map_or_else(String::new, |f| {
                    f.to_uppercase().collect::<String>() + c.as_str()
                })
            }
            _ => key.to_string(),
        }
    }
}

/// Thousands with commas ("47,834").
#[must_use]
pub fn grouped(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

struct Raw {
    key: String,
    count: i64,
    first: i64,
}

/// The cells of the main query, and when each value first appears.
struct Counted {
    cells: HashMap<(String, String), i64>,
    first_a: HashMap<String, i64>,
    first_d: HashMap<String, i64>,
}

fn counted(conn: &Connection, sql: &str, params: &[String]) -> Result<Counted> {
    let mut st = conn.prepare(sql)?;
    let mut rows = st.query(params_from_iter(params.iter()))?;
    let mut out = Counted {
        cells: HashMap::new(),
        first_a: HashMap::new(),
        first_d: HashMap::new(),
    };
    while let Some(row) = rows.next()? {
        let ka: String = row.get(0)?;
        let kd: String = row.get(1)?;
        let n: i64 = row.get(2)?;
        let first: i64 = row.get(3)?;
        for (m, k) in [(&mut out.first_a, &ka), (&mut out.first_d, &kd)] {
            m.entry(k.clone())
                .and_modify(|x| *x = (*x).min(first))
                .or_insert(first);
        }
        out.cells.insert((ka, kd), n);
    }
    Ok(out)
}

/// Count the table of `c`.
pub fn compute(conn: &Connection, c: &Config) -> Result<Table> {
    c.check()?;
    let keep_a = largest_keys(conn, c, 'a')?;
    let keep_d = match &c.down {
        Some(_) => largest_keys(conn, c, 'd')?,
        None => None,
    };
    let mut params = Vec::new();
    let ka = mapped(
        &c.across.dim.key("a"),
        &c.across,
        keep_a.as_deref(),
        &mut params,
    );
    let kd = match &c.down {
        Some(d) => mapped(&d.dim.key("d"), d, keep_d.as_deref(), &mut params),
        None => "''".into(),
    };
    let from = base(c, &mut params);
    let sql = format!(
        "SELECT {ka} AS ka, {kd} AS kd, {} AS n, MIN(r.created_at) AS t{from} GROUP BY ka, kd",
        counter(c)
    );
    let Counted {
        cells,
        first_a,
        first_d,
    } = counted(conn, &sql, &params)?;

    let hide_a: std::collections::HashSet<&str> =
        c.across.hide.iter().map(String::as_str).collect();
    let hide_d: std::collections::HashSet<&str> = c
        .down
        .as_ref()
        .map(|d| d.hide.iter().map(String::as_str).collect())
        .unwrap_or_default();

    // totals per value over the shown values of the other axis
    let mut tot_a: HashMap<&str, i64> = HashMap::new();
    let mut tot_d: HashMap<&str, i64> = HashMap::new();
    for ((a, d), n) in &cells {
        if !hide_d.contains(d.as_str()) {
            *tot_a.entry(a.as_str()).or_default() += n;
        }
        if !hide_a.contains(a.as_str()) {
            *tot_d.entry(d.as_str()).or_default() += n;
        }
    }
    let raw = |tot: &HashMap<&str, i64>, first: &HashMap<String, i64>| -> Vec<Raw> {
        tot.iter()
            .map(|(k, n)| Raw {
                key: (*k).to_string(),
                count: *n,
                first: first.get(*k).copied().unwrap_or(0),
            })
            .collect()
    };
    let gapless = |a: &Axis, r: &mut Vec<Raw>| {
        if a.dim.is_time() && a.merge.is_empty() && a.order() == Order::Date {
            fill_time(a.dim, r);
        }
    };
    let la = Labels::new(conn, c.across.dim)?;
    let mut ra = raw(&tot_a, &first_a);
    gapless(&c.across, &mut ra);
    let across = axis_out(ra, &c.across, &la, &hide_a);
    let down = match &c.down {
        Some(d) => {
            let ld = Labels::new(conn, d.dim)?;
            let mut rd = raw(&tot_d, &first_d);
            gapless(d, &mut rd);
            axis_out(rd, d, &ld, &hide_d)
        }
        None => AxisOut {
            dim: None,
            label: "All entries".into(),
            values: vec![Value1 {
                key: String::new(),
                label: "All entries".into(),
                count: tot_d.get("").copied().unwrap_or(0),
            }],
            hidden: Vec::new(),
        },
    };
    let grid = grid_of(&cells, &across, &down);
    let total: i64 = grid.iter().flatten().sum();
    let max = grid.iter().flatten().copied().max().unwrap_or(0);
    let entries = entries(conn, c)?;
    let (question, answer) = sentence(c, &across, &down, &grid, total);
    Ok(Table {
        across,
        down,
        cells: grid,
        total,
        entries,
        max,
        question,
        answer,
    })
}

/// `cells[i][j]` for the shown values, 0 where no entry has both.
fn grid_of(
    cells: &HashMap<(String, String), i64>,
    across: &AxisOut,
    down: &AxisOut,
) -> Vec<Vec<i64>> {
    down.values
        .iter()
        .map(|d| {
            across
                .values
                .iter()
                .map(|a| {
                    cells
                        .get(&(a.key.clone(), d.key.clone()))
                        .copied()
                        .unwrap_or(0)
                })
                .collect()
        })
        .collect()
}

fn axis_out(
    mut raw: Vec<Raw>,
    a: &Axis,
    labels: &Labels,
    hide: &std::collections::HashSet<&str>,
) -> AxisOut {
    let label_of = |k: &str| -> String {
        if k == OTHER {
            return "Other".into();
        }
        if let Some(i) = k.strip_prefix("~m").and_then(|i| i.parse::<usize>().ok()) {
            if let Some(m) = a.merge.get(i) {
                return m
                    .label
                    .clone()
                    .filter(|l| !l.trim().is_empty())
                    .unwrap_or_else(|| {
                        m.keys
                            .iter()
                            .map(|k| labels.label(k))
                            .collect::<Vec<_>>()
                            .join(" + ")
                    });
            }
        }
        labels.label(k)
    };
    let order = a.order();
    let is_time = a.dim.is_time();
    raw.sort_by(|x, y| {
        // "Other" always last
        (x.key == OTHER)
            .cmp(&(y.key == OTHER))
            .then_with(|| match order {
                Order::Count => y.count.cmp(&x.count).then_with(|| x.key.cmp(&y.key)),
                Order::Name => label_of(&x.key)
                    .to_lowercase()
                    .cmp(&label_of(&y.key).to_lowercase()),
                Order::Date if is_time => {
                    // merged time values sit where their first entry is
                    let xm = x.key.starts_with('~');
                    let ym = y.key.starts_with('~');
                    if xm || ym {
                        x.first.cmp(&y.first)
                    } else {
                        x.key.cmp(&y.key)
                    }
                }
                Order::Date => x.first.cmp(&y.first).then_with(|| x.key.cmp(&y.key)),
            })
    });
    let mut values = Vec::new();
    let mut hidden = Vec::new();
    for r in raw {
        let v = Value1 {
            label: label_of(&r.key),
            key: r.key,
            count: r.count,
        };
        if hide.contains(v.key.as_str()) {
            hidden.push(v);
        } else {
            values.push(v);
        }
    }
    AxisOut {
        dim: Some(a.dim),
        label: a.dim.label().into(),
        values,
        hidden,
    }
}

/// Entries counted, each once.
fn entries(conn: &Connection, c: &Config) -> Result<i64> {
    let mut params = Vec::new();
    let from = base(c, &mut params);
    Ok(conn.query_row(
        &format!("SELECT COUNT(DISTINCT r.num){from}"),
        params_from_iter(params.iter()),
        |r| r.get(0),
    )?)
}

/// "Atlas in May 2026", "Thursday at 21:00", "Answer · atlas": a cell in words.
fn cell_words(down: &str, across: Dim, a: &str) -> String {
    match across {
        Dim::Month | Dim::Year | Dim::Week | Dim::Day => format!("{down} in {a}"),
        Dim::Hour => format!("{down} at {a}"),
        Dim::Weekday => format!("{down} on {a}"),
        _ => format!("{down} · {a}"),
    }
}

/// The values of a time axis with no entry between its first and last one, so a line over time
/// has no gaps (counted 0). Not for folded or merged axes, at most [`MAX_VALUES`].
fn fill_time(dim: Dim, raw: &mut Vec<Raw>) {
    let mut keys: Vec<&str> = raw.iter().map(|r| r.key.as_str()).collect();
    if keys.iter().any(|k| k.starts_with('~') || k.is_empty()) || keys.len() < 2 {
        return;
    }
    keys.sort_unstable();
    let (Some(lo), Some(hi)) = (
        keys.first().map(|k| (*k).to_string()),
        keys.last().map(|k| (*k).to_string()),
    ) else {
        return;
    };
    let mut all: Vec<String> = Vec::new();
    match dim {
        Dim::Hour | Dim::Weekday | Dim::Year => {
            let (Ok(a), Ok(b)) = (lo.parse::<u32>(), hi.parse::<u32>()) else {
                return;
            };
            for n in a..=b {
                all.push(match dim {
                    Dim::Hour => format!("{n:02}"),
                    _ => n.to_string(),
                });
            }
        }
        Dim::Month => {
            let parse = |k: &str| -> Option<(i32, u32)> {
                Some((k.get(..4)?.parse().ok()?, k.get(5..7)?.parse().ok()?))
            };
            let (Some((mut y, mut m)), Some(end)) = (parse(&lo), parse(&hi)) else {
                return;
            };
            while (y, m) <= end && all.len() < MAX_VALUES {
                all.push(format!("{y:04}-{m:02}"));
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
            }
        }
        Dim::Day | Dim::Week => {
            let (Ok(mut d), Ok(end)) = (
                lo.parse::<jiff::civil::Date>(),
                hi.parse::<jiff::civil::Date>(),
            ) else {
                return;
            };
            let step = jiff::Span::new().days(if dim == Dim::Week { 7 } else { 1 });
            while d <= end && all.len() < MAX_VALUES {
                all.push(d.to_string());
                let Ok(next) = d.checked_add(step) else {
                    break;
                };
                d = next;
            }
        }
        _ => return,
    }
    let have: std::collections::HashSet<String> = raw.iter().map(|r| r.key.clone()).collect();
    for k in all {
        if !have.contains(&k) {
            raw.push(Raw {
                key: k,
                count: 0,
                first: i64::MAX,
            });
        }
    }
}

fn sentence(
    c: &Config,
    across: &AxisOut,
    down: &AxisOut,
    grid: &[Vec<i64>],
    total: i64,
) -> (String, String) {
    let a = c.across.dim.label().to_lowercase();
    let question = match &c.down {
        Some(d) => format!(
            "How many entries by {} and {a}?",
            d.dim.label().to_lowercase()
        ),
        None => format!("How many entries by {a}?"),
    };
    if total == 0 {
        return (question, "Not enough entries to answer yet.".into());
    }
    let mut best = (0, 0, i64::MIN);
    for (i, row) in grid.iter().enumerate() {
        for (j, n) in row.iter().enumerate() {
            if *n > best.2 {
                best = (i, j, *n);
            }
        }
    }
    let na = across.values.len();
    let over = format!("{na} {}", c.across.dim.noun(na));
    let answer = match &c.down {
        Some(d) => {
            let nd = down.values.len();
            format!(
                "{} in all over {over} and {nd} {}. The largest cell is {}, with {}.",
                grouped(total),
                d.dim.noun(nd),
                cell_words(
                    &down.values[best.0].label,
                    c.across.dim,
                    &across.values[best.1].label
                ),
                grouped(best.2)
            )
        }
        None => format!(
            "{} in all over {over}, the most in one: {} ({}).",
            grouped(total),
            grouped(best.2),
            across.values[best.1].label
        ),
    };
    (question, answer)
}

/// Every value of a dimension with its count (filter and SHOW OR HIDE lists), largest first.
pub fn values(conn: &Connection, dim: Dim, limit: usize) -> Result<Vec<Value1>> {
    let c = Config {
        across: Axis {
            largest: limit.clamp(1, MAX_VALUES),
            order: Some(Order::Count),
            ..Axis::of(dim)
        },
        down: None,
        filter: None,
        from: None,
        to: None,
    };
    let t = compute(conn, &c)?;
    Ok(t.across.values)
}

// ------------------------------------------------------------------------------------------------
// saved tables
// ------------------------------------------------------------------------------------------------

/// A saved table.
#[derive(Debug, Clone, Serialize)]
pub struct Saved {
    /// `tbl_…`
    pub id: String,
    /// Name.
    pub name: String,
    /// The view configuration.
    pub view_config: Value,
    /// When it was saved first (ms).
    pub created_at: i64,
    /// Last change (ms).
    pub updated_at: i64,
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(Error::Invalid("a saved table needs a name".into()));
    }
    if n.chars().count() > MAX_NAME {
        return Err(Error::Invalid(format!(
            "a name has at most {MAX_NAME} characters"
        )));
    }
    if n.chars().any(char::is_control) {
        return Err(Error::Invalid(
            "a name cannot hold control characters".into(),
        ));
    }
    Ok(n.to_string())
}

/// Check a view configuration: an object with `kind` "table" (then a valid [`Config`]) or "view".
pub fn check_view_config(v: &Value) -> Result<()> {
    let o = v
        .as_object()
        .ok_or_else(|| Error::Invalid("view_config must be an object".into()))?;
    if serde_json::to_vec(v)?.len() > MAX_CONFIG_BYTES {
        return Err(Error::Invalid("view_config is too large".into()));
    }
    match o.get("kind").and_then(Value::as_str) {
        Some("table") => {
            let c: Config = serde_json::from_value(
                o.get("table")
                    .cloned()
                    .ok_or_else(|| Error::Invalid("a table needs `table`".into()))?,
            )
            .map_err(|e| Error::Invalid(format!("table: {e}")))?;
            c.check()
        }
        Some("view") => Ok(()),
        _ => Err(Error::Invalid(
            "view_config.kind must be \"table\" or \"view\"".into(),
        )),
    }
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Saved> {
    let cfg: String = r.get(2)?;
    Ok(Saved {
        id: r.get(0)?,
        name: r.get(1)?,
        view_config: serde_json::from_str(&cfg).unwrap_or(Value::Null),
        created_at: r.get(3)?,
        updated_at: r.get(4)?,
    })
}

/// Every saved table, the last changed first.
pub fn list(conn: &Connection) -> Result<Vec<Saved>> {
    let mut st = conn.prepare(
        "SELECT id, name, view_config, created_at, updated_at FROM saved_tables
          ORDER BY updated_at DESC, id DESC",
    )?;
    let v = st
        .query_map([], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

/// One saved table.
pub fn get(conn: &Connection, id: &str) -> Result<Saved> {
    conn.query_row(
        "SELECT id, name, view_config, created_at, updated_at FROM saved_tables WHERE id = ?1",
        [id],
        row,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(format!("saved table {id}")))
}

/// Save a table under a name.
pub fn create(conn: &Connection, name: &str, view_config: &Value, now: i64) -> Result<Saved> {
    let name = check_name(name)?;
    check_view_config(view_config)?;
    let id = crate::ids::new_id("tbl");
    conn.execute(
        "INSERT INTO saved_tables(id, name, view_config, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        rusqlite::params![id, name, view_config.to_string(), now],
    )?;
    get(conn, &id)
}

/// Rename and/or replace the configuration.
pub fn update(
    conn: &Connection,
    id: &str,
    name: Option<&str>,
    view_config: Option<&Value>,
    now: i64,
) -> Result<Saved> {
    let old = get(conn, id)?;
    let name = match name {
        Some(n) => check_name(n)?,
        None => old.name,
    };
    let cfg = match view_config {
        Some(v) => {
            check_view_config(v)?;
            v.clone()
        }
        None => old.view_config,
    };
    conn.execute(
        "UPDATE saved_tables SET name = ?2, view_config = ?3, updated_at = ?4 WHERE id = ?1",
        rusqlite::params![id, name, cfg.to_string(), now],
    )?;
    get(conn, id)
}

/// A copy under "{name} copy".
pub fn duplicate(conn: &Connection, id: &str, now: i64) -> Result<Saved> {
    let old = get(conn, id)?;
    let base: String = old.name.chars().take(MAX_NAME - 5).collect();
    create(conn, &format!("{base} copy"), &old.view_config, now)
}

/// Delete a saved table. True if it existed.
pub fn delete(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn.execute("DELETE FROM saved_tables WHERE id = ?1", [id])? > 0)
}

// ------------------------------------------------------------------------------------------------
// exports
// ------------------------------------------------------------------------------------------------

/// What an export wrote.
#[derive(Debug, Clone, Serialize)]
pub struct Written {
    /// File name inside `exports/`.
    pub file: String,
    /// Full path (shown as "Saved {file}", for "Show in Finder").
    pub path: String,
    /// Size in bytes.
    pub bytes: usize,
}

/// Formats an export can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// RFC 4180 CSV, UTF-8 with BOM, CRLF (03 §22).
    Csv,
    /// PNG picture.
    Png,
    /// SVG picture.
    Svg,
}

impl Format {
    fn ext(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
    /// Media type for serving the file.
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Csv => "text/csv; charset=utf-8",
            Self::Png => "image/png",
            Self::Svg => "image/svg+xml",
        }
    }
    /// From the file name of an export.
    #[must_use]
    pub fn of_file(name: &str) -> Option<Self> {
        let ext = name.rsplit_once('.')?.1;
        match ext {
            "csv" => Some(Self::Csv),
            "png" => Some(Self::Png),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }
}

/// A slug for a file name: lowercase ASCII letters and digits, `-` between words, at most 48.
#[must_use]
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
        if s.len() >= 48 {
            break;
        }
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "table".into()
    } else {
        s
    }
}

/// True for a name this module could have made (`cortex-<slug>-<stamp>[-n].<ext>`): the only files
/// the service hands back from `exports/`.
#[must_use]
pub fn is_export_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(ext, "csv" | "png" | "svg")
        && stem.starts_with("cortex-")
        && stem.len() <= 120
        && stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn stamp(now_ms: i64) -> String {
    let ts = jiff::Timestamp::from_millisecond(now_ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    jiff::tz::TimeZone::system()
        .to_datetime(ts)
        .strftime("%Y%m%d-%H%M%S")
        .to_string()
}

/// Write `bytes` into `exports/` under a new name made from `name`; never overwrites.
pub fn write_export(
    exports: &Path,
    name: &str,
    format: Format,
    bytes: &[u8],
    now_ms: i64,
) -> Result<Written> {
    std::fs::create_dir_all(exports)?;
    let stem = format!("cortex-{}-{}", slug(name), stamp(now_ms));
    for i in 1..1000 {
        let file = if i == 1 {
            format!("{stem}.{}", format.ext())
        } else {
            format!("{stem}-{i}.{}", format.ext())
        };
        let path: PathBuf = exports.join(&file);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(bytes)?;
                f.sync_all()?;
                return Ok(Written {
                    file,
                    path: path.to_string_lossy().into_owned(),
                    bytes: bytes.len(),
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Invalid(
        "too many exports with this name this second".into(),
    ))
}

fn csv_cell(s: &str, out: &mut String) {
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

/// Rows as CSV (RFC 4180, UTF-8 with BOM, CRLF line ends; 03 §22).
#[must_use]
pub fn csv(rows: &[Vec<String>]) -> String {
    let mut out = String::from('\u{feff}');
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            csv_cell(c, &mut out);
        }
        out.push_str("\r\n");
    }
    out
}

/// The rows of a counted table: head, one row per down value with its total, a total row.
#[must_use]
pub fn table_rows(t: &Table) -> Vec<Vec<String>> {
    let mut rows = Vec::with_capacity(t.down.values.len() + 2);
    let mut head = vec![format!("{} \\ {}", t.down.label, t.across.label)];
    head.extend(t.across.values.iter().map(|v| v.label.clone()));
    head.push("Total".into());
    rows.push(head);
    for (i, d) in t.down.values.iter().enumerate() {
        let mut r = vec![d.label.clone()];
        r.extend(t.cells[i].iter().map(i64::to_string));
        r.push(t.cells[i].iter().sum::<i64>().to_string());
        rows.push(r);
    }
    let mut last = vec!["Total".to_string()];
    for j in 0..t.across.values.len() {
        last.push(t.cells.iter().map(|r| r[j]).sum::<i64>().to_string());
    }
    last.push(t.total.to_string());
    rows.push(last);
    rows
}

/// Check rows the page hands over for "Export counts" of a view.
pub fn check_rows(rows: &[Vec<String>]) -> Result<()> {
    if rows.is_empty() || rows.len() > MAX_ROWS {
        return Err(Error::Invalid(format!("1 to {MAX_ROWS} rows")));
    }
    if rows
        .iter()
        .any(|r| r.is_empty() || r.len() > MAX_COLS || r.iter().any(|c| c.len() > 2000))
    {
        return Err(Error::Invalid(format!(
            "1 to {MAX_COLS} columns of at most 2,000 characters"
        )));
    }
    Ok(())
}

/// Check a picture the page hands over: a PNG by its signature; an SVG that is an `<svg>` document
/// without scripts, event handlers, external references or embedded HTML.
pub fn check_picture(format: Format, bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_PICTURE_BYTES {
        return Err(Error::Invalid("the picture is empty or too large".into()));
    }
    match format {
        Format::Png => {
            if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                Ok(())
            } else {
                Err(Error::Invalid("this is not a PNG picture".into()))
            }
        }
        Format::Svg => {
            let text = std::str::from_utf8(bytes)
                .map_err(|_| Error::Invalid("an SVG must be UTF-8 text".into()))?;
            let head = text.trim_start_matches('\u{feff}').trim_start();
            let starts =
                head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg"));
            let low = text.to_ascii_lowercase();
            let bad = [
                "<script",
                "javascript:",
                "<foreignobject",
                "<iframe",
                "<!entity",
                "href=\"http",
                "href='http",
            ]
            .iter()
            .any(|b| low.contains(b))
                || has_handler(&low);
            if starts && !bad {
                Ok(())
            } else {
                Err(Error::Invalid(
                    "this SVG holds more than a picture (scripts, links or HTML)".into(),
                ))
            }
        }
        Format::Csv => Err(Error::Invalid("a CSV is not a picture".into())),
    }
}

/// An `on…=` attribute (event handler) anywhere in the text.
fn has_handler(low: &str) -> bool {
    let b = low.as_bytes();
    let mut i = 0;
    while let Some(p) = low[i..].find("on") {
        let at = i + p;
        let before_ws = at > 0 && b[at - 1].is_ascii_whitespace();
        let mut j = at + 2;
        while j < b.len() && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if before_ws && j > at + 2 && j < b.len() && b[j] == b'=' {
            return true;
        }
        i = at + 2;
    }
    false
}

/// The page's descriptor of a dimension list (for the dropdowns).
#[must_use]
pub fn dimensions() -> Value {
    Value::Array(
        Dim::ALL
            .iter()
            .map(|d| json!({"dim": d.name(), "label": d.label(), "time": d.is_time()}))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_and_names() {
        assert_eq!(slug("Projects × Month (2026)"), "projects-month-2026");
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
        assert_eq!(slug("§§§"), "table");
        assert!(is_export_name("cortex-projects-month-20261204-101500.csv"));
        assert!(is_export_name("cortex-a-20261204-101500-2.png"));
        assert!(!is_export_name("../cortex-a.csv"));
        assert!(!is_export_name("cortex-a/b.csv"));
        assert!(!is_export_name("cortex-a.zip"));
        assert!(!is_export_name("proof-1.zip"));
    }

    #[test]
    fn csv_quotes_like_rfc_4180() {
        let s = csv(&[vec![
            "a,b".into(),
            "say \"hi\"".into(),
            "line\nbreak".into(),
            "🙂".into(),
        ]]);
        assert_eq!(
            s,
            "\u{feff}\"a,b\",\"say \"\"hi\"\"\",\"line\nbreak\",🙂\r\n"
        );
    }

    #[test]
    fn pictures_are_checked() {
        assert!(check_picture(Format::Png, b"\x89PNG\r\n\x1a\nrest").is_ok());
        assert!(check_picture(Format::Png, b"GIF89a").is_err());
        assert!(check_picture(
            Format::Svg,
            b"<svg xmlns='http://www.w3.org/2000/svg'><rect/></svg>"
        )
        .is_ok());
        assert!(check_picture(Format::Svg, b"<svg><script>alert(1)</script></svg>").is_err());
        assert!(check_picture(Format::Svg, b"<svg><rect onload=\"x()\"/></svg>").is_err());
        assert!(check_picture(Format::Svg, b"<svg><a href=\"https://x\">x</a></svg>").is_err());
        assert!(check_picture(Format::Svg, b"<html><svg/></html>").is_err());
        // words that merely contain "on" are fine
        assert!(check_picture(
            Format::Svg,
            b"<svg><text font-family=\"x\">Monday Long</text></svg>"
        )
        .is_ok());
    }

    #[test]
    fn grouped_numbers() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(47_834), "47,834");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn exports_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_export(dir.path(), "x", Format::Csv, b"1", 1_700_000_000_000).unwrap();
        let b = write_export(dir.path(), "x", Format::Csv, b"2", 1_700_000_000_000).unwrap();
        assert_ne!(a.file, b.file);
        assert!(b.file.ends_with("-2.csv"));
        assert!(is_export_name(&a.file) && is_export_name(&b.file));
        assert_eq!(std::fs::read(dir.path().join(&a.file)).unwrap(), b"1");
    }
}
