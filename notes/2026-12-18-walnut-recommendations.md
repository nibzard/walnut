# Walnut recommendations from a real workspace

Date: 2026-12-18. Evidence: a read-only snapshot of `/home/agent/.walnut.db`
(6 sessions, 2026-12-17 to 2026-12-18). Detailed findings are in
[the workspace review](2026-12-18-walnut-db-review.md). The principles are in
[the intent](../knowledge/projects/walnut/intent.md).

## Summary

The infrastructure works: the journal, undo, memory, the sandbox, and recall.
The weak parts are hand-built judgment logic: a keyword permission check, a
classifier reviewer with a narrow evidence window, a regex learning trigger,
and a custom tool grammar with output caps. These parts cause the bugs and
most of the waste. The recommendation is to keep the infrastructure, delete
the judgment logic, and measure each deletion on tasks from the user's own
journal.

## Verdict by promise

| Promise | Delivered | Evidence |
|---|---|---|
| Save evidence and deliverables | Yes | `_log`, `_wasm_effects`, and `_undo` hold every call, effect, and inverse. |
| Continue from committed steps | Yes, at a high cost | Recall found the `zping` work. Re-reads and cache misses cost tokens. |
| Verify the answer independently | Partly | The reviewer sees only this turn's tool output. |
| Turn recurring inference into computation | No | `skills` holds only the 32 seeds. No proposal, specialization, or skill run exists. |
| Enforce permissions in the runtime | Yes, with 2 bugs | False-positive `DROP` check. `spawn` does not grant file access. |

## Findings that drive the recommendations

### Bugs

1. **Keyword check in Python SQL writes.** `is_destructive_sql` in
   `src/wasm/runtime.rs` matches `DROP`, `DELETE`, `ALTER`, `TRUNCATE`, and
   `REPLACE` as substrings of the whole SQL text, data included. The food
   import contained "2 drops agave". The runtime denied a plain `CREATE TABLE`
   plus `INSERT`. The direct `sql` path uses the SQLite authorizer in
   `src/sandbox.rs` and allowed the same kind of statement at turn 483. The
   agent then told the user to enable `--allow-destructive`, which was not
   necessary. In a chat, `/permissions` accepts only `read` and `ask`, so the
   user cannot grant the flag without a restart and a new session.
2. **`spawn` ignores `local: true`.** Only `delegate` writes `_team_roots`
   (`src/team.rs`, near line 533). Helper task 3 got `["destructive"]` from
   the parent's `yolo`, but not `local`. It could write but could not read
   files, so its review was empty.

### Mechanics

1. **Review loop.** `review` in `src/decisions.rs` sends only the current
   turn's tool outputs as evidence: 4,000 characters for each result and
   19,000 in total. Facts from memory or earlier turns look unsupported.
   All 4 food turns with tool calls were rewritten.
   - Turn 497 was a real catch: the draft hid a failed `UPDATE`.
   - Turns 465 and 483 were mostly rewording. Turn 483 removed a correct
     target BMI (26.0 = 90 / 1.86²).
   - Each rewrite is a second full answer and adds 7–10 s.
   - Coding turns 2, 173, and 239 scored `contradicted` at 0.45–0.49, below
     the 0.7 flag, so the review had no effect there.
2. **History and cache.** `sql/history.sql` keeps only the user message and
   the final answer of a completed turn. Later turns must re-read `_log`. In
   turn 239, 30 of 61 calls had only 2,770 cached tokens (the instructions)
   or 0. Uncached input was 521 k of 1.03 M tokens. Hypothesis, not
   verified: replayed reasoning items or the provider break the cached
   prefix.
3. **Tool grammar and caps.** `host('reads')` returns a text table capped by
   `max_chars` (8,000). The agent made 123 reads in turn 239 to get its own
   failed command back from `_log` as hex, and 26 reads in turn 523 for the
   pasted CSV. Grammar errors such as "use a list of up to eight file or
   artifact reads" also cost calls.
4. **Pasted data.** A pasted 17.8 kB CSV stays in `_log`. It never becomes
   an `_inputs` table, so the `spreadsheets` skill pointed at an empty
   table.
5. **Routing.** Turn 515 (207 CSV rows plus analysis) routed to `low`
   effort at 0.83. The model then typed 55 daily totals into a Python
   literal. All 55 were correct, but no code parsed the data.
6. **Learning trigger.** `sql/repeated.sql` promotes only `_team_drafts`
   queries that match a regex for `SELECT agg(col) FROM t WHERE col op
   NUMBER`. Food logging uses inserts and string dates, so it never
   qualifies. The model never called `specialize`.
7. **Helper cost.** Two read-only `ohya-cloud` review helpers used 557,363
   tokens. One used 427 k input tokens in 41 calls.

### What works

