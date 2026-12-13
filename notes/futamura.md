# Specializing repeated reads

Research date 2026-12-13

[Meijer on partial evaluation](https://www.youtube.com/watch?v=JCUUAS0cEDc&t=1381s)
separates fixed inputs from inputs supplied later. For Walnut, a model can
resolve a recurring request into a query once. SQLite can then run that query
on current data. This analogy gives no guarantee that the model chose the
correct query.

## Verified behavior

[Legacy Python](https://github.com/nibzard/walnut/blob/c677280/walnut/insights.py) and [Rust](../src/team.rs) track eligible
queries by text and promote a draft after two qualifying turns.
In an isolated Python check, three completed turns used
`SELECT count(*) FROM invoices WHERE days > N` with 30, 60, then 30.
Only the third turn created a skill. It fixed the threshold at 30.

## Rust implementation

[The learner](../src/replay.rs) recognizes a single integer comparison.
[The pairing query](../sql/examples.sql) requires different values in
different completed turns with the same template and table definition.
The sandbox compares literal and bound reads for both examples and a
third input on the current rows. The shared time budget is at most
200 milliseconds. The learner skips incomplete comparisons.

[Skill execution](../src/tools.rs) saves the input and code together.
[Discovery](../sql/skills.sql) excludes stale filters. Luna can recommend
a candidate. The model still requests execution and writes the answer.

An offline run used claims worth 20, 30, 45, 46, 60 and 61 cents. The
counts above 30 and 60 were four and one. Adding a 100-cent claim before
running the skill with 45 gave four. This excludes the boundary row.
An invalid argument failed. After the owner added a column, the original
skill refused execution. Two reads with new thresholds produced a new
skill. The old record retained the reason for retirement.

## Additional offline checks

The Rust benchmark binary ran with synthetic responses and a disposable
workspace. These checks used the installed SQLite sandbox.

- With `auto_skills=0`, six matching reads produced no filter.
- Two identical reads still produced an exact skill. Two different
  comparison operators did not produce a shared filter.
- A negative integer worked. Missing and malformed values failed.
- A read skill that attempted a delete failed. All six rows remained.
- A simulated interrupted call used a saved greater-than query with 45
  and returned three. A new call used the edited less-than query with
  the same input and returned two. This exercised the stored snapshot
  path without killing a live process.
- All six offline benchmark modes completed. All six combinations of
  local calculation and history settings passed one offline run each.

## Review checks

A code review on 2026-12-13 repeated the flow with synthetic replies.

- Deleting the saved `reads` rows of a learned filter left its record
  active. Four later completed turns with new thresholds saved no filter
  and no exact skill.
- A column added and then dropped restored the original table
  definition. The filter stayed retired, and two new thresholds saved no
  replacement.
- A hand-written `reads` skill that uses `:value` in one of two
  statements failed with and without the integer.
- A trigger on `skills` planted by a model call ran when the learner
  saved a filter. The runtime writes to `skills` without the authorizer.

## Follow-up checks on 2026-12-13

With synthetic model replies, the [learner](../src/replay.rs)
restored a filter after the table definition matched again. After an
edit, it kept the edited body and saved a replacement under a new name.
The [sandbox](../src/sandbox.rs) returned both counts for a mixed batch
with one integer. It asked for the integer when the call omitted it.
An existing audit trigger ran for an owner insert and stayed idle when
the learner saved the filter.

## Measurement

Compare matched requests in separate workspace copies with learning
enabled and disabled. Check outputs independently and include the cost
of training turns. Use `learning_report` for replay and usage data.
Synthetic replies verify the execution path. They cannot establish
the quality of Luna's choices or token savings.

## General replay on 2026-12-13

The [editable procedure](../sql/seeds.json) asks the model to propose
code and identify changing inputs. The [runtime](../src/replay.rs)
loads the original computations from [completed turns](../sql/schema.sql).
It compares rendered outputs after running both programs on one read-only
copy of current data. This does not reconstruct historical table contents.
The model supplies the association between each result and its input.

A proposal records the latest journal ID. Verification requires an
additional completed turn that started after this ID. All examples
must use distinct turns, source digests and JSON inputs. The checks
require at least two different outputs across the full set. Reuse
runs the saved procedure in a read transaction on current data.
The [sandbox](../src/sandbox.rs) restricts both paths to public data
and excludes skills, the outbox and the journal.

The [longitudinal benchmark](../benchmark/longitudinal.py) compared
the original release (`1e1b5cb0d2fb`) with the revised
release (`26642b00553a`). Each trial used two initial
inputs, a third input, changed rows, 12 reuse opportunities and a schema
change. A separate Python calculation checked each answer. The timings
include process startup. Extra training time counts the two additional
turns to propose and verify. The original filter checks ran during
the initial turns and took 0.06 ms inside the recorded check window.

| Case | Mode | Skill reuses | Calls | Total seconds | Extra training seconds |
| --- | --- | ---: | ---: | ---: | ---: |
| filter | off | 0 | 32 | 1.500 | 0.000 |
| filter | original | 12 | 34 | 0.874 | 0.000 |
| filter | general | 12 | 38 | 1.037 | 0.110 |
| regional | off | 0 | 32 | 0.786 | 0.000 |
| regional | original | 0 | 32 | 0.727 | 0.000 |
| regional | general | 12 | 38 | 0.968 | 0.106 |
| squares | off | 0 | 32 | 1.075 | 0.000 |
| squares | original | 0 | 32 | 1.033 | 0.000 |
| squares | general | 12 | 38 | 1.136 | 0.146 |

The local server assigned 110 synthetic tokens per call. Four extra
calls for general training added 440 synthetic tokens per case. The
scripted plan bypassed Luna and supplied the proposals. These timings
and counts cannot predict live savings. The original learner needed
fewer calls on the single filter, so it remains enabled by default.

The rejection trial withheld a third input. A candidate that fit both
training examples failed on that input and stayed unpublished. Separate
checks rejected writes, journal reads, external requests and a repeated
computation under a different input label. The upgrade retained a custom
`specialize` body and refreshed the unedited default.

## Live proposals on 2026-12-13

Three calls to `gpt-6.2-sol` used the [proposal prompt](../benchmark/longitudinal.py),
the editable procedure and two synthetic examples each. The provider did
not see the later inputs. The runner supplied the language, bindings,
procedure name and description. The model wrote the code. The remaining
calls used scripted replies.

| Procedure | Input tokens | Output tokens | Proposal seconds | Correct reuses |
| --- | ---: | ---: | ---: | ---: |
| Count above a threshold | 401 | 21 | 3.01 | 12/12 |
| Sum by region and minimum amount | 427 | 46 | 2.59 | 12/12 |
| Sum squares above a threshold in Python | 449 | 42 | 1.32 | 12/12 |

All three passed the later comparison, ran against changed data and
rejected the changed schema. The three calls used 1,386 tokens.
The experiment did not measure autonomous choice of examples or when
the cost of learning pays off.

## Learning policy comparison on 2026-12-13

The [longitudinal runner](../benchmark/longitudinal.py) compared the
previous release build with the [shared evaluator](../src/replay.rs).
Both used scripted replies. All nine combinations of workload and mode
kept the same call counts, simulated tokens, request sizes and reuse
counts. Both rejected the proposal that failed on a later example.
The model path used four training calls and 440 simulated tokens per
workload. The automatic filter used 34 total calls versus 38 for the
model path. Single runs gave mixed timings.

Replaying the three saved live proposals locally passed all 36 reuses.
A separate weighted join passed four new inputs after a data change.
An upgraded workspace kept its custom skill. Changing the
[policy](../sql/seeds.json) raised the evidence thresholds and enabled
a new filter expression. An invalid expression left existing skills
usable. SQLite clients could change the schema after the hash check
moved from the shared view to the [lookup query](../sql/program.sql).

## Open questions

Can Luna distinguish a variable threshold from a fixed business rule?
How often does a verified skill get reused before the schema changes?
How often does the five-item shortlist omit a useful procedure?
