//! Types and their fields (02 §4.1–§4.3): the twelve standard types come with the phase-8 migration
//! and can be renamed and extended; a type cannot be removed while entities use it. Own types get
//! the key `typ_<ULID>`. A type's template (02 §1.1 Notion row: "Vorlagen für Typen") holds default
//! values and a body for notes of its entities.

use super::FIELD_TYPES;
use crate::error::{Error, Result};
use crate::ids::new_id;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One field of a type.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    /// `fdef_…`
    pub id: String,
    /// Type key.
    pub type_key: String,
    /// Key (`status`).
    pub key: String,
    /// Shown name.
    pub label: String,
    /// One of [`FIELD_TYPES`].
    pub field_type: String,
    /// Options as stored (`choices`, `ref_type`, `multiple`, `max`, `rollup`, …).
    pub options: Value,
    /// Choices of a select (spaces for `choices_from: spaces`).
    pub choices: Vec<String>,
    /// Target type of an entity reference.
    pub ref_type: Option<String>,
    /// An entity reference with several targets.
    pub multiple: bool,
    /// Highest rating.
    pub max: i64,
    /// `eav`, `computed` (rollups) or `column:<table>.<column>` (mirrored from another table).
    pub storage: String,
    /// Order.
    pub sort: i64,
    /// Must be set.
    pub required: bool,
    /// Never sent to an AI, never filled by one (02 §4.3 e-mail).
    pub sensitive: bool,
    /// The AI path may propose values.
    pub ai_fill: bool,
    /// Built in (`system`) or the person's.
    pub builtin: bool,
}

impl Field {
    /// A field from its stored columns; `spaces` are the names for `choices_from: spaces`.
    #[allow(clippy::too_many_arguments, reason = "the columns of one row")]
    #[must_use]
    pub fn from_row(
        id: String,
        type_key: String,
        key: String,
        label: String,
        field_type: String,
        options: &Value,
        storage: String,
        sort: i64,
        required: bool,
        sensitive: bool,
        ai_fill: bool,
        spaces: &[String],
    ) -> Self {
        let choices = if options.get("choices_from").and_then(Value::as_str) == Some("spaces") {
            spaces.to_vec()
        } else {
            options
                .get("choices")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|c| c.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            ref_type: options
                .get("ref_type")
                .and_then(Value::as_str)
                .map(str::to_string),
            multiple: options
                .get("multiple")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            max: options.get("max").and_then(Value::as_i64).unwrap_or(5),
            builtin: id.starts_with("fdef_0000000000"),
            id,
            type_key,
            key,
            label,
            field_type,
            options: options.clone(),
            choices,
            storage,
            sort,
            required,
            sensitive,
            ai_fill,
        }
    }

    /// The rollup definition (`{"of", "agg", …}`) of a rollup field.
    #[must_use]
    pub fn rollup(&self) -> Option<&Value> {
        self.options.get("rollup")
    }
}

/// A type with its fields.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeInfo {
    /// `person`, `book`, … or `typ_…`.
    pub key: String,
    /// `Book`.
    pub label: String,
    /// `Books`.
    pub plural: String,
    /// One mono letter (02 §4.1: no emoji).
    pub mark: String,
    /// A palette slot (`palette:3`): every theme draws it in its own colour.
    pub color: String,
    /// One of the twelve standard types.
    pub standard: bool,
    /// Built in.
    pub builtin: bool,
    /// Active entities of this type.
    pub count: i64,
    /// Template: `{"fields": {key: value}, "body": "…"}`.
    pub template: Value,
    /// Fields in order.
    pub fields: Vec<Field>,
}

/// Names of the spaces (choices of `select(spaces)`).
pub fn space_names(conn: &Connection) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT name FROM spaces ORDER BY name")?;
    let rows = st.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The fields of one type, in order.
