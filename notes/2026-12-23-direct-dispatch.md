# Direct dispatch of verified skills

Date: 2026-12-23. Status: built, and off by default since 2026-12-24. Base
commit: `8d42b35`. Sources: the [premise benchmark](../benchmark/premise.py),
[`src/runtime.rs`](../src/runtime.rs), [`src/decisions.rs`](../src/decisions.rs),
[`src/replay.rs`](../src/replay.rs), and [`sql/history.sql`](../sql/history.sql).

## Problem

A verified skill still costs two calls of the main model. One call chooses
the skill, and one call copies the result. The baseline is `avoided` 0%
and `coded` 68.2%.

## Goal

Answer a request with a verified skill and no call of the main model. If
any check is not certain, run the normal turn. A missed match costs
tokens. A wrong match gives a wrong answer, so each check fails closed.

## Flow

```text
request → eligible skills → Luna: which one? → Luna: exact fit and arguments?
        → runtime checks → run → runtime checks → finish
any failure → Route → Respond, as today
```

A new step, `Next::Dispatch`, runs once, before `Next::Route`.

### 1. Eligible skills (runtime, no network)

- The skill is in the `matching skills` list of the turn.
- It is a current verified proposal, or a learned filter that is not
  retired. Its schema digest or table definition matches now.
- It makes no Model Context Protocol (MCP) call.
- All its verified cases have one input shape, for example
  `[text, integer]`. This shape gives the argument types.
- The turn has no attachment, no pasted file, and no team mail. The
  session is not a delegated task.

Exact repeated queries (`…-query-…`) are eligible too. The table
`_query_checks` stores the schema digest at which a query last ran after
a choice of the main model. A changed schema makes the query ineligible
until the main model runs it again.

The runtime first compares the values in the request with the input shape
of each eligible skill. If no skill fits, there is no Luna call. Scheduled
sessions are not eligible.

### 2. Two Luna calls

**Match.** One `choice` question lists the eligible skills and `none`.
Each choice shows up to three earlier requests and the code. Luna sees
only the text of the new request. It does not see earlier turns.

**Fit.** A second call sees one skill: its description, its code, and its
verified inputs. It has these questions:

| Question | Type | Pass |
| --- | --- | --- |
| Which skill? (Match) | choice | ≥ 0.95 |
| Does the request need a different measure, counted item, grouping, or order? | predicate | ≤ 0.5 |
| Does the request state a condition that the code does not implement exactly? | predicate | ≤ 0.5 |
| Does the code apply a rule that the request does not state? | predicate | ≤ 0.5 |
| Does the request need earlier messages, or ask for a second result or an action? | predicate | ≤ 0.5 |
| Which value from the request fills argument N? | choice, one for each argument | ≥ 0.5 |

