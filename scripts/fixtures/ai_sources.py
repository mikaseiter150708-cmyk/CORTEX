"""Fixtures for AI chat sources (spec/04 §15.1–15.9, table "Fixtures"). All content invented."""
import hashlib
import json

from common import FX, jl, wjson, wtext, zip_files

CWD = "/Users/lena/code/atlas"
PROJ = FX / "claude_code/projects/-Users-lena-code-atlas"


def cc_line(i, typ, ts, **kw):
    base = {"parentUuid": f"u-{i - 1:02d}" if i > 1 else None, "isSidechain": False, "userType": "external",
            "cwd": CWD, "sessionId": "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01", "version": "2.1.300",
            "gitBranch": "main", "type": typ, "uuid": f"u-{i:02d}", "timestamp": ts}
    base.update(kw)
    # Claude Code uuids are globally unique; derive them from the session so fixtures never collide.
    sid = base["sessionId"][:8]
    base["uuid"] = f"{sid}-u-{i:02d}"
    if base.get("parentUuid"):
        base["parentUuid"] = f"{sid}-u-{i - 1:02d}"
    return base


def claude_code():
    t = "2026-03-03T20:1{}:0{}.000Z"
    s1 = [
        {"type": "queue-operation", "operation": "enqueue", "timestamp": t.format(0, 0), "sessionId": "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01", "content": "Why does sync drop the last row?"},
        cc_line(1, "user", t.format(0, 1), message={"role": "user", "content": "Why does sync drop the last row when the change log is empty?"}),
        cc_line(2, "assistant", t.format(0, 2), message={"id": "msg_01", "model": "claude-test-1", "role": "assistant",
                "content": [{"type": "thinking", "thinking": "The loop condition is off by one.", "signature": "sig"}]}),
        cc_line(3, "assistant", t.format(0, 3), message={"id": "msg_01", "model": "claude-test-1", "role": "assistant",
                "content": [{"type": "text", "text": "The merge loop stops one row early when the log is empty. I will check the test."}]}),
        cc_line(4, "assistant", t.format(0, 4), message={"id": "msg_01", "model": "claude-test-1", "role": "assistant",
                "content": [{"type": "tool_use", "id": "toolu_01", "name": "Bash", "input": {"command": "cargo test -p atlas merge", "description": "Run merge tests"}}]}),
        cc_line(5, "user", t.format(0, 5), message={"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_01",
                "content": "test merge::empty_log ... FAILED\nexpected 3 rows, got 2", "is_error": True}]}),
        cc_line(6, "assistant", t.format(0, 6), message={"id": "msg_02", "model": "claude-test-1", "role": "assistant",
                "content": [{"type": "tool_use", "id": "toolu_02", "name": "Write", "input": {"file_path": "src/merge.rs",
                             "content": "```rust\nfor i in 0..=last {\n    apply(rows[i]);\n}\n```"}}]}),
        cc_line(7, "user", t.format(0, 7), message={"role": "user", "content": [
            {"type": "text", "text": "Here is the screenshot of the failing dashboard."},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="}}]}),
        {"type": "system", "subtype": "compact_boundary", "content": "Conversation compacted", "timestamp": t.format(0, 8), "uuid": "u-08", "sessionId": "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01", "cwd": CWD},
        cc_line(9, "user", t.format(0, 9), isCompactSummary=True, message={"role": "user", "content": "This session continues from an earlier one. Summary: sync merge bug fixed."}),
        {"type": "custom-title", "customTitle": "Atlas sync merge bug", "sessionId": "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01"},
        {"type": "attachment", "attachment": {"type": "environment"}, "timestamp": t.format(1, 0), "uuid": "u-11", "sessionId": "1f0c2a9e-4d6b-4b8e-9a51-0c7e2d3f4a01"},
    ]
    assert len(s1) == 12
    wtext(PROJ / "s1.jsonl", jl(s1))
    s2 = [cc_line(1, "user", "2026-03-04T08:00:00.000Z", sessionId="s2", message={"role": "user", "content": "First complete line."}),
          cc_line(2, "assistant", "2026-03-04T08:00:05.000Z", sessionId="s2", message={"role": "assistant", "content": [{"type": "text", "text": "Second complete line."}]})]
    partial = json.dumps(cc_line(3, "user", "2026-03-04T08:01:00.000Z", sessionId="s2", message={"role": "user", "content": "still being writ"}))[:-20]
    wtext(PROJ / "s2_partial.jsonl", jl(s2) + partial)  # last line has no newline
    sub = [cc_line(i, "user" if i % 2 else "assistant", f"2026-03-05T19:00:0{i}.000Z", sessionId="s3", isSidechain=True, agentId="a1",
                   message={"role": "user", "content": f"Sub-agent task part {i}: list the files touching the merge loop."} if i % 2 else
                   {"role": "assistant", "content": [{"type": "text", "text": f"Sub-agent answer {i}: src/merge.rs and src/log.rs."}]})
           for i in range(1, 5)]
    wtext(PROJ / "s3/subagents/agent-a1.jsonl", jl(sub))
    s4 = [cc_line(1, "assistant", "2026-03-06T21:00:00.000Z", sessionId="s4", message={"role": "assistant", "content": [
              {"type": "text", "text": "I will clean the build folder first."},
              {"type": "tool_use", "id": "toolu_09", "name": "Bash", "input": {"command": "rm -rf build/"}}]}),
          cc_line(2, "user", "2026-03-06T21:00:04.000Z", sessionId="s4", toolDenialKind="user_rejected", message={"role": "user", "content": [
              {"type": "tool_result", "tool_use_id": "toolu_09", "content": "The user doesn't want to proceed with this tool use.", "is_error": True}]})]
    wtext(PROJ / "s4_denied.jsonl", jl(s4))
    s5 = [cc_line(1, "user", "2026-03-07T10:00:00.000Z", sessionId="s5", message={"role": "user",
              "content": "<command-message>review is running…</command-message>\n<command-name>/review</command-name>\n<command-args>auth</command-args>"})]
    wtext(PROJ / "s5_command.jsonl", jl(s5))
    wtext(PROJ / "memory/MEMORY.md", "- [Pricing](pricing.md) — one normal price per plan, no launch discounts\n")
    wtext(PROJ / "memory/pricing.md", "---\nname: pricing\ndescription: One normal price per plan, never launch discounts\nmetadata:\n  type: feedback\n---\n\nShow one normal price per plan.\n\n**Why:** discounts confused clients.\n")


def codex():
    sid = "0198f2a1-6c3b-7d10-9e4f-2a1b3c4d5e6f"
    ts = "2026-03-03T21:14:{:02d}.000Z"
    lines = [
        {"timestamp": ts.format(5), "type": "session_meta", "payload": {"id": sid, "cwd": CWD, "cli_version": "0.42.0",
         "git": {"branch": "main", "commit_hash": "4b825dc642cb6eb9a060e54bf8d69288fbee4904", "repository_url": "git@example.invalid:lena/atlas.git"},
         "instructions": "You are a coding agent."}},
        {"timestamp": ts.format(6), "type": "turn_context", "payload": {"cwd": CWD, "model": "gpt-test-5"}},
        {"timestamp": ts.format(7), "type": "response_item", "payload": {"type": "message", "role": "user", "content": [
            {"type": "input_text", "text": "<environment_context>\n  <cwd>/Users/lena/code/atlas</cwd>\n</environment_context>"}]}},
        {"timestamp": ts.format(8), "type": "response_item", "payload": {"type": "message", "role": "user", "content": [
            {"type": "input_text", "text": "Run the merge tests and tell me what fails."}]}},
        {"timestamp": ts.format(9), "type": "event_msg", "payload": {"type": "user_message", "message": "Run the merge tests and tell me what fails."}},
        {"timestamp": ts.format(10), "type": "response_item", "payload": {"type": "reasoning", "summary": [{"type": "summary_text", "text": "Need to run tests."}]}},
        {"timestamp": ts.format(11), "type": "response_item", "payload": {"type": "function_call", "name": "shell", "arguments": json.dumps({"command": ["cargo", "test", "merge"]}), "call_id": "call_1"}},
        {"timestamp": ts.format(14), "type": "response_item", "payload": {"type": "function_call_output", "call_id": "call_1",
         "output": json.dumps({"output": "1 failed", "metadata": {"exit_code": 1, "duration_seconds": 2.1}})}},
        {"timestamp": ts.format(16), "type": "response_item", "payload": {"type": "message", "role": "assistant", "content": [
            {"type": "output_text", "text": "One test fails: merge::empty_log expects 3 rows and gets 2."}]}},
        {"timestamp": ts.format(16), "type": "event_msg", "payload": {"type": "agent_message", "message": "One test fails: merge::empty_log expects 3 rows and gets 2."}},
        {"timestamp": ts.format(17), "type": "event_msg", "payload": {"type": "token_count", "info": {"total_token_usage": {"input_tokens": 812, "output_tokens": 64}}}},
    ]
    wtext(FX / f"codex_cli/sessions/2026/03/03/rollout-2026-03-03T21-14-05-{sid}.jsonl", jl(lines))


def gemini_cli():
    h = hashlib.sha256(CWD.encode()).hexdigest()
    session = {"sessionId": "g-sess-1", "projectHash": h, "startTime": "2026-03-08T18:00:00.000Z", "lastUpdated": "2026-03-08T18:03:00.000Z",
               "messages": [
                   {"id": "m1", "timestamp": "2026-03-08T18:00:00.000Z", "type": "user", "content": "List the slowest tests in atlas."},
                   {"id": "m2", "timestamp": "2026-03-08T18:00:20.000Z", "type": "gemini", "model": "gemini-test-2",
                    "content": "I ran the suite; merge::big_log takes 4.2 s.",
                    "toolCalls": [{"id": "tc1", "name": "run_shell_command", "args": {"command": "cargo test -- --report-time"},
                                   "result": [{"text": "merge::big_log 4.2s"}], "status": "success"}]},
                   {"id": "m3", "timestamp": "2026-03-08T18:01:00.000Z", "type": "info", "content": "Checkpoint saved."},
                   {"id": "m4", "timestamp": "2026-03-08T18:03:00.000Z", "type": "error", "content": "Quota exceeded for model gemini-test-2."},
               ]}
    wjson(FX / f"gemini_cli/tmp/{h}/chats/session-1.json", session)


def antigravity():
    u = "7e1c0d2b-5a4f-4e3d-8c2b-1a0f9e8d7c6b"
    wtext(FX / f"antigravity/brain/{u}/task.md", "# Task\n\n- [x] Read the merge loop\n- [ ] Add a test for empty logs\n")
    wtext(FX / f"antigravity/brain/{u}/plan.md", "# Plan\n\n1. Reproduce the bug with an empty change log.\n2. Fix the loop bound.\n3. Run the replication test.\n")
    rnd = hashlib.sha256(b"cortex-antigravity-fixture").digest()
    data = b"".join(hashlib.sha256(rnd + bytes([i])).digest() for i in range(16))  # 512 deterministic "random" bytes
    (FX / f"antigravity/conversations/{u}.pb").parent.mkdir(parents=True, exist_ok=True)
    (FX / f"antigravity/conversations/{u}.pb").write_bytes(data)


def claude_export():
    root = "00000000-0000-4000-8000-000000000000"
    msg = lambda u, p, sender, text, ts, **kw: {"uuid": u, "parent_message_uuid": p, "sender": sender, "text": text,
                                                "content": kw.pop("content", [{"type": "text", "text": text, "start_timestamp": ts, "stop_timestamp": ts, "citations": []}]),
                                                "created_at": ts, "updated_at": ts, "attachments": kw.pop("attachments", []), "files": kw.pop("files", [])}
    convs = [
        {"uuid": "c-branch", "name": "Tidepool pricing page", "summary": "", "created_at": "2026-03-10T18:02:41.512345Z", "updated_at": "2026-03-10T18:40:09.001Z",
         "account": {"uuid": "acct-1"}, "chat_messages": [
             msg("m1", root, "human", "Draft three price tiers for Tidepool.", "2026-03-10T18:02:41.900Z"),
             msg("m2a", "m1", "assistant", "Here are three tiers: Free, Plus, Team.", "2026-03-10T18:03:10.000Z"),
             msg("m2b", "m1", "assistant", "Regenerated: Starter, Pro, Studio.", "2026-03-10T18:05:00.000Z"),
             msg("m3", "m2b", "human", "Go with Starter, Pro, Studio. One normal price each.", "2026-03-10T18:06:00.000Z"),
         ]},
        {"uuid": "c-attach", "name": "Kitchen budget", "summary": "", "created_at": "2026-03-11T19:00:00Z", "updated_at": "2026-03-11T19:05:00Z",
         "account": {"uuid": "acct-1"}, "chat_messages": [
             msg("a1", root, "human", "Summarise the attached quote.", "2026-03-11T19:00:01Z",
                 attachments=[{"file_name": "quote.txt", "file_size": 120, "file_type": "text/plain", "extracted_content": "Countertop oak 2.4 m, 1,850 CHF incl. fitting."}],
                 files=[{"file_name": "kitchen.png"}]),
             msg("a2", "a1", "assistant", "The quote is 1,850 CHF for a 2.4 m oak countertop including fitting.", "2026-03-11T19:00:30Z"),
         ]},
        {"uuid": "c-tool", "name": "Weather check", "summary": "", "created_at": "2026-03-12T07:00:00Z", "updated_at": "2026-03-12T07:01:00Z",
         "account": {"uuid": "acct-1"}, "chat_messages": [
             msg("t1", root, "human", "Will it rain in Zürich tomorrow?", "2026-03-12T07:00:01Z"),
             msg("t2", "t1", "assistant", "Let me check.", "2026-03-12T07:00:10Z", content=[
                 {"type": "text", "text": "Let me check."},
                 {"type": "tool_use", "name": "web_search", "input": {"query": "Zürich weather tomorrow"}},
                 {"type": "tool_result", "name": "web_search", "content": [{"type": "text", "text": "Rain from 14:00."}]},
                 {"type": "thinking", "thinking": "Summarise the forecast."},
                 {"type": "text", "text": "Yes, rain from about 14:00."}]),
         ]},
    ]
    projects = [{"uuid": "p-1", "name": "Tidepool", "description": "Mobile app", "prompt_template": "Answer briefly. Prices in CHF.",
                 "docs": [{"uuid": "d-1", "filename": "brief.md", "content": "Tidepool is a tide-pool field guide for families.", "created_at": "2026-03-01T10:00:00Z"}]}]
    users = [{"uuid": "acct-1", "full_name": "Lena Ostrow", "email_address": "lena@example.invalid"}]
    memories = [{"conversations_memory": "Lena prefers answers that start with a one-line summary.", "project_memories": {}}]
    zip_files(FX / "claude_export/data.zip", {"conversations.json": convs, "projects.json": projects, "users.json": users, "memories.json": memories})


def chatgpt():
    def node(i, parent, children, role, text, t, ctype="text", **meta):
        m = None if role is None else {"id": i, "author": {"role": role}, "create_time": t, "content": {"content_type": ctype, "parts": text if isinstance(text, list) else [text]},
                                       "metadata": meta}
        return {"id": i, "parent": parent, "children": children, "message": m}

    def conv_a(v2=False):
        mp = {
            "root": node("root", None, ["n1"], None, None, None),
            "n1": node("n1", "root", ["n2"], "system", "", None, is_visually_hidden_from_conversation=True),
            "n2": node("n2", "n1", ["n3a", "n3b"], "user", "Why does sync drop the last row?", 1772485200.6),
            "n3a": node("n3a", "n2", [], "assistant", "Probably an off-by-one in the loop.", 1772485210.0, model_slug="gpt-test-4"),
            "n3b": node("n3b", "n2", ["n4"], "assistant", "Regenerated: the merge loop stops before the last index.", 1772485250.0, model_slug="gpt-test-4"),
            "n4": node("n4", "n3b", ["n5"], "user", "Show the fix.", 1772485300.0),
            "n5": node("n5", "n4", ["n6"] if not v2 else ["n7"], "assistant", "Use 0..=last instead of 0..last." if not v2 else "Use 0..=last (inclusive range).", 1772485310.0, model_slug="gpt-test-4"),
            "n6": node("n6", "n5", [], "user", "Thanks.", 1772485400.0),
        }
        cur = "n6"
        if v2:  # n6 removed, n5 text changed, n7 + n8 new
            del mp["n6"]
            mp["n7"] = node("n7", "n5", ["n8"], "user", "And a test for the empty log?", 1772571600.0)
            mp["n8"] = node("n8", "n7", [], "assistant", "Add merge::empty_log with three rows.", 1772571610.0, model_slug="gpt-test-4")
            cur = "n8"
        return {"title": "Atlas sync bug" if not v2 else "Atlas sync bug (fixed)", "create_time": 1772485200.51, "update_time": 1772485400.0,
                "conversation_id": "conv-a", "id": "conv-a", "current_node": cur, "default_model_slug": "gpt-test-4", "gizmo_id": None, "is_archived": False, "mapping": mp}

    ctx = "The user is a writer and developer in Zürich. Answer briefly."
    def simple(cid, title, nodes, t0):
        mp = {"root": node("root", None, [nodes[0][0]], None, None, None)}
        for k, (i, role, text, ctype) in enumerate(nodes):
            nxt = [nodes[k + 1][0]] if k + 1 < len(nodes) else []
            parent = nodes[k - 1][0] if k else "root"
            mp[i] = node(i, parent, nxt, role, text, t0 + k * 30, ctype)
        return {"title": title, "create_time": t0, "update_time": t0 + 300, "conversation_id": cid, "id": cid, "current_node": nodes[-1][0], "mapping": mp}
    conv_b = simple("conv-b", "Edited question", [("b1", "user", "How long should a long run be?", "text"), ("b2", "assistant", "About 90 minutes.", "text")], 1772600000.0)
    # (b) edited user message: second user sibling under same parent
    conv_b["mapping"]["root"]["children"] = ["b1", "b1e"]
    conv_b["mapping"]["b1e"] = node("b1e", "root", ["b2e"], "user", "How long should a long run be for a half marathon?", 1772600100.0)
    conv_b["mapping"]["b2e"] = node("b2e", "b1e", [], "assistant", "Build up to about 2 hours.", 1772600110.0)
    conv_b["current_node"] = "b2e"
    conv_c1 = simple("conv-c1", "Custom instructions 1", [("c1", "user", ctx, "user_editable_context"), ("c2", "user", "Plan my week.", "text"), ("c3", "assistant", "Mon: write, Tue: code.", "text")], 1772700000.0)
    conv_c2 = simple("conv-c2", "Custom instructions 2", [("d1", "user", ctx, "user_editable_context"), ("d2", "user", "Plan my weekend.", "text"), ("d3", "assistant", "Sat: garden, Sun: run.", "text")], 1772710000.0)
    conv_d = simple("conv-d", "Whiteboard photo", [("e1", "user", ["What does this say?", {"content_type": "image_asset_pointer", "asset_pointer": "file-service://file-abc"}], "multimodal_text"),
                                                   ("e2", "assistant", "It says: Atlas v2 launch 14 April.", "text")], 1772800000.0)
    png1x1 = bytes.fromhex("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c636060f80f0000040001020d0a2db40000000049454e44ae426082")
    fb = [{"conversation_id": "conv-a", "message_id": "n5", "rating": "thumbsUp", "content": "{}"}]
    zip_files(FX / "chatgpt_export/v1.zip", {"conversations.json": [conv_a(), conv_b, conv_c1, conv_c2, conv_d], "message_feedback.json": fb, "file-abc.png": png1x1})
    conv_e = simple("conv-e", "New in v2", [("f1", "user", "What is a QR bill?", "text"), ("f2", "assistant", "A Swiss payment slip with a QR code.", "text")], 1772900000.0)
    zip_files(FX / "chatgpt_export/v2.zip", {"conversations.json": [conv_a(v2=True), conv_b, conv_c1, conv_c2, conv_d, conv_e], "message_feedback.json": fb, "file-abc.png": png1x1})
    cyc = simple("conv-cyc", "Cycle", [("n1", "user", "one", "text"), ("n2", "assistant", "two", "text"), ("n3", "user", "three", "text"), ("n4", "assistant", "four", "text")], 1773000000.0)
    cyc["mapping"]["n2"]["parent"] = "n4"  # n2.parent = n4 → cycle
    ok = simple("conv-ok", "Fine", [("o1", "user", "still imported", "text"), ("o2", "assistant", "yes", "text")], 1773000500.0)
    wjson(FX / "chatgpt_export/cycle.json", [cyc, ok])


def gemini_takeout():
    base = [("Prompted ", "2026-03-15T07:41:12.345Z"), ("Prompted ", "2026-03-15T07:45:00.000Z"), ("Prompted ", "2026-03-15T07:52:30.000Z"),
            ("Eingegebener Prompt: ", "2026-03-15T09:10:00.000Z"), ("Eingegebener Prompt: ", "2026-03-15T09:20:00.000Z"),
            ("Prompted ", "2026-03-15T09:31:00.000Z"),
            ("Prompted ", "2026-03-16T20:00:00.000Z"), ("Eingegebener Prompt: ", "2026-03-16T20:12:00.000Z"), ("Prompted ", "2026-03-16T20:20:00.000Z")]
    prompts = ["Plan a 3-day trip to Lyon", "Add a museum on day 2", "Make it cheaper", "Wie lange kocht Risotto?", "Und mit Steinpilzen?",
               "Translate the recipe to English", "Write a haiku about tides", "Noch eins, kürzer", "One about rain"]
    items = []
    for k, ((pre, t), p) in enumerate(zip(base, prompts)):
        it = {"header": "Gemini Apps", "title": pre + p, "time": t, "products": ["Gemini Apps"], "activityControls": ["Gemini Apps Activity"],
              "safeHtmlItem": [{"html": f"<p>Answer {k + 1}: <a href=\"https://example.invalid/{k}\">source</a> and <b>details</b>.</p>"}]}
        if k == 5:
            del it["safeHtmlItem"]
        items.append(it)
    wjson(FX / "gemini_takeout/Takeout/My Activity/Gemini Apps/MyActivity.json", items)


def cursor():
    wtext(FX / "cursor/make_fixture.rs", '''//! Test helper (spec/04 fixtures): builds a Cursor `state.vscdb` with both chat formats.
//! Used by the cursor importer tests; all content invented.
use rusqlite::Connection;

/// Create `state.vscdb` and `workspace.json` inside `dir`.
pub fn make_cursor_fixture(dir: &std::path::Path) -> rusqlite::Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let c = Connection::open(dir.join("state.vscdb"))?;
    c.execute_batch("CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);
                     CREATE TABLE cursorDiskKV (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);")?;
    let composer = r#"{"composerId":"c1","name":"Fix merge loop","createdAt":1772485200000,"lastUpdatedAt":1772485500000,
        "fullConversationHeadersOnly":[{"bubbleId":"b1","type":1},{"bubbleId":"b2","type":2},{"bubbleId":"b3","type":2},{"bubbleId":"b4","type":1}]}"#;
    c.execute("INSERT INTO cursorDiskKV VALUES ('composerData:c1', ?1)", [composer])?;
    let bubbles = [
        ("b1", r#"{"type":1,"text":"Why does the merge loop skip the last row?","createdAt":1772485200100}"#),
        ("b2", r#"{"type":2,"text":"The range is exclusive; use 0..=last.","createdAt":1772485210000}"#),
        ("b3", r#"{"type":2,"text":"","toolFormerData":{"name":"run_terminal_cmd","rawArgs":"{\\"command\\":\\"cargo test\\"}","status":"completed"},"timingInfo":{"clientStartTime":1772485220000}}"#),
        ("b4", r#"{"type":1,"text":"Great, that fixed it.","createdAt":1772485300000}"#),
    ];
    for (id, json) in bubbles {
        c.execute("INSERT INTO cursorDiskKV VALUES (?1, ?2)", [format!("bubbleId:c1:{id}"), json.to_string()])?;
    }
    let old = r#"{"tabs":[{"tabId":"t1","chatTitle":"Old chat","bubbles":[{"type":"user","text":"Explain lifetimes"},{"type":"ai","text":"A lifetime names how long a reference is valid.","modelType":"gpt-test-4"}]}]}"#;
    c.execute("INSERT INTO ItemTable VALUES ('workbench.panel.aichat.view.aichat.chatdata', ?1)", [old])?;
    c.execute("INSERT INTO ItemTable VALUES ('composer.composerData', ?1)", [r#"{"allComposers":[{"composerId":"c1"}]}"#])?;
    std::fs::write(dir.join("workspace.json"), r#"{"folder":"file:///Users/lena/code/atlas"}"#)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(())
}
''')


def build():
    claude_code(); codex(); gemini_cli(); antigravity(); claude_export(); chatgpt(); gemini_takeout(); cursor()
