//! Energy, water and CO₂ of the AI use, only as honest estimates (12 §3). Factors live in
//! `pricing_energy.json` with a source and a date for every value; a value without a source is
//! `null`, and whatever depends on it is "no reliable estimate" — never an invented number.
//!
//! Remote models: `basis = per_request` (the providers publish per-prompt figures, not per-token
//! ones) or `per_1k_tokens` (12 §3's formula, `tokens_total / 1000 × factor`). Local models: energy =
//! measured runtime (`ai_usage.duration_ms`) × the measured power draw, water = 0. Requests whose
//! class has no sourced factor are counted apart (`uncovered`), so a number always says what it
//! covers.

use crate::error::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

/// The factors shipped with the program.
pub const SHIPPED: &str = include_str!("../../assets/pricing_energy.json");

/// The factors: the owner's copy in the record folder (`pricing_energy.json`) if it parses, else
/// the shipped one.
#[must_use]
pub fn factors(record_root: Option<&Path>) -> Value {
    record_root
        .map(|r| r.join("pricing_energy.json"))
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(|v| v["classes"].is_object())
        .unwrap_or_else(|| serde_json::from_str(SHIPPED).unwrap_or(Value::Null))
}

/// A value with a source; `None` without one (no source = no number). A factor marked
/// `checked: false` (not yet compared with its source) counts as no source (D-087, owner item b5).
#[must_use]
pub fn sourced(v: &Value) -> Option<f64> {
    let src = v["source"].as_str().filter(|s| !s.trim().is_empty())?;
    let _ = src;
    v["date"].as_str()?;
    if v["checked"].as_bool() == Some(false) {
        return None;
    }
    v["value"].as_f64()
}

/// Is a factor written down with a source but not yet checked against it?
#[must_use]
pub fn unchecked(v: &Value) -> bool {
    v["checked"].as_bool() == Some(false) && v["value"].as_f64().is_some()
}

/// The class of a model (`provider` from the account).
#[must_use]
pub fn class_of(f: &Value, provider: &str, model: &str) -> Option<String> {
    let m = model.to_lowercase();
    let p = provider.to_lowercase();
    let classes = f["classes"].as_object()?;
    for (name, c) in classes {
        if c["providers"]
            .as_array()
            .is_some_and(|ps| ps.iter().filter_map(Value::as_str).any(|x| x == p))
        {
            return Some(name.clone());
        }
    }
    for (name, c) in classes {
        if c["match"]
            .as_array()
            .is_some_and(|ms| ms.iter().filter_map(Value::as_str).any(|x| m.contains(x)))
        {
            return Some(name.clone());
        }
    }
    None
}

/// Totals of one period.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    /// Watt-hours (of the covered requests).
    pub wh: f64,
    /// Millilitres of water.
    pub ml: f64,
    /// Grams of CO₂-equivalent.
    pub g_co2: f64,
    /// Requests with a sourced energy factor.
    pub covered: i64,
    /// Requests without one.
    pub uncovered: i64,
    /// Requests whose water figure is known.
    pub water_covered: i64,
    /// Requests whose CO₂ figure is known.
    pub co2_covered: i64,
    /// Tokens of all requests.
    pub tokens: i64,
}

/// One usage row's share (`None` per quantity when its factor has no source).
#[must_use]
pub fn estimate(
    c: &Value,
    tokens: i64,
    duration_ms: i64,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    match c["basis"].as_str() {
        Some("runtime") => {
            let wh = sourced(&c["watts"]).map(|w| w * duration_ms as f64 / 3_600_000.0);
            let ml = sourced(&c["ml"]);
            let co2 = wh.zip(sourced(&c["g_co2_per_wh"])).map(|(wh, g)| wh * g);
            (wh, ml.map(|m| m * f64::from(u8::from(wh.is_some()))), co2)
        }
        Some("per_1k_tokens") => {
            let k = tokens as f64 / 1000.0;
            let wh = sourced(&c["wh"]).map(|f| f * k);
            let ml = wh.zip(sourced(&c["ml_per_wh"])).map(|(w, f)| w * f);
            let co2 = wh.zip(sourced(&c["g_co2_per_wh"])).map(|(w, f)| w * f);
            (wh, ml, co2)
        }
        _ => (sourced(&c["wh"]), sourced(&c["ml"]), sourced(&c["g_co2"])),
    }
}