pub fn fields(conn: &Connection, type_key: &str) -> Result<Vec<Field>> {
    let spaces = space_names(conn)?;
    let mut st = conn.prepare(
        "SELECT id, type_key, field_key, label, data_type, options, storage, sort, required, sensitive, ai_fill \
           FROM entity_type_fields WHERE type_key = ?1 ORDER BY sort, field_key",
    )?;
    let rows = st.query_map([type_key], |r| {
        let options: String = r.get(5)?;
        Ok(Field::from_row(
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            &serde_json::from_str(&options).unwrap_or(Value::Null),
            r.get(6)?,
            r.get(7)?,
            r.get::<_, i64>(8)? == 1,
            r.get::<_, i64>(9)? == 1,
            r.get::<_, i64>(10)? == 1,
            &spaces,
        ))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// One field by type and key.
pub fn field(conn: &Connection, type_key: &str, key: &str) -> Result<Field> {
    fields(conn, type_key)?
        .into_iter()
        .find(|f| f.key == key || f.label.eq_ignore_ascii_case(key))
        .ok_or_else(|| Error::NotFound(format!("field {key} of {type_key}")))
}

/// Find a type by key, label or plural (case-insensitive).
pub fn type_key(conn: &Connection, name: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT key FROM entity_types WHERE key = ?1 OR label = ?1 COLLATE NOCASE OR plural = ?1 COLLATE NOCASE \
              ORDER BY standard DESC LIMIT 1",
            [name.trim()],
            |r| r.get(0),
        )
        .optional()?)
}

fn row_to_type(conn: &Connection, key: String) -> Result<TypeInfo> {
    let (label, plural, mark, color, standard, builtin, template): (
        String,
        String,
        Option<String>,
        Option<String>,
        i64,
        i64,
        String,
    ) = conn.query_row(
        "SELECT label, plural, mark, color, standard, builtin, template_json FROM entity_types WHERE key = ?1",
        [&key],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        },
    )?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM entities WHERE type = ?1 AND status = 'active'",
        [&key],
        |r| r.get(0),
    )?;
    Ok(TypeInfo {
        fields: fields(conn, &key)?,
        mark: mark.unwrap_or_else(|| {
            label
                .chars()
                .next()
                .map(|c| c.to_ascii_uppercase().to_string())
                .unwrap_or_default()
        }),
        color: color.unwrap_or_else(|| "palette:2".into()),
        standard: standard == 1,
        builtin: builtin == 1,
        template: serde_json::from_str(&template).unwrap_or_else(|_| json!({})),
        key,
        label,
        plural,
        count,
    })
}

/// One type.
pub fn get(conn: &Connection, key_or_name: &str) -> Result<TypeInfo> {
    let key = type_key(conn, key_or_name)?
        .ok_or_else(|| Error::NotFound(format!("type {key_or_name}")))?;
    row_to_type(conn, key)
}

/// Every type: the standard ones first (in the order of 02 §4.3), then own ones, then the other
/// built-in kinds of entity the record knows (file, product, event) when entities use them.
pub fn list(conn: &Connection) -> Result<Vec<TypeInfo>> {
    let keys: Vec<String> = {
        let mut st = conn.prepare(
            "SELECT key FROM entity_types t \
              WHERE standard = 1 OR builtin = 0 OR EXISTS (SELECT 1 FROM entities e WHERE e.type = t.key AND e.status = 'active') \
              ORDER BY standard DESC, \
                CASE key WHEN 'person' THEN 0 WHEN 'project' THEN 1 WHEN 'book' THEN 2 WHEN 'film' THEN 3 \
                  WHEN 'company' THEN 4 WHEN 'meeting' THEN 5 WHEN 'idea' THEN 6 WHEN 'task' THEN 7 \
                  WHEN 'article' THEN 8 WHEN 'place' THEN 9 WHEN 'tool' THEN 10 WHEN 'concept' THEN 11 ELSE 99 END, \
                builtin DESC, label",
        )?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    keys.into_iter().map(|k| row_to_type(conn, k)).collect()
}

/// A new type of the person.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewType {
    /// `Recipe`.
    pub label: String,
    /// `Recipes` (default: label + s).
    pub plural: Option<String>,
    /// One letter (default: the first of the label).
    pub mark: Option<String>,
    /// `palette:0` … `palette:11`.
    pub color: Option<String>,
}

