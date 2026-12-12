//! REST routes of Studio (02 §6, phase 8). Thin: every handler calls `cortex_core::studio` on a
//! reader or inside one write transaction. The person's routes (an agent uses the MCP tools
//! `studio_create` / `studio_get`, spec 23 §2). A run is written by the built-in model when spec 22
//! lets Ask run on it (D-081), else it takes the No-AI way and the audio briefing answers `Needs an
//! AI model…`. The briefing is read by the Mac's own voice.
//!
//! * `GET /api/studio` — the outputs and the formats
//! * `POST /api/studio/resolve` `{selection}` — what a selection is (label, entries, the 5,000 line)
//! * `POST /api/studio/estimate` `{format, selection, options}` — the line of 02 §2.2
//! * `POST /api/studio` `{format, selection, options}` — make and keep an output
//! * `GET|DELETE /api/studio/{id}`, `GET /api/studio/{id}/markdown`, `GET /api/studio/{id}/print`
//!   (the report or outline as one printable page: A4 and Letter, black on white)
//! * `POST /api/studio/{id}/proof` — seal a report (Attach proof)
//! * `POST /api/studio/{id}/notebook` — hand the selection to Notebooks
//! * `POST /api/studio/{id}/grade` `{answers}` — grade a quiz attempt
//!
//! The list for the front end is `docs/api/studio.md`.

use crate::error::{ApiError, ApiResult};
use crate::state::State;
use axum::extract::{Path, State as AxState};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use cortex_core::ledger::Ledger;
use cortex_core::selection::Selection;
use cortex_core::studio::{self, Deps, Request};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type St = AxState<Arc<State>>;

/// The routes, to be merged into the main router.
pub fn routes() -> Router<Arc<State>> {
    Router::new()
        .route("/api/studio", get(list).post(create))
        .route("/api/studio/resolve", post(resolve))
        .route("/api/studio/estimate", post(estimate))
        .route("/api/studio/{id}", get(one).delete(remove))
        .route("/api/studio/{id}/markdown", get(markdown))
        .route("/api/studio/{id}/print", get(print))
        .route("/api/studio/{id}/proof", post(proof))
        .route("/api/studio/{id}/notebook", post(notebook))
        .route("/api/studio/{id}/grade", post(grade))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cortex_core::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiError::new("INTERNAL", "worker stopped"))?
        .map_err(ApiError::from)
}

fn to_json<T: serde::Serialize>(v: &T) -> ApiResult<Value> {
    serde_json::to_value(v).map_err(|e| ApiError::new("INTERNAL", e.to_string()))
}

async fn list(AxState(s): St) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::list(&*s.db().reader()?, 200)).await?;
    let formats: Vec<Value> = studio::FORMATS
        .iter()
        .map(|(k, n, m)| json!({"key": k, "name": n, "needs_model": m}))
        .collect();
    Ok(Json(
        json!({"outputs": to_json(&v)?, "formats": formats, "model": Value::Null}),
    ))
}

#[derive(Deserialize)]
struct Sel {
    selection: Selection,
}

async fn resolve(AxState(s): St, Json(b): Json<Sel>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let r = s.db().reader()?;
        let mask = cortex_core::notebooks::mask(&r, cortex_core::recall::Destination::Ui)?;
        cortex_core::selection::resolve(&r, &b.selection, &mask)
    })
    .await?;
    Ok(Json(json!({
        "label": v.label, "entries": v.refs.len(), "total": v.total, "large": v.large, "hash": v.hash,
    })))
}

async fn estimate(AxState(s): St, Json(b): Json<Request>) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::estimate(&*s.db().reader()?, &b, None)).await?;
    Ok(Json(json!({"estimate": to_json(&v)?})))
}

async fn create(AxState(s): St, Json(b): Json<Request>) -> ApiResult<Json<Value>> {
    let fmt = b.format.clone();
    let v = blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        let home = s.home().root().to_path_buf();
        let voice = cortex_core::studio::voice::SystemVoice;
        let have_voice = cortex_core::studio::voice::SystemVoice::available();
        // the built-in model when spec 22 lets it answer (D-081), else the No-AI way
        let (o, _waiting) = crate::builtin_api::with_ask_model_on(
            &s,
            &tx,
            &crate::builtin_api::load_now,
            |model| {
                let deps = Deps {
                    model,
                    voice: if have_voice { Some(&voice) } else { None },
                    ledger: Some(&l),
                    home: Some(&home),
                    ..Deps::default()
                };
                studio::run(&tx, &b, &deps, "human", s.now())
            },
        );
        let o = o?;
        drop(l);
        tx.commit()?;
        Ok(o)
    })
    .await?;
    tracing::info!(event = "studio.made", format = %fmt, mode = %v.mode);
    Ok(Json(json!({"output": to_json(&v)?})))
}

async fn one(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::get(&*s.db().reader()?, &id)).await?;
    Ok(Json(json!({"output": to_json(&v)?})))
}

async fn remove(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    blocking(move || studio::delete(&s.db().writer(), &id)).await?;
    Ok(Json(json!({"deleted": true})))
}

async fn markdown(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::markdown(&*s.db().reader()?, &id)).await?;
    Ok(Json(json!({"markdown": v})))
}

