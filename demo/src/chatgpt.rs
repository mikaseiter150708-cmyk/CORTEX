//! An invented `ChatGPT` export of a chosen size, for the memory check of a large import
//! (spec/20 §2 "Import ChatGPT-Export 1 GB").
//!
//! The same fictional person and projects as the demo corpus, in the format the `chatgpt_export`
//! importer reads: `conversations.json` (newest conversation first, as the product writes it),
//! `message_feedback.json`, `shared_conversations.json`, `user.json`, `chat.html` and a few
//! images. Conversations carry regenerated answers and edited questions as branches, tool calls,
//! hidden system nodes, reasoning nodes and custom instructions. Same seed and size, same bytes.
//! The export is written conversation by conversation; it is never held in memory.

use super::{assistant_text, fill_from, tool_text, user_text, PROJECTS, USER_PLAN, USER_Q};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use std::path::Path;

/// Settings of one export.
#[derive(Debug, Clone, Copy)]
pub struct ExportConfig {
    /// Random seed; the only source of variation.
    pub seed: u64,
    /// `conversations.json` grows until it has at least this many bytes.
    pub bytes: u64,
    /// Write one ZIP instead of a folder.
    pub zip: bool,
}

/// What was written.
#[derive(Debug, Clone)]
pub struct ExportReport {
    /// Conversations in `conversations.json`.
    pub conversations: u64,
    /// Nodes that carry a message.
    pub messages: u64,
    /// Conversations with at least one branch.
    pub branched: u64,
    /// Size of `conversations.json` in bytes.
    pub bytes: u64,
    /// SHA-256 of `conversations.json`, lowercase hex.
    pub sha256: String,
}

/// Newest conversation: 2026-11-19 12:00 UTC, before the day this was written.
const END_S: f64 = 1_795_089_600.0;
/// Mean distance between two conversations, seconds.
const STEP_S: f64 = 47.0 * 60.0;
/// The text the person keeps as custom instructions (the same in every conversation).
const CUSTOM: &str = "I am Mara Lind, a writer and developer in Zürich. Answer briefly, name the trade-off, and say when you are not sure.";
const MODELS: [&str; 3] = ["gpt-test-4", "gpt-test-4-mini", "gpt-test-5"];
/// A 1 × 1 PNG; every image of the export is this picture with its own trailing text chunk.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0x60, 0x60,
    0x00, 0x00, 0x00, 0x05, 0x00, 0x01, 0xa5, 0xf6, 0x45, 0x40, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];
/// Images in the export; messages point to them in turn.
const IMAGES: usize = 24;

/// Where the files of the export go: a folder or one ZIP.
enum Sink {
    Dir(std::path::PathBuf, Option<io::BufWriter<std::fs::File>>),
    Zip(Box<zip::ZipWriter<io::BufWriter<std::fs::File>>>),
}

fn zip_err(e: zip::result::ZipError) -> io::Error {
    io::Error::other(e)
}

impl Sink {
    fn start(&mut self, name: &str, large: bool) -> io::Result<()> {
        match self {
            Sink::Dir(dir, cur) => {
                if let Some(mut f) = cur.take() {
                    f.flush()?;
                }
                *cur = Some(io::BufWriter::with_capacity(
                    1 << 20,
                    std::fs::File::create(dir.join(name))?,
                ));
                Ok(())
            }
            Sink::Zip(z) => {
                let opt = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated)
                    .large_file(large);
                z.start_file(name, opt).map_err(zip_err)
            }
        }
    }

    fn finish(self) -> io::Result<()> {
        match self {
            Sink::Dir(_, cur) => cur.map_or(Ok(()), |mut f| f.flush()),
            Sink::Zip(z) => z.finish().map_err(zip_err)?.flush(),
        }
    }
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Sink::Dir(_, Some(f)) => f.write(buf),
            Sink::Dir(_, None) => Err(io::Error::other("no file was started")),
            Sink::Zip(z) => z.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Sink::Dir(_, Some(f)) => f.flush(),
            Sink::Dir(_, None) => Ok(()),
            Sink::Zip(z) => z.flush(),
        }
    }
}