fn check_color(c: &str) -> Result<()> {
    let ok = c
        .strip_prefix("palette:")
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| n < 12);
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(
            "a colour is a palette slot, palette:0 to palette:11".into(),
        ))
    }
}

fn check_mark(m: &str) -> Result<String> {
    let m = m.trim();
    if m.chars().count() == 1 && m.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(m.to_ascii_uppercase())
    } else {
        Err(Error::Invalid("a mark is one letter or digit".into()))
    }
}

/// Create a type (02 §4.1). The label must be new.
pub fn create(conn: &Connection, t: &NewType, now: i64) -> Result<TypeInfo> {
    let label = t.label.trim();
    if label.is_empty() || label.chars().count() > 60 {
        return Err(Error::Invalid("a type name is 1 to 60 characters".into()));
    }
    if type_key(conn, label)?.is_some() {
        return Err(Error::Invalid(format!("a type named {label} exists")));
    }
    let mark = check_mark(
        &t.mark
            .clone()
            .unwrap_or_else(|| label.chars().take(1).collect()),
    )?;
    let color = t.color.clone().unwrap_or_else(|| "palette:2".into());
    check_color(&color)?;
    let key = new_id("typ");
    let plural = t
        .plural
        .clone()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| format!("{label}s"));
    conn.execute(
        "INSERT INTO entity_types(key, label, plural, icon, builtin, created_by, created_at, mark, color) \
         VALUES (?1, ?2, ?3, NULL, 0, 'user', ?4, ?5, ?6)",
        params![key, label, plural.trim(), now, mark, color],
    )?;
    row_to_type(conn, key)
}

/// A change to a type.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TypePatch {
    /// New name.
    pub label: Option<String>,
    /// New plural.
    pub plural: Option<String>,
    /// New mark.
    pub mark: Option<String>,
    /// New colour slot.
    pub color: Option<String>,
    /// New template `{"fields": {key: value}, "body": "…"}`.
    pub template: Option<Value>,
}

/// Rename or recolour a type, or set its template.
pub fn update(conn: &Connection, key: &str, p: &TypePatch) -> Result<TypeInfo> {
    let t = get(conn, key)?;
    if let Some(l) = &p.label {
        let l = l.trim();
        if l.is_empty() || l.chars().count() > 60 {
            return Err(Error::Invalid("a type name is 1 to 60 characters".into()));
        }
        if type_key(conn, l)?.is_some_and(|k| k != t.key) {
            return Err(Error::Invalid(format!("a type named {l} exists")));
        }
        conn.execute(
            "UPDATE entity_types SET label = ?2 WHERE key = ?1",
            params![t.key, l],
        )?;
    }
    if let Some(pl) = &p.plural {
        conn.execute(
            "UPDATE entity_types SET plural = ?2 WHERE key = ?1",
            params![t.key, pl.trim()],
        )?;
    }
    if let Some(m) = &p.mark {
        conn.execute(
            "UPDATE entity_types SET mark = ?2 WHERE key = ?1",
            params![t.key, check_mark(m)?],
        )?;
    }
    if let Some(c) = &p.color {
        check_color(c)?;
        conn.execute(
            "UPDATE entity_types SET color = ?2 WHERE key = ?1",
            params![t.key, c],
        )?;
    }
    if let Some(tpl) = &p.template {
        let fields = fields(conn, &t.key)?;
        let today = jiff::civil::Date::constant(2026, 1, 1);
        if let Some(map) = tpl.get("fields").and_then(Value::as_object) {
            for (k, v) in map {
                let f = fields
                    .iter()
                    .find(|f| &f.key == k)
                    .ok_or_else(|| Error::Invalid(format!("the template names no field {k}")))?;
                if f.field_type == "date" && v.as_str().is_some_and(|s| s == "today") {
                    continue; // the day the entity is made
                }
                super::normalise(f, v, today)?;
            }
        }
        if tpl
            .get("body")
            .and_then(Value::as_str)
            .is_some_and(|b| b.len() > 20_000)
        {
            return Err(Error::Invalid(
                "a template body is at most 20,000 characters".into(),
            ));
        }
        conn.execute(
            "UPDATE entity_types SET template_json = ?2 WHERE key = ?1",
            params![t.key, tpl.to_string()],
        )?;
    }
    get(conn, &t.key)
}

