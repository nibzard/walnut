# Advent of Harnesses and Walnut

Research date 2026-12-17. The [series index](https://www.thetypicalset.com/tags/advent-of-harnesses) lists four posts.

## Verified findings

- [Prompt construction](https://www.thetypicalset.com/blog/git-nix-bazel-for-prompts). The [replay](history-replay.md) found zero changes to earlier history items across 64 calls with the revised query. The [smoke case](../smoke/cases/stable-history/expect.sql) checks one result. [Model input](../src/model.rs) also includes instructions and a trailing clock. The [request query](../sql/respond.sql) can insert workspace context. Compare successive captured requests within a turn through the last history item. Exclude the previous trailing clock. Check model and tools separately. Report the first changed item and distinguish expected changes such as compaction and permission updates. Measure actual cache use separately.
- [Context management](https://www.thetypicalset.com/blog/context-as-virtual-memory). [History](../sql/history.sql) points back to the journal. The [mid-turn test](../smoke/cases/compact-mid-turn/case.json) continues writing after a summary. Add a case where the summary omits a value returned by a write. Retrieve it by journal ID and verify the write occurred once. Use a live benchmark to test whether the model chooses retrieval. The author observed 12 model-initiated compactions across 59 tasks and no pin or restore calls.
- [Verbosity](https://www.thetypicalset.com/blog/verbosity-is-about-trust). [Chat history](../src/chat.rs) shows questions and turn IDs. A useful extension would let users expand a turn into actions, errors and evidence with sensitive fields omitted.
- [One tool](https://www.thetypicalset.com/blog/one-tool-everything-is-a-file). The author identifies filtered journal queries as awkward in a directory tree. Keep [SQLite and editable skills](../knowledge/projects/walnut/intent.md) for this job.

## Open questions

How often does the request change before the clock within a turn? Does an index of result IDs in a summary reduce repeated reads enough to cover its token cost?

## Existing coverage checked on 2026-12-17

[The prefix benchmark](../benchmark/prefix.py) already compares captured
inputs through the item before the clock. It checks tools, cache keys
and compaction separately. Run it before adding cases. Focus new work
on recovery of omitted evidence and the cost of longer histories.

## Implementation and measurements on 2026-12-17

The goal was to reduce median cost by at least 10% without losing a
fact or repeating a write. Keep automatic compaction as the default
unless a candidate meets both conditions.

The [expanded benchmark](../benchmark/prefix.py) reproduced a missing
workspace snapshot at input item 3 when mail arrived during compaction.
[Request assembly](../src/model.rs) now keeps the assembled prefix and
removes pending messages from the end. The [mail case](../smoke/cases/compact-prefix-mail/expect.txt)
shows the snapshot on all three requests and the message only on the
third. All 67 prefix checks passed. The previous 54 checks also passed
before this change.

[Context inspection](../sql/context-index.sql) estimates the size of
active outputs. [Recovery](../sql/recover-result.sql) reads a bounded
excerpt from the same session. The [restart case](../smoke/cases/recover-restart/expect.txt)
retrieved an omitted code after interruption with exactly one receipt.
The [session case](../smoke/cases/context-index/expect.txt) returned no
rows in a second session. Raw journal access remains workspace-wide.
[Turn reports](../sql/show.sql) omit tool arguments and output text.

The [live test](../benchmark/context.py) rotated the order of the three
modes over three rounds. Each run used a new database, a random receipt,
6,400 padding characters and a ledger with 73 to 75 rows. The threshold
was 2,100 tokens to exercise compaction in a short task. Luna routing and
review were disabled for these nine runs. The table shows medians by
column. Estimated costs use [local benchmark rates](../benchmark/agents.py).
They include summaries and do not establish billed cost.

| Mode | Estimated US dollars | Seconds | Input | Cached | Uncached | Output | Summaries |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 Automatic | 0.051056 | 21.72 | 26,314 | 6,203 | 17,252 | 702 | 2 |
| 1 Add result IDs | 0.056599 | 22.29 | 28,462 | 9,719 | 18,743 | 877 | 3 |
| 2 Also allow requests | 0.055488 | 24.36 | 26,557 | 8,010 | 18,547 | 832 | 3 |

All nine answers matched the database. Each run wrote one receipt.
No normalized read command repeated. The model never requested compaction.
The [scripted case](../smoke/cases/compact-request/expect.txt) checks
the request and the once-per-turn limit. The live comparison measures
the cost of offering the option. Its effect when used remains unknown.
The sample is small and the threshold is deliberately low. Repeat on
long work at normal thresholds before changing the default.

The pilot used the working tree based on ef097c4. Builds changed during
the pilot as reporting, skill discovery and mail handling were refined.
The task includes the term recover and has no mail. The final build
used for the routed check had SHA-256
`45d1afc72e2649be9b5f04a453717b0fa4192c7a5c4b064ce926eb86a3cbed29`.

One additional round with Luna routing and draft review enabled gave
correct answers and one write in each mode. Estimated costs in mode
order were 0.046570, 0.074305 and 0.049226 US dollars. Neither option
met the target. This round checks integration with Luna and cannot
establish a performance difference on its own.
