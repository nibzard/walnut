# Review of a real Walnut workspace

Research date: 2026-12-18. Source: `/home/agent/.walnut.db`, read through a
snapshot (`sqlite3 -readonly ... ".backup"`). Compared against
[the intent](../knowledge/projects/walnut/intent.md).

## Data

- 6 sessions from 2026-12-17 to 2026-12-18: an `ohya-cloud` bug review
  with 2 delegated agents, a `zping` review and fix, and a food tracker.
- 194 main model calls (`gpt-6.3-astra`). 1.99 M input tokens, 53 %
  cached, 29 k output tokens, 713 s of model time.
- The 2 delegated `ohya-cloud` reviewers used 529 k input tokens. One
  reviewer used 427 k in 41 calls.

## Verified findings

- Evidence and recovery work. `_log` keeps every call and result. The
  "what have we been working on" turn recovered the `zping` work from
  `_log`. The claimed `zping` edits exist in `/home/agent/zping`
  (4 modified files, 3 new files, not committed).
- Undo works. `_undo` holds inverse SQL for each memory and diary insert.
- Memory works. 2 `walnut_memory` facts reach later turns as context.
- The answer reviewer rewrote 4 of 5 food answers (`revision` =
  `unsupported`). The rewrites removed claims without computation, for
  example "time to goal 9–12 months". Each rewrite is a second full
  answer generation.
- Bug: `is_destructive_sql` in `src/wasm/runtime.rs` matches keywords as
  substrings of the whole SQL text, data included. The food import
  contained "2 drops agave", which matched `DROP`. The runtime denied a
  plain `CREATE TABLE` plus `INSERT` from Python. The direct `sql` path
  uses the SQLite authorizer in `src/sandbox.rs` and allowed the same
  kind of statement at turn 483. The agent then told the user to enable
  `--allow-destructive`, which was not necessary.
- `UPDATE` needs `--allow-destructive` (`src/sandbox.rs`, `Update`
  branch), but `src/undo.rs` records an inverse for each update. At turn
  497 a portion-text correction failed. Rows 1 and 3 of `food_diary`
  keep the old text. The answer reported this in a final italic "Diary
  note", but its first line said "Logged" and "consistent with our
  earlier estimates".
- No learning happened. `skills` holds only the 32 seeds. `_proposals`,
  `_specializations`, `_skill_runs`, and `_verified_programs` are empty.
  Food logging repeated in 3 turns. `specialize` appeared in matching
  skills but was never used.
- Inference instead of computation: at turn 515 the model typed 55 daily
  totals from a pasted CSV into a Python literal. All 55 match the CSV,
  but nothing parsed the data.
- A pasted CSV (17.8 kB) stays in `_log`, not in `_inputs`. The agent
  hit "combined output too large" and then read the text back as hex in
  6 kB chunks. The same pattern appears at turn 239, where the agent
  read its own failed command back from `_log`.
- Capability overclaim: the food answer says "you can also send photos".
  No file in `src/` handles image input.
- Luna's arithmetic check at turn 465 returned 0.85 for "Any arithmetic
  issues?". The arithmetic was correct, and the agent ignored the score.
- Delegated task 3 reported "local file access is disabled". The parent
  had `local` and `yolo` grants, so the spawned agent did not get them.
- The `zping` fix turn reread the same `src/main.rs` ranges about 25
  times with `sed`.

## User view (terminal transcript, same session)

- Width: the terminal was about 47 columns wide. `src/terminal.rs` draws a
  grid only at a width of 66 or more (or 22 per column). Narrower tables
  become stacked "Header value" lines. Every food answer used 3 to 8
  tables, so a 2-row fact became 10 or more lines.
- Length: the soul asks for concise answers. The profile answer showed an
  empty diary with 5 zero rows. The CSV answer printed the profile and
  today's diary again without a request.
- Latency: food turns took 23–38 s. The reviewer rewrite added 7–10 s
  each (turn 465: first answer at 27 s, final at 37 s). The user sees only
  the final answer.