/// Remove a type of the person: only while no entity uses it (02 §4.3).
pub fn remove(conn: &Connection, key: &str) -> Result<()> {
    let t = get(conn, key)?;
    if t.builtin {
        return Err(Error::Invalid(format!("{} is built in", t.label)));
    }
    if t.count > 0 {
        return Err(Error::Invalid(format!(
            "{} entities use {}; move them to another type first",
            t.count, t.label
        )));
    }
    conn.execute("DELETE FROM entity_types WHERE key = ?1", [&t.key])?;
    Ok(())
}

/// A new field.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewField {
    /// Key (`[a-z][a-z0-9_]*`); default from the label.
    pub key: Option<String>,
    /// Shown name.
    pub label: String,
    /// One of [`FIELD_TYPES`].
    pub field_type: String,
    /// Options (`choices`, `ref_type`, `multiple`, `max`, `rollup`).
    #[serde(default)]
    pub options: Value,
    /// Must be set.
    #[serde(default)]
    pub required: bool,
    /// Never to an AI.
    #[serde(default)]
    pub sensitive: bool,
}

/// `Cooking time` → `cooking_time`.
#[must_use]
pub fn key_of(label: &str) -> String {
    let mut out = String::new();
    for c in label.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_end_matches('_').to_string();
    if out.starts_with(|c: char| c.is_ascii_lowercase()) {
        out
    } else {
        format!("f_{out}")
    }
}

/// Rollup sources (02 §4.2 rollup options).
pub const ROLLUP_OF: [&str; 8] = [
    "mentions",
    "notes",
    "decisions",
    "directions",
    "refs",
    "links",
    "highlights",
    "mention_days",
];
/// Rollup aggregates.
pub const ROLLUP_AGG: [&str; 5] = ["count", "sum", "min", "max", "latest"];

fn check_options(conn: &Connection, field_type: &str, o: &Value) -> Result<Value> {
    let mut o = if o.is_object() { o.clone() } else { json!({}) };
    match field_type {
        "select" | "multi_select" => {
            if o.get("choices_from").and_then(Value::as_str) != Some("spaces") {
                let ch: Vec<String> = o
                    .get("choices")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|c| c.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                if ch.is_empty() || ch.len() > 100 {
                    return Err(Error::Invalid("a select needs 1 to 100 options".into()));
                }
                o["choices"] = json!(ch);
            }
        }
        "entity_ref" => {
            if let Some(t) = o.get("ref_type").and_then(Value::as_str) {
                let k = type_key(conn, t)?
                    .ok_or_else(|| Error::Invalid(format!("no type {t} to refer to")))?;
                o["ref_type"] = json!(k);
            }
        }
        "rating" => {
            let m = o.get("max").and_then(Value::as_i64).unwrap_or(5);
            if !(1..=10).contains(&m) {
                return Err(Error::Invalid("a rating goes up to 1 … 10".into()));
            }
            o["max"] = json!(m);
        }
        "rollup" => {
            let r = o.get("rollup").cloned().ok_or_else(|| {
                Error::Invalid("a rollup needs {\"rollup\": {\"of\", \"agg\"}}".into())
            })?;
            let of = r.get("of").and_then(Value::as_str).unwrap_or("");
            let agg = r.get("agg").and_then(Value::as_str).unwrap_or("");
            if !ROLLUP_OF.contains(&of) || !ROLLUP_AGG.contains(&agg) {
                return Err(Error::Invalid(format!(
                    "a rollup counts one of {} with one of {}",
                    ROLLUP_OF.join(", "),
                    ROLLUP_AGG.join(", ")
                )));
            }
            if of == "refs" {
                let t = r.get("type").and_then(Value::as_str).unwrap_or("");
                let f = r.get("field").and_then(Value::as_str).unwrap_or("");
                let k = type_key(conn, t)?.ok_or_else(|| Error::Invalid(format!("no type {t}")))?;
                field(conn, &k, f)?;
            }
        }
        _ => {}
    }
    Ok(o)
}

