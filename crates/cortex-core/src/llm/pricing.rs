//! Prices (05 §2.6): they come from a price list (`pricing.json`: shipped, per model, editable by the
//! owner, with the date of the list), never from code. The cost of one call:
//!
//! ```text
//! cost = (tokens_in − tokens_cached) · p_in + tokens_cached · p_cached
//!      + tokens_cache_write · p_cache_write + tokens_out · p_out      (· 0.5 over a batch API)
//! ```

use super::provider::Usage;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Price per token in the list's currency.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Price {
    /// Input token.
    pub p_in: f64,
    /// Input token read from the provider's cache.
    pub p_cached: f64,
    /// Input token written to the provider's cache.
    pub p_cache_write: f64,
    /// Output token.
    pub p_out: f64,
}

impl Price {
    /// A model that costs nothing (local).
    pub const FREE: Self = Self {
        p_in: 0.0,
        p_cached: 0.0,
        p_cache_write: 0.0,
        p_out: 0.0,
    };

    /// From prices per million tokens. Missing cache prices fall back to the input price (never
    /// cheaper than the truth).
    #[must_use]
    pub fn per_million(
        p_in: f64,
        p_out: f64,
        cached: Option<f64>,
        cache_write: Option<f64>,
    ) -> Self {
        Self {
            p_in: p_in / 1e6,
            p_cached: cached.unwrap_or(p_in) / 1e6,
            p_cache_write: cache_write.unwrap_or(p_in) / 1e6,
            p_out: p_out / 1e6,
        }
    }
}

/// Token counts as a float (they stay far below 2^53).
#[must_use]
pub fn tokens_f64(n: u64) -> f64 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "token counts are far below 2^53"
    )]
    let f = n as f64;
    f
}

/// Cost of one call by the formula of §2.6.
#[must_use]
pub fn cost(usage: &Usage, price: &Price, batch_api: bool) -> f64 {
    let full = usage.tokens_in.saturating_sub(usage.tokens_cached);
    let c = tokens_f64(full) * price.p_in
        + tokens_f64(usage.tokens_cached) * price.p_cached
        + tokens_f64(usage.tokens_cache_write) * price.p_cache_write
        + tokens_f64(usage.tokens_out) * price.p_out;
    if batch_api {
        c * 0.5
    } else {
        c
    }
}

#[derive(Debug, Deserialize)]
struct FileEntry {
    #[serde(rename = "in")]
    p_in: f64,
    out: f64,
    #[serde(default)]
    cached: Option<f64>,
    #[serde(default)]
    cache_write: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct File {
    as_of: String,
    #[serde(default = "usd")]
    currency: String,
    models: BTreeMap<String, FileEntry>,
}

fn usd() -> String {
    "USD".into()
}

/// A price list.
#[derive(Debug, Clone, PartialEq)]
pub struct Pricing {
    /// Date of the list, shown next to every amount.
    pub as_of: String,
    /// Currency.
    pub currency: String,
    models: BTreeMap<String, Price>,
}

impl Pricing {
    /// Parse a `pricing.json` (prices per million tokens).
    pub fn from_json(text: &str) -> Result<Self> {
        let f: File = serde_json::from_str(text)?;
        let mut models = BTreeMap::new();
        for (model, e) in f.models {
            let all = [Some(e.p_in), Some(e.out), e.cached, e.cache_write];
            if all.iter().flatten().any(|p| !p.is_finite() || *p < 0.0) {
                return Err(Error::Invalid(format!("pricing: bad price for {model}")));
            }
            models.insert(
                model,
                Price::per_million(e.p_in, e.out, e.cached, e.cache_write),
            );
        }
        Ok(Self {
            as_of: f.as_of,
            currency: f.currency,
            models,
        })
    }

    /// The list shipped with the program.
    pub fn bundled() -> Result<Self> {
        Self::from_json(include_str!("../../assets/pricing.json"))
    }

    /// Price of a model; `None` when the list does not know it.
    #[must_use]
    pub fn price(&self, model: &str) -> Option<Price> {
        self.models.get(model).copied()
    }

    /// The listed models.
    pub fn models(&self) -> impl Iterator<Item = &str> {
        self.models.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"as_of":"2026-01-01","models":{
        "light":{"in":1,"out":5,"cached":0.10,"cache_write":1.25},
        "bare":{"in":3,"out":15}}}"#;

    #[test]
    fn cost_formula_by_hand() {
        let p = Pricing::from_json(LIST).unwrap();
        assert_eq!(
            (p.as_of.as_str(), p.currency.as_str()),
            ("2026-01-01", "USD")
        );
        let light = p.price("light").unwrap();
        // 6 120 read (2 380 of them cached), 1 000 written to the cache, 412 out
        let u = Usage {
            tokens_in: 6120,
            tokens_cached: 2380,
            tokens_cache_write: 1000,
            tokens_out: 412,
        };
        // (6120-2380)*1 + 2380*0.10 + 1000*1.25 + 412*5 = 3740 + 238 + 1250 + 2060 = 7288 micro-dollars
        assert!((cost(&u, &light, false) - 0.007_288).abs() < 1e-12);
        assert!((cost(&u, &light, true) - 0.003_644).abs() < 1e-12);
        // without cache prices a cached token costs the full input price
        let bare = p.price("bare").unwrap();
        assert!((cost(&u, &bare, false) - (7120.0 * 3.0 + 412.0 * 15.0) / 1e6).abs() < 1e-12);
        assert_eq!(cost(&u, &Price::FREE, false), 0.0);
        assert!(p.price("unknown").is_none());
    }

    #[test]
    fn bundled_list_parses_and_bad_lists_are_refused() {
        let p = Pricing::bundled().unwrap();
        assert!(!p.as_of.is_empty(), "empty");
        assert!(p.models().count() >= 1);
        for m in p.models() {
            let price = p.price(m).unwrap();
            assert!(price.p_in > 0.0 && price.p_out >= price.p_in && price.p_cached <= price.p_in);
        }
        assert!(Pricing::from_json(r#"{"as_of":"x","models":{"m":{"in":-1,"out":1}}}"#).is_err());
        assert!(Pricing::from_json("{}").is_err());
    }
}
