# Gold cases for preferences, decisions, directions, dead ends and outcomes (05 §20.4)

Invented conversations; nobody in them exists.

- `cases.jsonl` — `D01`–`D10`, written for steps 5.5 and 5.9. One line per case, in the format of
  the cases one folder up: `{"id", "lang", "project"?, "records": [{"h", "speaker", "t", "text",
  "conv"?}], "expected": {…}, "fake_llm": {"prefs": […], "directions": […], "outcomes": […]}}`.
  Every expected object names the record its words stand in (`"r"`).
- `spec_overlay.jsonl` — for the spec's own cases `G03`, `G04`, `G08`, `G09`, `G10` (records and
  expectations stay in `../G*.jsonl`): where the evidence stands, and the scripted answers.

`fake_llm` holds the answers the scripted provider gives, in the order the jobs ask (J7 `prefs`, J8
`directions`, J9 `outcomes`). They were written by hand; no model was ever asked. The test with
them therefore checks the way through the pipeline (selection, handles, quote check, storing,
sealing an outcome), not the judgement of a model.

These files sit in their own folder because the lessons gold test reads every `*.jsonl` directly
under `demo/gold/`.