/// Add a field to a type (`cortex types add-field`).
pub fn add_field(conn: &Connection, type_key_or_name: &str, f: &NewField) -> Result<Field> {
    let t = get(conn, type_key_or_name)?;
    let label = f.label.trim();
    if label.is_empty() || label.chars().count() > 60 {
        return Err(Error::Invalid("a field name is 1 to 60 characters".into()));
    }
    if !FIELD_TYPES.contains(&f.field_type.as_str()) {
        return Err(Error::Invalid(format!(
            "a field type is one of {}",
            FIELD_TYPES.join(", ")
        )));
    }
    let key = f.key.clone().unwrap_or_else(|| key_of(label));
    if key.is_empty()
        || !key.starts_with(|c: char| c.is_ascii_lowercase())
        || !key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(Error::Invalid("a field key is a-z, 0-9 and _".into()));
    }
    if t.fields.iter().any(|x| x.key == key) {
        return Err(Error::Invalid(format!("{} has a field {key}", t.label)));
    }
    let options = check_options(conn, &f.field_type, &f.options)?;
    let sort = t.fields.iter().map(|x| x.sort).max().unwrap_or(-1) + 1;
    let id = new_id("fdef");
    conn.execute(
        "INSERT INTO entity_type_fields(id, type_key, field_key, label, data_type, options, storage, sort, required, sensitive, ai_fill, created_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'user')",
        params![
            id,
            t.key,
            key,
            label,
            f.field_type,
            options.to_string(),
            if f.field_type == "rollup" { "computed" } else { "eav" },
            sort,
            i64::from(f.required),
            i64::from(f.sensitive),
            i64::from(!f.sensitive && f.field_type != "rollup"),
        ],
    )?;
    field(conn, &t.key, &key)
}

/// A change to a field: name, options, order, required.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FieldPatch {
    /// New name.
    pub label: Option<String>,
    /// New options (same field type).
    pub options: Option<Value>,
    /// New position.
    pub sort: Option<i64>,
    /// Must be set.
    pub required: Option<bool>,
}

/// Change a field.
pub fn update_field(
    conn: &Connection,
    type_key_or_name: &str,
    key: &str,
    p: &FieldPatch,
) -> Result<Field> {
    let t = get(conn, type_key_or_name)?;
    let f = field(conn, &t.key, key)?;
    if let Some(l) = &p.label {
        let l = l.trim();
        if l.is_empty() || l.chars().count() > 60 {
            return Err(Error::Invalid("a field name is 1 to 60 characters".into()));
        }
        conn.execute(
            "UPDATE entity_type_fields SET label = ?2 WHERE id = ?1",
            params![f.id, l],
        )?;
    }
    if let Some(o) = &p.options {
        let o = check_options(conn, &f.field_type, o)?;
        conn.execute(
            "UPDATE entity_type_fields SET options = ?2 WHERE id = ?1",
            params![f.id, o.to_string()],
        )?;
    }
    if let Some(s) = p.sort {
        conn.execute(
            "UPDATE entity_type_fields SET sort = ?2 WHERE id = ?1",
            params![f.id, s],
        )?;
    }
    if let Some(r) = p.required {
        conn.execute(
            "UPDATE entity_type_fields SET required = ?2 WHERE id = ?1",
            params![f.id, i64::from(r)],
        )?;
    }
    field(conn, &t.key, &f.key)
}

/// Remove a field of the person and its values (built-in fields stay).
pub fn remove_field(conn: &Connection, type_key_or_name: &str, key: &str) -> Result<()> {
    let t = get(conn, type_key_or_name)?;
    let f = field(conn, &t.key, key)?;
    if f.builtin {
        return Err(Error::Invalid(format!("{} is built in", f.label)));
    }
    conn.execute("DELETE FROM entity_type_fields WHERE id = ?1", [&f.id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_come_from_labels() {
        assert_eq!(key_of("Cooking time"), "cooking_time");
        assert_eq!(key_of("  ISBN-13 "), "isbn_13");
        assert_eq!(key_of("3D model"), "f_3d_model");
    }
}