/// An id in the shape the product uses (`8-4-4-4-12` hex digits).
fn uuid(rng: &mut ChaCha8Rng) -> String {
    let a: u128 = rng.gen();
    let h = format!("{a:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

fn image_id(k: usize) -> String {
    format!("file-demo{k:04}")
}

/// One conversation while it is built.
struct Tree {
    mapping: Map<String, Value>,
    model: &'static str,
    /// Seconds since the epoch of the node written last.
    t: f64,
    messages: u64,
    branched: bool,
}

impl Tree {
    /// Add a node under `parent` and return its id.
    fn node(
        &mut self,
        rng: &mut ChaCha8Rng,
        parent: Option<&str>,
        message: Option<Value>,
    ) -> String {
        let id = uuid(rng);
        let message = message.map(|mut m| {
            m["id"] = json!(id);
            self.messages += 1;
            m
        });
        if let Some(p) = parent {
            if let Some(kids) = self
                .mapping
                .get_mut(p)
                .and_then(|n| n.get_mut("children"))
                .and_then(Value::as_array_mut)
            {
                kids.push(json!(id));
            }
        }
        self.mapping.insert(
            id.clone(),
            json!({"id": id, "message": message, "parent": parent, "children": []}),
        );
        id
    }

    /// The body of a message as the product writes it.
    fn message(&mut self, role: &str, content: Value, gap: f64, extra: Value) -> Value {
        self.t += gap;
        let mut metadata = json!({"message_type": null, "timestamp_": "absolute"});
        if role == "assistant" {
            metadata["model_slug"] = json!(self.model);
            metadata["default_model_slug"] = json!(self.model);
        }
        if let (Some(m), Value::Object(e)) = (metadata.as_object_mut(), extra) {
            for (k, v) in e {
                m.insert(k, v);
            }
        }
        let mut message = json!({
            "id": "",
            "author": {"role": role, "name": null, "metadata": {}},
            "create_time": (self.t * 1000.0).round() / 1000.0,
            "update_time": null,
            "content": null,
            "status": "finished_successfully",
            "end_turn": role == "assistant",
            "weight": 1.0,
            "metadata": null,
            "recipient": "all",
            "channel": null,
        });
        message["content"] = content;
        message["metadata"] = metadata;
        message
    }
}

fn text(parts: &str) -> Value {
    json!({"content_type": "text", "parts": [parts]})
}

/// An answer of several paragraphs, now and then with a longer piece of code.
fn answer(rng: &mut ChaCha8Rng, p: &super::Project) -> String {
    let paragraphs = match rng.gen_range(0..100) {
        0..=29 => rng.gen_range(1..3),
        30..=74 => rng.gen_range(3..8),
        _ => rng.gen_range(8..20),
    };
    let mut out: Vec<String> = (0..paragraphs).map(|_| assistant_text(rng, p)).collect();
    if p.code && rng.gen_bool(0.2) {
        let lines: Vec<String> = (0..rng.gen_range(8..60))
            .map(|i| {
                format!(
                    "    let step_{i} = {}_{}({});",
                    p.key,
                    rng.gen_range(0..40),
                    rng.gen_range(0..4000)
                )
            })
            .collect();
        out.push(format!(
            "```rust\nfn {}_pass() {{\n{}\n}}\n```",
            p.key,
            lines.join("\n")
        ));
    }
    out.join("\n\n")
}

fn question(rng: &mut ChaCha8Rng, p: &super::Project, first: bool) -> String {
    let (mut t, _) = user_text(rng, p, first);
    if rng.gen_bool(0.25) {
        t.push_str("\n\n");
        t.push_str(&fill_from(rng, p, USER_Q));
        t.push(' ');
        t.push_str(&fill_from(rng, p, USER_PLAN));
    }
    t
}

/// One conversation of the export: (the JSON, messages, has branches, feedback, shared).
#[allow(clippy::too_many_lines)]
fn conversation(rng: &mut ChaCha8Rng, n: u64) -> (Value, u64, bool, Option<Value>, Option<Value>) {
    let p = &PROJECTS[rng.gen_range(0..PROJECTS.len())];
    let id = uuid(rng);
    let created = END_S - (n as f64) * STEP_S + f64::from(rng.gen_range(-9000..9000_i32));
    let mut tree = Tree {
        mapping: Map::new(),
        model: MODELS[rng.gen_range(0..MODELS.len())],
        t: created,
        messages: 0,
        branched: false,
    };
    let root = tree.node(rng, None, None);
    let system = tree.message(
        "system",
        text(""),
        0.0,
        json!({"is_visually_hidden_from_conversation": true}),
    );
    let mut at = tree.node(rng, Some(&root), Some(system));
    if rng.gen_bool(0.7) {
        let ctx = tree.message(
            "user",
            json!({"content_type": "user_editable_context", "user_profile": CUSTOM, "user_instructions": ""}),
            0.0,
            json!({"is_visually_hidden_from_conversation": true,
                   "user_context_message_data": {"about_user_message": CUSTOM, "about_model_message": ""}}),
        );
        at = tree.node(rng, Some(&at), Some(ctx));
    }
    let turns = match rng.gen_range(0..100) {
        0..=54 => rng.gen_range(1..5),
        55..=89 => rng.gen_range(5..16),
        _ => rng.gen_range(16..70),
    };
    let mut feedback = None;
    for turn in 0..turns {
        // an edited question: the first wording and its answer stay as an inactive branch
        if turn > 0 && rng.gen_bool(0.03) {
            let q = tree.message("user", text(&question(rng, p, false)), 40.0, json!({}));
            let old = tree.node(rng, Some(&at), Some(q));
            let a = tree.message("assistant", text(&answer(rng, p)), 9.0, json!({}));
            tree.node(rng, Some(&old), Some(a));
            tree.branched = true;
        }
        let content = if rng.gen_bool(0.01) {
            let k = rng.gen_range(0..IMAGES);
            json!({"content_type": "multimodal_text", "parts": [
                {"content_type": "image_asset_pointer", "asset_pointer": format!("file-service://{}", image_id(k)),
                 "size_bytes": PNG.len(), "width": 1, "height": 1},
                question(rng, p, turn == 0),
            ]})
        } else {
            text(&question(rng, p, turn == 0))
        };
        let gap = f64::from(rng.gen_range(20..900_i32));
        let q = tree.message("user", content, gap, json!({}));
        at = tree.node(rng, Some(&at), Some(q));
        // a regenerated answer: the first attempt stays as an inactive leaf
        if rng.gen_bool(0.07) {
            let a = tree.message("assistant", text(&answer(rng, p)), 6.0, json!({}));
            tree.node(rng, Some(&at), Some(a));
            tree.branched = true;
        }
        if rng.gen_bool(0.05) {
            let think = tree.message(
                "assistant",
                json!({"content_type": "thoughts", "thoughts": [{"summary": "Weighing the options", "content": assistant_text(rng, p)}]}),
                2.0,
                json!({}),
            );
            at = tree.node(rng, Some(&at), Some(think));
        }
        if p.code && rng.gen_bool(0.08) {
            let (call, _) = tool_text(rng, p, true);
            let mut m = tree.message(
                "assistant",
                json!({"content_type": "code", "language": "python", "text": call}),
                3.0,
                json!({}),
            );
            m["recipient"] = json!("python");
            at = tree.node(rng, Some(&at), Some(m));
            let (result, _) = tool_text(rng, p, false);
            let mut m = tree.message(
                "tool",
                json!({"content_type": "execution_output", "text": result}),
                4.0,
                json!({}),
            );
            m["author"]["name"] = json!("python");
            at = tree.node(rng, Some(&at), Some(m));
        }
        let gap = f64::from(rng.gen_range(4..40_i32));
        let a = tree.message("assistant", text(&answer(rng, p)), gap, json!({}));
        at = tree.node(rng, Some(&at), Some(a));
        if feedback.is_none() && rng.gen_bool(0.004) {
            feedback = Some(json!({
                "id": uuid(rng), "conversation_id": id, "message_id": at,
                "rating": if rng.gen_bool(0.7) { "thumbs_up" } else { "thumbs_down" },
                "create_time": "2026-11-20T12:00:00Z",
            }));
        }
    }
    let title = format!("{}: {}", p.name, super::noun(rng, p));
    let shared = rng.gen_bool(0.002).then(
        || json!({"id": uuid(rng), "conversation_id": id, "title": title, "is_anonymous": true}),
    );
    let v = json!({
        "title": title,
        "create_time": (created * 1000.0).round() / 1000.0,
        "update_time": (tree.t * 1000.0).round() / 1000.0,
        "mapping": tree.mapping,
        "moderation_results": [],
        "current_node": at,
        "plugin_ids": null,
        "conversation_id": id,
        "conversation_template_id": null,
        "gizmo_id": null,
        "is_archived": rng.gen_bool(0.03),
        "safe_urls": [],
        "default_model_slug": tree.model,
        "id": id,
    });
    (v, tree.messages, tree.branched, feedback, shared)
}

/// Counts the bytes of `conversations.json` and hashes them on the way to the sink.
struct Counted<'a> {
    sink: &'a mut Sink,
    hash: Sha256,
    bytes: u64,
}

impl Write for Counted<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.sink.write(buf)?;
        self.hash.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.sink.flush()
    }
}

