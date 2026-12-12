//! The wire between the service and `cortex-llm` (spec 22 §4): one JSON object per line over a Unix
//! socket pair the service creates and hands to the helper as its standard input (descriptor 0).
//! Nothing else is open: no path on disk another process could connect to, no TCP port.
//!
//! The helper gets only the finished prompt (system text and turns) and a grammar; never a database,
//! never a path of the record (spec 22 §7). It answers with token counts and the text.

use serde::{Deserialize, Serialize};

/// The descriptor the socket arrives on in the helper (its standard input).
pub const SOCKET_FD: i32 = 0;

/// Seconds without a request after which the helper ends itself (spec 22 §4, like the embedding
/// model in spec 20).
pub const IDLE_EXIT_S: u64 = 60;

/// One turn of the chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// `user` or `assistant`.
    pub role: String,
    /// Text.
    pub content: String,
}

/// What the service asks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// One completion.
    Complete {
        /// Echoed in every answer line.
        id: u64,
        /// System prompt.
        system: String,
        /// Turns, the first is the payload.
        messages: Vec<Turn>,
        /// Output limit in tokens.
        max_tokens: u32,
        /// 0 for every memory step (spec 22 §4); notes use 0.3.
        temperature: f64,
        /// GBNF grammar (root rule `root`); `None`: free text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grammar: Option<String>,
        /// Send the text as it is written (Ask, 05 §19).
        #[serde(default)]
        stream: bool,
    },
    /// Tokens of a text with the model's own tokenizer.
    Count {
        /// Echoed.
        id: u64,
        /// Text.
        text: String,
    },
    /// End now.
    Shutdown,
    /// Debug builds only: try a TCP connection to 127.0.0.1:`port` and say whether it was refused by
    /// the sandbox (spec 22 §10 test 3). A release helper answers `unknown_op`.
    ProbeNetwork {
        /// Echoed.
        id: u64,
        /// Port on the loopback address.
        port: u16,
    },
}

/// Why the model stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// End of its turn.
    End,
    /// Output limit.
    MaxTokens,
}

/// What the helper answers. Lines carry no prompt text except the answer itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    /// The model is loaded (first line after start).
    Ready {
        /// Context length in tokens.
        n_ctx: u32,
        /// Bytes of the weights.
        model_bytes: u64,
        /// Parameters.
        params: u64,
        /// Load time.
        load_ms: u64,
    },
    /// A piece of a streamed answer (whole UTF-8 characters).
    Delta {
        /// Request id.
        id: u64,
        /// Text.
        delta: String,
    },
    /// A finished completion.
    Done {
        /// Request id.
        id: u64,
        /// The whole answer.
        text: String,
        /// Prompt tokens.
        tokens_in: u64,
        /// Output tokens.
        tokens_out: u64,
        /// Stop reason.
        stop: StopReason,
        /// Wall time of the request.
        ms: u64,
    },
    /// A token count.
    Counted {
        /// Request id.
        id: u64,
        /// Tokens.
        tokens: u64,
    },
    /// The network probe's result (debug builds).
    Probe {
        /// Request id.
        id: u64,
        /// The connection was refused by the sandbox (`EPERM`), not by the port.
        blocked: bool,
        /// `errno` of the attempt (0: it connected).
        errno: i32,
    },
    /// Something failed. `code` is fixed text, never a part of the prompt.
    Error {
        /// Request id, when there was one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
        /// `load_failed`, `too_large`, `decode_failed`, `bad_grammar`, `bad_request`, `unknown_op`.
        code: String,
    },
}

/// One line of the wire.
pub fn line<T: Serialize>(v: &T) -> String {
    let mut s = serde_json::to_string(v).unwrap_or_else(|_| "{}".into());
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]
    use super::*;

    #[test]
    fn requests_and_replies_round_trip() {
        let r = Request::Complete {
            id: 7,
            system: "S".into(),
            messages: vec![Turn {
                role: "user".into(),
                content: "hi".into(),
            }],
            max_tokens: 900,
            temperature: 0.0,
            grammar: None,
            stream: false,
        };
        let s = line(&r);
        assert!(s.ends_with('\n') && s.contains("\"op\":\"complete\""));
        assert_eq!(serde_json::from_str::<Request>(s.trim()).unwrap(), r);
        let d = Reply::Done {
            id: 7,
            text: "{}".into(),
            tokens_in: 12,
            tokens_out: 2,
            stop: StopReason::End,
            ms: 5,
        };
        assert_eq!(serde_json::from_str::<Reply>(line(&d).trim()).unwrap(), d);
        let e: Reply =
            serde_json::from_str(r#"{"kind":"error","code":"too_large","id":3}"#).unwrap();
        assert_eq!(
            e,
            Reply::Error {
                id: Some(3),
                code: "too_large".into()
            }
        );
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"op":"shutdown"}"#).unwrap(),
            Request::Shutdown
        );
    }
}
