# Give Walnut's Python programs access to complete inputs

Reviewed on 2026-12-18. Revised on 2026-12-19 against `9a33f49`.

In turn 239, Walnut made 123 database reads to recover one failed command.
The command was already in the journal. Python retrieved it as hexadecimal
text in pieces of 225 characters.

**Start by separating the data Python can process from the text the model
sees.** Keep the existing CPython runtime in WebAssembly (Wasm). Add typed,
parameterized reads through Rust. Then make pasted files available through
`/workspace`. Measure each change separately.

The [workspace review](2026-12-18-walnut-db-review.md) covers six sessions
from December 17 and 18. It shows where Walnut repeated work. It cannot
tell us how often other workspaces encounter the same problems.

## What to keep

The journal helped Walnut resume the `zping` work across sessions. The
reviewer could check the edits on disk and inspect the logged test results.
Memory supplied facts from earlier turns. The workspace recorded inverse
statements for the diary changes.

Two defects from the review now have [fixes and smoke cases](2026-12-19-review-bug-fixes.md).

- The SQLite authorizer now checks Python writes. An insert containing
  "2 drops agave" no longer needs permission to drop a table.
- A direct `spawn` can request local reads with `local: true`. Omitting
  `local` grants no file access. A helper cannot pass the grant to a child.

Keep the current permission rules. The [sandbox](../src/sandbox.rs)
reports some schema changes as impossible to undo. A branch can isolate
a trial, but it cannot restore a table dropped in the live workspace.
Neither fix requires merging `spawn` and `delegate`.

## First change — return typed rows to Python

Today, [the Python interface](../src/wasm/cpython.rs) returns text from
both `walnut.reads()` and `host("reads", ...)`. The [Rust host](../src/wasm/runtime.rs)
defaults to 50 rows and 8,000 characters for this path. Those limits help
keep model responses short. They also force Python to reconstruct data
before it can use it.

Add a read-only function to the existing `walnut` module. This proposed
example checks a saved command against a known copy without printing
either command. The example uses a test table.

```python
import walnut

rows = walnut.query(
    "SELECT command FROM saved_commands WHERE turn = ?",
    [239],
)
with open("/workspace/expected.txt", "rb") as source:
    expected = source.read()
print(len(rows) == 1 and rows[0]["command"].encode("utf-8") == expected)
```

- Rust binds the parameters and checks one read-only statement under the
  existing policy. Keep the SQLite connection and transactions in Rust.
- Return named fields. Preserve integers, real numbers, text, bytes, and
  null values. Raise an error on denial or failure.
- Keep time and memory limits. If the result exceeds the computation
  budget, fail explicitly. A partial result can produce a plausible but
  incorrect total.
- Keep the display limits and existing text functions. Record the read
  for replay. Measure journal growth as well as model input.

This proposal needs no new dependency. The current Python build lacks
`_sqlite3`. The existing host can execute the query. The new work is to
bind values and transfer typed results across the Wasm boundary. Leave
writes, shell access, and the other tools unchanged.

**First test.** Recover the complete command from turn 239 in one Python
query. Compare the bytes with the original. Add smoke cases for more than
50 rows, a value longer than 8,000 characters, quoted parameters, nulls,
binary data, denied reads, attempted writes, and budget exhaustion.

## Second change — make pasted data available as a file

In turn 515, the model copied 55 daily totals into Python by hand.
All 55 matched the 207 rows of comma-separated values (CSV). The
calculation still depended on the model transcribing the input correctly.
In turn 523, Walnut made 26 reads to recover the CSV from the journal.

Reuse the [file import path](../src/artifact.rs) for a paste with clear
file boundaries. Preserve the original input in the journal. Give Python
a unique path under `/workspace` and make that path available on later
turns. Leave ordinary chat text alone.

Python can already use the standard library once the file exists.

```python
import csv

with open("/workspace/meals.csv", newline="") as source:
    print(sum(1 for row in csv.DictReader(source)))
```

**First test.** Parse all 207 rows and reproduce the 55 daily totals.
Change one input amount and check that only the expected total changes.
Repeat in a new session without reading the paste back in chunks.

## How to measure the changes

1. Recreate the tasks in [isolated workspaces](../benchmark/README.md).
   Use synthetic fixtures for private data. Record expected results
   independently of the model's answers.
2. Run the current build first. Keep the starting data, model, and grants
   fixed. Repeat each task to measure variation.
3. Change one feature at a time. Compare results and committed effects
   before comparing elapsed time, host calls, total and uncached input
   tokens, output tokens, and journal size. Include helper calls.
4. Reject changes that lose data, bypass permissions, or report failed
   work as complete. Report the cost and quality differences for each task.

## What to test next

### Learn one recurring task

The workspace contained only the 32 seed skills. No skill ran or became
specialized. The [reuse query](../sql/repeated.sql) looks for repeated
team drafts. The diary workflow includes inserts and corrections.

Start with an editable `log_meal` procedure. Use earlier entries to design
it and reserve later entries for testing. Run it on isolated copies.
Compare the rows it adds or changes, including a correction and a retry.
Check that a retry creates no duplicate. Measure how often Walnut can use
the procedure and when it must ask the model for help.

This tests the [project goal](../knowledge/projects/walnut/intent.md) of
turning recurring work into computation before we build a background job
to search every journal.

### Verify claims against committed results

The reviewer caught a failed `UPDATE` in turn 497. In turn 483, it removed
a correct calculation that depended on earlier facts. Each rewrite took
another 7–10 seconds.

Use both turns as tests. Check a claimed write against its journal result
and the stored rows. Recompute a numerical claim from its source values.
Give the reviewer relevant earlier evidence for claims that still require
judgment. Measure missed failures and unnecessary rewrites separately.

### Test history and routing independently

In turn 239, 30 of 61 calls reused at most 2,770 cached tokens. Compare
the [current history](../sql/history.sql) with retained tool results and
model-directed compaction. Inspect the first difference between successive
requests. A higher cache hit rate can still leave more uncached tokens
if the prompt grows.

Luna selected low effort for turn 515. All 55 totals were correct.
Repeat the task with the same data access and vary only the routing
decision. Include the cost of choosing the route.

## Open questions

- How large can a typed result be before Python needs to read it in batches?
- How can the terminal distinguish a file paste from a message that mixes
  instructions and data?
- What caused the cache misses in turn 239?
- How often does a verified diary procedure work on unseen entries?