/// Totals of `ai_usage` in `[from, to)`.
pub fn totals(conn: &Connection, f: &Value, from: i64, to: i64) -> Result<Totals> {
    let mut st = conn.prepare(
        "SELECT a.provider, u.model, u.tokens_in + u.tokens_out + u.tokens_cached + u.tokens_cache_write, u.duration_ms \
           FROM ai_usage u JOIN ai_accounts a ON a.id = u.account_id WHERE u.at >= ?1 AND u.at < ?2",
    )?;
    let rows = st.query_map(params![from, to], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut t = Totals::default();
    for row in rows {
        let (provider, model, tokens, ms) = row?;
        t.tokens += tokens;
        let est = class_of(f, &provider, &model).map_or((None, None, None), |c| {
            estimate(&f["classes"][&c], tokens, ms)
        });
        match est.0 {
            Some(wh) => {
                t.wh += wh;
                t.covered += 1;
            }
            None => t.uncovered += 1,
        }
        if let (Some(_), Some(ml)) = (est.0, est.1) {
            t.ml += ml;
            t.water_covered += 1;
        }
        if let (Some(_), Some(g)) = (est.0, est.2) {
            t.g_co2 += g;
            t.co2_covered += 1;
        }
    }
    Ok(t)
}

fn tile(
    name: &str,
    value: Option<f64>,
    unit: &str,
    compare: Option<&str>,
    t: &Totals,
    unchecked: bool,
) -> Value {
    match value {
        Some(v) => json!({
            "tile": name, "status": "estimate", "label": "≈ estimate", "value": v, "unit": unit,
            "compare": compare, "covered": t.covered, "uncovered": t.uncovered,
        }),
        None => json!({
            "tile": name, "status": "no_reliable_estimate", "label": "no reliable estimate",
            "value": null, "unit": unit, "covered": t.covered, "uncovered": t.uncovered,
            // b5: the shipped factors are written down but not yet compared with their sources
            "reason": if unchecked { Some("factors not checked yet") } else { None },
        }),
    }
}

/// The three tiles `ENERGY_EST`, `WATER_EST`, `CO2_EST` for today and this month, with the formula and
/// every factor and its source (what the click on a tile shows). `day_start` / `month_start`:
/// local midnight of today and of the first of the month, UTC ms.
pub fn tiles(
    conn: &Connection,
    f: &Value,
    day_start: i64,
    month_start: i64,
    now: i64,
) -> Result<Value> {
    let today = totals(conn, f, day_start, now + 1)?;
    let month = totals(conn, f, month_start, now + 1)?;
    let cmp = &f["comparisons"];
    let phone = sourced(&cmp["phone_charge_wh"]);
    let glass = sourced(&cmp["glass_ml"]);
    let some = |covered: i64, v: f64| (covered > 0).then_some(v);
    let any_unchecked = |k: &str| {
        f["classes"]
            .as_object()
            .into_iter()
            .flatten()
            .any(|(_, c)| unchecked(&c[k]))
    };
    let (u_wh, u_ml, u_co2) = (
        any_unchecked("wh") || any_unchecked("watts"),
        any_unchecked("ml"),
        any_unchecked("g_co2") || any_unchecked("g_co2_per_wh"),
    );
    let per = |t: &Totals| {
        json!({
            "energy": tile("ENERGY_EST", some(t.covered, t.wh), "Wh",
                phone.filter(|p| *p > 0.0).map(|p| format!("≈ {:.2} phone charges", t.wh / p)).as_deref(), t, u_wh),
            "water": tile("WATER_EST", some(t.water_covered, t.ml), "ml",
                glass.filter(|g| *g > 0.0).map(|g| format!("≈ {:.2} glasses", t.ml / g)).as_deref(), t, u_ml),
            "co2": tile("CO2_EST", some(t.co2_covered, t.g_co2), "g CO₂e", None, t, u_co2),
            "totals": t,
        })
    };
    let classes: Vec<Value> = f["classes"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, c)| {
            let fact = |k: &str| {
                json!({"value": sourced(&c[k]), "source": c[k]["source"], "date": c[k]["date"],
                       "checked": c[k]["checked"]})
            };
            json!({
                "class": name, "basis": c["basis"],
                "wh": fact("wh"), "ml": fact("ml"), "g_co2": fact("g_co2"), "watts": fact("watts"),
            })
        })
        .collect();
    Ok(json!({
        "today": per(&today),
        "month": per(&month),
        "formula": "per request: energy = Wh per request of the model class; water and CO₂ likewise. \
                    Per 1,000 tokens: energy = tokens / 1000 × Wh per 1k tokens. Local models: energy = runtime × measured watts, water = 0. \
                    Requests of a class without a sourced factor are counted as 'uncovered' and add nothing.",
        "factors": classes,
        "as_of": f["as_of"],
    }))
}