- The journal recovered the `zping` work across sessions. The claimed edits
  exist on disk, and the logged test and Clippy runs passed.
- `_undo` holds inverse SQL for every insert and update.
- `walnut_memory` facts reach later turns as context.
- The terminal token footer matches `_usage` exactly.

## Principle

Apply the Bitter Lesson: give the model general capabilities and let compute
and data do the work. Treat two kinds of code differently:

- **Infrastructure** gives the model abilities: the SQLite journal, undo,
  branches, the WASM sandbox, and runtime checks on irreversible effects.
  Keep it and make it stronger.
- **Judgment logic** encodes human guesses about what the model should do:
  keyword checks, fixed review questions, thresholds, regex learning
  triggers, effort routing, and tool grammar rules. Delete it unless an
  evaluation shows that it pays for itself.

## Recommendations

1. **Gate on reversibility, not on keywords.** Every workspace write can be
   undone or run on a branch. Allow all workspace writes, including
   `UPDATE`, `DELETE`, and `DROP`. Keep permission prompts only for
   irreversible effects: network calls, the outbox, and local files. This
   removes `is_destructive_sql`, the false positive, and the restart dead
   end.
2. **Give one general tool.** Replace the `exec` languages, `request()`
   descriptors, `host()`, and the list rules with plain Python that has a
   real `sqlite3` connection, `/workspace` files, and a shell. Remove the
   output caps for reads into Python. Save a pasted table as a file in
   `/workspace`.
3. **Keep full context and let the model compact.** Keep earlier tool
   results in an append-only history so the cached prefix stays valid. Let
   the model call `compact` when the context fills (`context_mode` 2
   already supports this). Measure the cache hit rate before and after.
4. **Verify by computation.** Replace the classifier reviewer with checks
   that execute: re-run the query, run the tests, recompute the totals.
   Where a model judgment is still necessary, give it the full transcript
   and spend compute on independent samples and a vote. Remove the fixed
   questions and thresholds.
5. **Learn by search over the journal.** Add a background job that:
   1. Finds recurring tasks in `_log`.
   2. Asks the model to write a skill as a program.
   3. Replays the program on previous inputs and on new inputs with the
      existing replay machinery.
   4. Promotes the program only when it matches on correctness, latency,
      and tokens.

   This replaces the regex in `sql/repeated.sql`. Food logging is a test
   case: after a few days it should become a `log_meal` program.
6. **Use one fork primitive for helpers.** A helper inherits the parent's
   grants or fewer, never more. Merge `spawn` and `delegate`. This removes
   the bug where a helper can write but cannot read.
7. **Let the main model choose effort and skills.** Remove the Luna router.
   It routed the CSV turn to `low` effort. Keep it only if the evaluation
   shows a saving without a loss of quality.

## How to decide what to delete

Build the evaluation set from the user's own `_log`: real tasks with
outcomes that you can check.

1. Score the current build on quality, latency, input tokens, and uncached
   tokens.
2. Remove one piece of judgment logic.
3. Score the build again.
4. Keep the deletion if quality holds, even if cost rises a little. Model
   cost falls over time.
5. Track the lines of code removed as a progress metric.

## Order of work

1. Reversibility gating, and merge `spawn` into `delegate`. These are
   small changes that fix both bugs. Add a smoke case for each: an insert
   with "drops" in the data, and a spawned helper that reads a local file.
2. Full Python access to SQLite, and pastes saved as files.
3. Append-only context with compaction by the model. Measure the cache hit
   rate.
4. Replace the reviewer with re-execution and voting.
5. The background learning job. This step delivers "turn inference into
   computation".

Steps 1–3 mostly delete code. Step 5 is the only large new feature, and it
learns from the accumulated data through search, not from fixed rules.

## Update of 2026-12-19

Both bugs are fixed with small changes. `is_destructive_sql` is replaced
by the SQLite authorizer (`sandbox::destructive` in `src/sandbox.rs`).
`spawn` gives local reads to its helper when the call sets `local: True`.
Each fix has a smoke case. See
[the bug fixes](2026-12-19-review-bug-fixes.md). The fix of `spawn` keeps
the old default: a call without `local` gives no grant.

Step 1 of the order of work still has two parts: reversibility gating and
the merge of `spawn` into `delegate`.

## Out of scope

Terminal layout and paste display were set aside. Examples: the stacked
tables below 66 columns, long answers, and the echo of a 207-line paste.
They do not affect the runtime mechanics.

## Open questions

- Does any part of Walnut depend on `UPDATE` being treated as destructive?
- What breaks the prompt cache in turn 239: replayed reasoning items or the
  provider?
- What does the Luna router save in tokens and latency compared with
  routing by the main model?
- How many repeated tasks does the background learning job find in this
  journal, and how many of its programs pass replay?