/// Write the export to `out`: a folder (created) or, with `cfg.zip`, one ZIP file.
///
/// # Errors
/// When `out` cannot be written.
pub fn write_chatgpt_export(cfg: &ExportConfig, out: &Path) -> io::Result<ExportReport> {
    let mut rng = ChaCha8Rng::seed_from_u64(cfg.seed);
    let mut sink = if cfg.zip {
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Sink::Zip(Box::new(zip::ZipWriter::new(io::BufWriter::with_capacity(
            1 << 20,
            std::fs::File::create(out)?,
        ))))
    } else {
        std::fs::create_dir_all(out)?;
        Sink::Dir(out.to_path_buf(), None)
    };
    sink.start("conversations.json", cfg.bytes > 3_500_000_000)?;
    let mut report = ExportReport {
        conversations: 0,
        messages: 0,
        branched: 0,
        bytes: 0,
        sha256: String::new(),
    };
    let (mut feedback, mut shared) = (Vec::new(), Vec::new());
    let mut w = Counted {
        sink: &mut sink,
        hash: Sha256::new(),
        bytes: 0,
    };
    w.write_all(b"[")?;
    while w.bytes < cfg.bytes {
        let (v, messages, branched, fb, sh) = conversation(&mut rng, report.conversations);
        if report.conversations > 0 {
            w.write_all(b", ")?;
        }
        serde_json::to_writer(&mut w, &v).map_err(io::Error::other)?;
        report.conversations += 1;
        report.messages += messages;
        report.branched += u64::from(branched);
        feedback.extend(fb);
        shared.extend(sh);
    }
    w.write_all(b"]")?;
    report.bytes = w.bytes;
    report.sha256 = hex::encode(w.hash.finalize());
    let side = |sink: &mut Sink, name: &str, v: &Value| -> io::Result<()> {
        sink.start(name, false)?;
        serde_json::to_writer(sink, v).map_err(io::Error::other)
    };
    side(&mut sink, "message_feedback.json", &Value::Array(feedback))?;
    side(
        &mut sink,
        "shared_conversations.json",
        &Value::Array(shared),
    )?;
    side(
        &mut sink,
        "user.json",
        &json!({"id": "user-demo", "email": "mara.lind@example.invalid", "chatgpt_plus_user": true}),
    )?;
    sink.start("chat.html", false)?;
    sink.write_all(b"<html><body><p>Demo export. Every conversation is in conversations.json.</p></body></html>")?;
    for k in 0..IMAGES {
        sink.start(&format!("{}-sketch.png", image_id(k)), false)?;
        sink.write_all(PNG)?;
        // bytes after the end of the picture: every image has its own hash
        sink.write_all(format!("demo image {k}").as_bytes())?;
    }
    sink.finish()?;
    Ok(report)
}
