# Walnut session review

Reviewed on 2026-12-15. The source was the local default workspace,
opened with SQLite `mode=ro`. The sample covers December 12–15, 2026,
in Coordinated Universal Time. No transcript or file contents are included.

## Method

Count user rows in `_log` by session. Separate the 25 `agent-team-*`
sessions from nine ordinary chats. No other session patterns occurred.
Join parent turns to `_team_budgets.scope` using `turn:<id>`, then join
child turns by budget. Count model and result events across each group.
Elapsed time runs from the user event to the parent's end event and
includes approval delays. Count errors only when the result output starts
with `error:`. A refusal or a recovered error counts too.

| Metric | Ordinary requests | Requests with child tasks |
| --- | ---: | ---: |
| Requests | 58 | 7 |
| End events | 58 | 6 |
| Model calls including children | 202 | 382 |
| Tool results | 134 | 413 |
| Error results | 10 | 25 |
| Requests with an error result | 8 | 5 |

The 584 model usage rows total 7,196,659 input tokens, including
5,936,501 cached tokens, and 135,610 output tokens. Of these rows,
75 lack a turn mapping. Use the journal for call counts per request.
The task mix differs between groups. These counts cannot establish a
benefit or penalty from delegation. The journal cannot measure shell
command frequency or identify all interactions outside this workspace.

## Findings and proposed checks

- Turn 133 is the only open turn under the [runtime query](../src/runtime.rs).
  Its last event is waiting. Three tasks failed and one was cancelled.
  The [team budget](../src/team.rs) records 32,992 tokens against 20,000.
  The other 22 tasks finished. Check interruption and budget exhaustion
  separately. Show the terminal task states and permit a parent summary
  without launching more children. The cause of the missing end is unknown.
- Turn 1614 took 402.7 seconds. The team returned at 152.3 seconds.
  Two drafts took 107.3 and 85.0 seconds around a
  [conflict review](../src/decisions.rs). Word sequence similarity was
  0.911 using Python SequenceMatcher with autojunk disabled. This does
  not assess correctness. Compare resolving disagreements before writing
  the report with targeted edits after review. Check facts independently.
- That review had six rejected argument names and one unknown tool.
  [Argument validation](../src/tools.rs) still reports an unexpected key
  without listing valid keys. Return the accepted arguments from the same
  validation rule. Measure retries on unseen tasks.
- Turns 1983 and 2003 show a missing export destination and recovery.
  [Export](../src/artifact.rs) now prints usage. Offer the exact retrieval
  command with the saved artifact. Keep host writes explicit.
- Turns 309–348 and 2097–2106 show confusion about chat history, saved
  memory and deletion grants. Show the affected scope and the smallest
  required permission. Turn 781 reviewed a prior report and turn 798
  specified Walnut itself. Check scope when several targets are plausible.
- Both [skill runs](../src/tools.rs) succeeded with the same inventory
  skill. No proposals or specializations were present. Two team drafts
  had no promotion. Look for repeatable evidence collection in code
  reviews. Compare accuracy, latency and tokens on fresh repositories
  before saving a procedure. No scheduled jobs were recorded.

Results on 2026-12-16: the end of a parent after its children has 32
passing checks in `benchmark/team.py` and two live runs. The missing end
of turn 133 is not reproduced. See
[Item 10](implementation.md#item-10-a-restart-between-the-children-and-the-parent).
In 3 of 3 live runs, the second full draft took 34 to 36 seconds, and a
list of replacements took 2.4 to 11.0 seconds. The fact errors stayed at
zero in 21 runs. See
[Item 13](implementation.md#item-13-the-second-full-draft).

## Open questions

Which requests were deliberate product probes? Did an interruption leave
turn 133 open? Would a shorter draft retain the findings that changed
after review? These sessions span several builds and precede the new
attachment interface.