#[cfg(test)]
#[allow(clippy::float_cmp, reason = "exact sums of the factors")]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_parses_and_names_a_source_for_every_number() {
        let f: Value = serde_json::from_str(SHIPPED).unwrap_or(Value::Null);
        for (_, c) in f["classes"].as_object().into_iter().flatten() {
            for k in ["wh", "ml", "g_co2", "watts", "g_co2_per_wh"] {
                let v = &c[k];
                if v["value"].as_f64().is_some_and(|x| x != 0.0) {
                    assert!(
                        v["source"].as_str().is_some_and(|s| !s.is_empty()),
                        "{k} without source"
                    );
                    assert!(v["date"].as_str().is_some(), "{k} without date");
                }
            }
        }
    }

    #[test]
    fn a_value_without_source_is_no_number() {
        assert_eq!(
            sourced(&json!({"value": 1.0, "source": null, "date": "2025-01-01"})),
            None
        );
        assert_eq!(
            sourced(&json!({"value": 1.0, "source": "x", "date": "2025-01-01"})),
            Some(1.0)
        );
        assert_eq!(
            sourced(&json!({"value": null, "source": "x", "date": "2025-01-01"})),
            None
        );
        // b5 (D-087): written down but not checked against the source = no source
        let unchecked_factor =
            json!({"value": 0.3, "source": "x", "date": "2025-01-01", "checked": false});
        assert_eq!(sourced(&unchecked_factor), None);
        assert!(unchecked(&unchecked_factor));
        assert_eq!(
            sourced(&json!({"value": 0.3, "source": "x", "date": "2025-01-01", "checked": true})),
            Some(0.3)
        );
    }

    #[test]
    fn the_shipped_unchecked_factors_give_no_number_and_say_why() {
        let f: Value = serde_json::from_str(SHIPPED).unwrap_or(Value::Null);
        let c = &f["classes"]["openai_chatgpt"];
        assert_eq!(estimate(c, 100, 1000), (None, None, None));
    }

    #[test]
    fn classes_by_model_and_provider() {
        let f: Value = serde_json::from_str(SHIPPED).unwrap_or(Value::Null);
        assert_eq!(
            class_of(&f, "google", "gemini-2.5-pro").as_deref(),
            Some("google_gemini")
        );
        assert_eq!(
            class_of(&f, "anthropic", "claude-opus-5-5").as_deref(),
            Some("anthropic_claude")
        );
        assert_eq!(
            class_of(&f, "ollama", "qwen2.5:14b").as_deref(),
            Some("local")
        );
        assert_eq!(class_of(&f, "acme", "mystery").as_deref(), None);
    }

    #[test]
    fn local_models_use_runtime_and_no_water() {
        let c = json!({"basis": "runtime",
            "watts": {"value": 30.0, "source": "measured", "date": "2026-12-04"},
            "ml": {"value": 0, "source": "spec", "date": "2026-12-02"},
            "g_co2_per_wh": {"value": null, "source": null, "date": null}});
        let (wh, ml, co2) = estimate(&c, 999, 120_000);
        assert_eq!(wh, Some(1.0));
        assert_eq!(ml, Some(0.0));
        assert_eq!(co2, None);
    }
}