- Cost: "yes import" took 14 calls, 134,910 tokens, and 38.2 s, and saved
  nothing. "hi" took 2 calls and 5.7 s.
- Paste: the 207-line CSV echoed in full into the chat. Long input lines
  wrapped to column 0 ("regula" / "r square").
- Dead end: the agent said "enable --allow-destructive and say import
  again". `/permissions` in a chat accepts only `read` and `ask`
  (`src/chat.rs`). The flag works only at start, and a new `walnut` chat
  starts a new session. "You don't need to resend the CSV" then depends on
  the new session finding turn 515 in `_log`.

## Runtime mechanics (second pass)

- Routing: Luna answers `effort`, `delegation`, and sometimes `memory`
  and `skill` (`_decisions`, `internal:route`). The CSV turn 515 (207
  rows, analysis) routed to `low` effort at 0.83. Turn 523 got the
  `spreadsheets` skill at confidence 0.38; that skill reads `_inputs`,
  which was empty because pasted text never becomes an input.
- History: `sql/history.sql` keeps only the user message and final answer
  of completed turns. Tool results of earlier turns leave the context, so
  later turns re-read `_log`.
- Review loop (`src/decisions.rs` `review`): the evidence is only the
  tool outputs of the current turn (4,000 characters each, 19,000 in
  total). Facts from memory or earlier turns look unsupported. Flag:
  `contradicted` probability >= 0.7 or `continue` >= 0.8. All 4 food
  turns with tools were rewritten. Turn 497 was a real catch (the draft
  hid the failed `UPDATE`). Turns 465 and 483 were mostly rewording; 483
  removed a correct target BMI (26.0 = 90 / 1.86²). Coding turns 2, 173,
  and 239 scored `contradicted` at 0.45–0.49 and were not rewritten.
- Prompt cache: in turn 239, 30 of 61 calls had only 2,770 cached tokens
  (the instructions) or 0. Uncached input was 521 k of 1.03 M. The request
  prefix in `src/model.rs` looks stable within a turn. 34 of the 61 model
  bodies carry `encrypted_content` reasoning items. Hypothesis: replayed
  reasoning items or the provider break the prefix. Not verified.
- Effect journal: `_wasm_effects` records every host call and SQL read.
  Turn 239 has 123 `sql_read` effects; all read the agent's own failed
  command back from `_log` as hex in 225-character pieces. Turn 523 has 26
  for the CSV. Cause: `host('reads')` returns a text table capped by
  `max_chars` (8,000), and nothing gives Python a large `_log` value
  directly.
- Team bug: `spawn` ignores `local: true`. Only `delegate` writes
  `_team_roots` (`src/team.rs`, around line 533). Helper task 3 got
  `["destructive"]` (from the parent's `yolo`) and no `local`, so it could
  write but could not read files.
- Team cost: budget 1 (2 delegated reviewers) used 557,363 tokens.
  `luna:progress` checks rated both workers not stalled (0.00–0.01).
- Learning trigger: `sql/repeated.sql` promotes only `_team_drafts`
  queries that match a regex for `SELECT agg(col) FROM t WHERE col op
  NUMBER`. Food queries use a string date, and inserts never qualify.
  `_team_drafts` is empty. The model never called `specialize` itself.

## Update of 2026-12-19

The two defects are fixed. See [the bug fixes](2026-12-19-review-bug-fixes.md).

- Python SQL writes use the SQLite authorizer now, as the direct path
  does. An insert with "2 drops agave" passes.
- `spawn` gives local reads to its helper when the call sets `local: True`.
- An undoable `UPDATE` still needs the grant. The documentation states
  this contract. A change is recommendation 1.
- A large pasted table still stays in `_log`. A change is recommendation
  2.

## Open questions

- Should an undoable `UPDATE` count as destructive?
- Should a large pasted table become an `_inputs` artifact?
