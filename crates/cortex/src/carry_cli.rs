//! `cortex carry [<conv>] [--copy] [--local]` (spec 25 §2, 07 §4.3): a conversation taken to another
//! AI. Without a conversation it lists the five the person may choose from (never chooses one
//! itself); with one it prints the block from `POST /api/tools/recall` (mode `carry_over`) — the
//! same door and the same approval as every recall, so an agent at a shell needs its own approval
//! (spec 23). `--copy` puts the block on the pasteboard as a concealed type, and only when the
//! person turned "Carry over: allow copy" on.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line program prints its result"
)]

// the pasteboard calls live under `src/ffi/` (spec 01 §4.3)
#[path = "ffi/pasteboard.rs"]
pub(crate) mod pasteboard;

use crate::Ctx;
use serde_json::{json, Value};

/// The setting that allows a copy (spec 25 §5, off by default).
pub const ALLOW_COPY: &str = "carry.allow_copy";

/// What the command was asked.
#[derive(Debug, Clone, Default)]
pub struct Args {
    /// `conv_…`; `None`: list the suggestions.
    pub conversation: Option<String>,
    /// Put the block on the pasteboard.
    pub copy: bool,
    /// The block goes to a model on this Mac: build it for the caller's own locality instead of
    /// for a cloud model.
    pub local: bool,
    /// Token budget.
    pub budget: Option<u32>,
    /// A named pasteboard instead of the general one (tests only; the command line has no flag).
    pub pasteboard: Option<String>,
}

fn day_time(ms: i64) -> String {
    let tz = jiff::tz::TimeZone::system();
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| "?".into(),
        |t| tz.to_datetime(t).strftime("%-d %b %H:%M").to_string(),
    )
}

/// The body of the recall a carry over sends.
#[must_use]
pub fn body(a: &Args) -> Value {
    let mut b = json!({
        "mode": "carry_over",
        "source_conversation": a.conversation,
        // printed or copied text goes wherever the person pastes it: built for a cloud model
        // unless the person says the target runs on this Mac (spec 25 §5)
        "target": if a.local && !a.copy { "auto" } else { "copy" },
    });
    if let Some(n) = a.budget {
        b["budget_tokens"] = json!(n);
    }
    b
}

/// Is a copy allowed? The setting's value, `false` when it cannot be read.
fn copy_allowed(cx: &Ctx) -> Result<bool, u8> {
    let v = cx.feature_call(
        "GET",
        &format!("/api/settings/{ALLOW_COPY}"),
        None,
        "carry --copy",
    )?;
    Ok(v["value"].as_bool() == Some(true))
}

/// The error of a copy without the setting (exit 6, 07 §4.2 "function off").
#[must_use]
pub fn copy_off() -> Value {
    json!({"error": {
        "code": "FEATURE_DISABLED",
        "message": "Carry over: copying is off",
        "retryable": false,
        "hint": "A copied block can end up in any app. Turn it on in the CORTEX app (the first Copy in the preview sheet offers it; it asks for Touch ID).",
        "details": {"setting": ALLOW_COPY},
    }})
}

/// Run the command.
pub fn run(cx: &Ctx, a: &Args) -> Result<(), u8> {
    let Some(conv) = &a.conversation else {
        let v = cx.feature_call("GET", "/api/carry/suggestions", None, "carry")?;
        cx.out(&v, |v| {
            let rows: Vec<String> = v["conversations"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    format!(
                        "{}  {}  {}  {}{}",
                        c["id"].as_str().unwrap_or(""),
                        day_time(c["last_human_at"].as_i64().unwrap_or(0)),
                        c["source"].as_str().unwrap_or(""),
                        c["title"].as_str().unwrap_or(""),
                        if c["resting"] == false {
                            "  (not processed yet)"
                        } else {
                            ""
                        }
                    )
                })
                .collect();
            if rows.is_empty() {
                "No conversation of yours yet.".into()
            } else {
                format!(
                    "{}\n\nCarry one over: cortex carry <conv_…>",
                    rows.join("\n")
                )
            }
        });
        return Ok(());
    };
    if !conv.starts_with("conv_") {
        return Err(cx.fail(&json!({"error": {"code": "INVALID_ARGUMENT",
            "message": "name the conversation by its conv_ id", "hint": "`cortex carry` lists your newest ones."}})));
    }
    if a.copy && !copy_allowed(cx)? {
        return Err(cx.fail(&copy_off()));
    }
    let v = cx.feature_call("POST", "/api/tools/recall", Some(&body(a)), "carry")?;
    let text = v["packed"].as_str().unwrap_or("").to_string();
    if a.copy {
        pasteboard::write_concealed(a.pasteboard.as_deref(), &text).map_err(|e| {
            cx.fail(
                &json!({"error": {"code": "INTERNAL", "message": format!("could not copy: {e}")}}),
            )
        })?;
        cx.out(&v, |v| {
            format!(
                "copied · {} tokens · {} (concealed: clipboard managers do not keep it)",
                v["tokens"].as_u64().unwrap_or(0),
                v["recall"].as_str().unwrap_or("")
            )
        });
        return Ok(());
    }
    cx.out(&v, |_| text.clone());
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    #[test]
    fn printed_and_copied_blocks_are_built_for_a_cloud_model() {
        let a = Args {
            conversation: Some("conv_x".into()),
            ..Args::default()
        };
        assert_eq!(body(&a)["target"], "copy");
        let local = Args {
            local: true,
            ..a.clone()
        };
        assert_eq!(body(&local)["target"], "auto");
        let both = Args {
            copy: true,
            ..local
        };
        assert_eq!(body(&both)["target"], "copy", "a copy never stays local");
        assert_eq!(body(&a)["mode"], "carry_over");
        assert_eq!(copy_off()["error"]["code"], "FEATURE_DISABLED");
    }
}