/// The print page of a report or an outline (02 §6.7: A4 and Letter, black on white, Inter and
/// JetBrains Mono as the app has them, fingerprint and date in the footer when sealed). "Save as
/// PDF" is the system's print dialog: nothing is uploaded.
async fn print(AxState(s): St, Path(id): Path<String>) -> Response {
    let r = blocking(move || {
        let md = studio::markdown(&*s.db().reader()?, &id)?;
        let o = studio::get(&*s.db().reader()?, &id)?;
        Ok((md, o))
    })
    .await;
    match r {
        Ok((md, o)) => {
            let html = print_page(&o.title, &md, o.fingerprint.as_deref());
            (
                [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
                html,
            )
                .into_response()
        }
        Err(e) => e.into_response(),
    }
}

fn esc(s: &str) -> String {
    cortex_core::notebooks::export::esc(s)
}

/// Markdown of a report or an outline → one page (headings, lists, footnotes, slide breaks).
fn print_page(title: &str, md: &str, fingerprint: Option<&str>) -> String {
    let mut body = String::new();
    let mut in_list = false;
    for line in md.lines() {
        let l = line.trim_end();
        let close = |body: &mut String, in_list: &mut bool| {
            if *in_list {
                body.push_str("</ul>");
                *in_list = false;
            }
        };
        if let Some(h) = l.strip_prefix("# ") {
            close(&mut body, &mut in_list);
            body.push_str(&format!("<h1>{}</h1>", esc(h)));
        } else if let Some(h) = l.strip_prefix("## ") {
            close(&mut body, &mut in_list);
            body.push_str(&format!("<h2>{}</h2>", esc(h)));
        } else if l == "---" {
            close(&mut body, &mut in_list);
            body.push_str("<hr class=\"slide\">");
        } else if let Some(item) = l.strip_prefix("- ") {
            if !in_list {
                body.push_str("<ul>");
                in_list = true;
            }
            body.push_str(&format!("<li>{}</li>", marks(&esc(item))));
        } else if l.starts_with("[^") {
            close(&mut body, &mut in_list);
            body.push_str(&format!("<p class=\"fn\">{}</p>", marks(&esc(l))));
        } else if l.is_empty() {
            close(&mut body, &mut in_list);
        } else {
            close(&mut body, &mut in_list);
            body.push_str(&format!("<p>{}</p>", marks(&esc(l))));
        }
    }
    if in_list {
        body.push_str("</ul>");
    }
    let foot = fingerprint.map_or_else(String::new, |f| {
        format!(
            "<footer>Sealed as an entry \u{b7} fingerprint <code>{}</code></footer>",
            esc(f)
        )
    });
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{}</title><style>\
@page {{ size: A4; margin: 22mm 20mm; }} @media print and (max-width: 8.6in) {{ @page {{ size: letter; }} }}\
body {{ font: 11pt/1.55 Inter, -apple-system, Helvetica, sans-serif; color: #000; background: #fff; max-width: 170mm; margin: 0 auto; }}\
h1 {{ font-size: 20pt; font-weight: 600; margin: 0 0 4mm; }} h2 {{ font-size: 13pt; font-weight: 600; margin: 7mm 0 2mm; \
border-bottom: 0.5pt solid #000; padding-bottom: 1mm; }} ul {{ padding-left: 5mm; }} li {{ margin: 1.2mm 0; }}\
sup {{ font: 7pt 'JetBrains Mono', ui-monospace, monospace; }} p.fn {{ font-size: 8.5pt; margin: 1mm 0; }}\
code {{ font-family: 'JetBrains Mono', ui-monospace, monospace; }} hr.slide {{ border: 0; border-top: 0.5pt dashed #000; \
margin: 8mm 0; page-break-after: always; }} footer {{ position: fixed; bottom: 6mm; font-size: 8pt; }}\
</style></head><body>{}{}</body></html>",
        esc(title),
        body,
        foot
    )
}

/// `[^3]` → a superscript 3.
fn marks(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("[^") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find(']') {
            Some(j) if after[..j].chars().all(|c| c.is_ascii_digit()) => {
                out.push_str(&format!("<sup>{}</sup>", &after[..j]));
                rest = &after[j + 1..];
                if let Some(r) = rest.strip_prefix(':') {
                    rest = r;
                }
            }
            _ => {
                out.push_str("[^");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

async fn proof(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || {
        let mut w = s.db().writer();
        let tx = w.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let l = Ledger::load(&tx, s.clock())?;
        studio::attach_proof(&tx, &l, &id, s.now())?;
        drop(l);
        tx.commit()?;
        drop(w);
        studio::get(&*s.db().reader()?, &id)
    })
    .await?;
    Ok(Json(json!({"output": to_json(&v)?})))
}

async fn notebook(AxState(s): St, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::to_notebook(&s.db().writer(), &id, s.now())).await?;
    Ok(Json(json!({"notebook": to_json(&v)?})))
}

#[derive(Deserialize)]
struct Grade {
    answers: Vec<String>,
}

async fn grade(
    AxState(s): St,
    Path(id): Path<String>,
    Json(b): Json<Grade>,
) -> ApiResult<Json<Value>> {
    let v = blocking(move || studio::grade(&s.db().writer(), &id, &b.answers, s.now())).await?;
    Ok(Json(json!({"result": v})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_print_page_has_superscripts_and_slide_breaks() {
        let p = print_page(
            "Report: x",
            "# Report: x\n\n## Summary\n\n- It works.[^1]\n---\n[^1]: \u{201c}It works.\u{201d}",
            Some("3f9a c02d 71b8 e44e"),
        );
        assert!(p.contains("<li>It works.<sup>1</sup></li>"));
        assert!(p.contains("<hr class=\"slide\">"));
        assert!(p.contains("fingerprint <code>3f9a c02d 71b8 e44e</code>"));
        assert!(!p.contains("<script"));
        assert!(!p.contains("http"), "no outside resource");
    }
}