The [live test](#live-test) set these limits. The text of the questions
is in [`sql/direct-fit.json`](../sql/direct-fit.json).

Luna returns only a probability, a choice, or a score. It cannot return
free text. The runtime therefore lists the literal values in the request,
and Luna chooses one of them or `none`. Luna cannot invent a value.

### 3. Runtime checks on the arguments

These checks can only reject a match. They never create one.

- Each argument has the type from the verified cases.
- Each number in the request fills exactly one argument. An unused
  number rejects the match.
- A text argument is equal to a value from an earlier successful run of
  that skill. A new value, such as `West` for `west`, goes to the main
  model. Otherwise a filter can return 0 and look correct.
- Units, relative dates, and written numbers have no literal value, so
  they go to the main model.

### 4. Run and finish

The runtime runs a verified proposal through `tools::program` and
`replay::execute`. It runs a learned read through `replay::query`, with
the same replay policy. That policy rejects a cut result. Dispatch
finishes only if the result has no error and is not empty or null.

The skill runs before the journal records an answer. This is safe because
only read programs are eligible. The rows `direct`, `result`, and `end`
then commit in one transaction.

## Invariants

- **Permissions.** Only read programs are eligible. The sandbox policy of
  each path stays the same. Dispatch grants nothing.
- **Schema.** The digest check runs at selection and again at execution,
  in the read transaction.
- **Journal.** A new row kind, `direct`, holds the state, the skill, the
  input, and the reason. For an answer it also holds the same `exec` item
  that a model reply holds. `_skill_runs`, `_bindings`, and
  `_skill_inputs` are written as today.
- **Usage.** Each Luna call has its `_usage` row. Before this change, a
  Luna reply with a missing answer lost its usage. That is corrected.
  `_skill_runs.usage_id` is null for a direct run.
- **Recovery.** The answers of Luna are in `_decisions`. If the process
  stops during the run of the skill, the resumed turn uses the main model.
- **Escalation after a run.** The output stays in the `direct` row. There
  is no `result` row, so the provider and the review never see it.

The queries that read `kind='model'` to find calls need the new kind:
`sql/show.sql`, `walnut log`, `walnut wasm replay`, and the view
`_executions`. The schema version is now 27.

## Rollout

`walnut config direct` has three values:

- `0`: off.
- `1`: shadow. Walnut runs all checks and the skill, records the output,
  and still asks the main model. The [manual](../docs/manual.md#answer-with-a-verified-skill-directly) has a query
  that compares the two. A turn in which the model used the same skill is
  not evidence.
- `2`: on.

Off is the default since 2026-12-24. Shadow costs up to two Luna calls
for each eligible request and saves nothing. Use it to measure precision
on real requests before you select `2`.

## What the benchmark can prove

**The metric needs a second field.** `avoided` counts turns with zero
calls of any model. A Luna call is a model call. With this design, most
direct answers do not change `avoided`. I propose to keep `avoided` as it
is, and to add `direct`: repeats with no call of the main model.

| Field | Before | Now | Reason for the limit |
| --- | --- | --- | --- |
| `direct` | 0% | 60.0% | In 12 repeats the skill is verified during the turn. Two more repeats follow the schema change |
| `avoided` | 0% | 5.3% | Only `regions` repeats its text, and `_decisions` then has the answer |
| `coded` | 68.2% | 68.2% | |
| `wrong` | 0 | 0 | |

The values use `direct` set to `2` and a scripted Luna that is always
correct. The 90% target for `avoided` needs another way to skip Luna.

**Scripted Luna replies cannot measure precision.** They test the runtime
only.

| Test | Proves |
| --- | --- |
| Smoke cases | Each check escalates: low confidence, `none`, a missing answer, a refusal, an unused number, a wrong type, a new text value, a stale schema, an empty result, a cut result |
| Smoke case with a kill | A resumed turn repeats no effect |
| Premise suite, scripted Luna | `direct` rises, `wrong` stays 0, `coded` does not fall |
| Live test with real Luna | False matches on lookalikes |

Zero errors in 20 lookalikes only shows an error rate below about 14%, at
95% confidence.

## Live test

[`benchmark/lookalikes.py`](../benchmark/lookalikes.py) sent synthetic
requests to `gpt-6-luna` on 2026-12-23. It covers 280 lookalikes with 99
wordings, 56 reworded requests, and 56 repeats with new values.

| Setting | Wrong answers, 279 lookalikes | Correct direct answers, 110 requests |
| --- | ---: | ---: |
| A Luna that accepts everything | 279 | 110 |
| First limits: match 0.95, doubt 0.05, argument 0.95 | 0 | 0 |
| Match 0.90, doubt 0.5, argument 0.5 | 2 | 38 |
| **Match 0.95, doubt 0.5, argument 0.5** | **0** | **28** |

- The runtime checks alone do not protect the answer. They reject a
  request only if its values do not fit.
- Both Luna calls are necessary. With the match limit of 0.95 alone, 16
  wrong answers pass.
- Half of the wordings chose the limits, and the other half tested them.
  The limits with the most correct answers and no error on the first half
  gave one or two errors on the second half. The final limits gave no
  error on both halves. They were selected after both halves were seen.
- Zero errors in 279 requests shows a rate below about 1.1% only if the
  requests are independent. They share 99 wordings, so about 3% is the
  safer bound. This does not show the target of less than 1%.
- The final limits were applied to recorded probabilities. No second live
  run confirms them. One suite with one table is not real use.
- The runs used about 1.16 million input tokens. At the
  [reported price](https://www.eesel.ai/blog/gpt-6-luna-pricing) of $0.10
  for one million, the cost is about $0.12.

### Second live test, with the limits fixed first

Commit `f765fc2` holds the wordings. It came before the run, and the
limits did not change. Each wording is different and runs once.

| Requests | Reached Luna | Direct answers | Wrong |
| --- | ---: | ---: | ---: |
| Lookalikes | 300 | 2 | 2 |
| Reworded | 47 | 3 | 0 |
| Repeated, new values | 18 | 7 | 0 |

**The test failed.** The two wrong answers used a similar skill:

- "Total the large claims of tier 4 customers before day 296." The word
  "large" has no definition. Luna gave 0.99 for the match and 0.06 for a
  condition that the skill does not have.
- "Give the running total of the claims in cents for customer 19." Luna
  gave 0.96 for the match, and at most 0.49 for each doubt.

The error rate is 0.7%, and the 95% upper bound is 2.1%. Of 12 direct
answers in this test, 2 were wrong. The limits had zero errors on the
first set because that set chose them. The first failure has a match of
0.99, so a higher match limit is not a safe correction. The run used 400
calls and 315,140 input tokens, about $0.03.

**Decision:** keep the default at `1`. Do not change it to `2`. Do not
choose limits from this set, because it can then no longer test them.

## Alternatives

- **One Luna call for match and fit.** It is faster, but the question grows
  with each skill, and no second judgment exists. Rejected for precision.
- **A `model` row for the direct call.** It needs fewer query changes, but
  the journal then says that the model replied. Rejected.
- **Text templates or keywords.** They reach zero tokens, but they accept
  a lookalike with one changed word. Rejected as a matcher.

## Next steps

1. Collect shadow rows from real use and compare them with fresh results.
2. Decide if a direct answer must also have the same words as an earlier
   request of the skill, with only the values changed. Both wrong answers
   fail this check. It gives up reworded requests: 3 of the 10 correct
   direct answers. Luna then stays as a second check.
3. Write new lookalikes for the changed design. Run `--luna live`.
4. Change the default to `2` only after zero false matches in the live
   test and in the shadow rows.

## Open questions

- Do the limits hold for other tables, longer skills, and other models?
- Can fewer choices in the match question increase the confidence? The
  confidence decreases when many skills are eligible.
- Can the predicate about earlier messages be more exact? It rejects most
  of the correct requests that do not pass.
- Is raw skill output, for example `[1] total` and `42`, a good answer in
  a chat?
