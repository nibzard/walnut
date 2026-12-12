# Everyday Walnut evaluation

Research date 2026-12-12. I compared the current working tree with a
candidate that changes one local tool instruction in
[Agent._capabilities](../walnut/agent.py). It shows a Lua list of two
literal searches, the eight-request limit, file-only context and how
to read missing evidence. Both versions use the same permission checks,
models and source files. The [runner](../benchmark/everyday.sh) uses
the normal run command. See the [grading criteria](../benchmark/README.md#compare-everyday-tasks)
and [measurement query](../benchmark/everyday.sql).

The comparison uses three rounds per version. I excluded the initial
six repository research answers because the candidate instruction gave
away part of the answer about search limits. I ran the replacement
question on path handling separately. The continuation task measures
the next message in the same session. It does not measure retrieval
across sessions. Each trial starts a fresh process. Times run from the
scored user row to the parent answer and exclude process startup.

I checked the totals independently with the [expense fixture](../examples/expenses.csv).
I checked the source claims against [local paths](../walnut/local.py),
[webhook delivery](../walnut/outbox.py), [team limits](../walnut/team.py),
[database defaults](../walnut/db.py) and [spreadsheet imports](../walnut/workspace.py).
A correct answer needs all requested facts. I recorded incorrect optional
line numbers separately. A tool error counts once per affected result
row, even if several searches in one batch fail.

## Results

The table shows median seconds per task and totals for the other
columns over three runs. Each pair lists the original followed by the
revised local instruction. All 30 answers contained the requested facts.
One original review cited incorrect line numbers for the outbox steps.

| Task | Median seconds | Calls | Uncached input | Error rows |
| --- | ---: | ---: | ---: | ---: |
| Research | 7.04 / 5.29 | 18 / 16 | 17,750 / 17,065 | 2 / 1 |
| Expenses | 10.50 / 9.80 | 27 / 26 | 25,082 / 26,628 | 2 / 2 |
| Review | 6.70 / 6.14 | 14 / 15 | 15,573 / 15,438 | 0 / 0 |
| Multiple files | 14.06 / 11.62 | 28 / 23 | 31,186 / 29,667 | 5 / 0 |
| Continuation | 2.48 / 1.50 | 12 / 9 | 7,101 / 4,629 | 0 / 0 |

Across 15 turns per version, summed time fell from 120.945 to 101.590
seconds. Calls fell from 99 to 89, uncached input from 96,692 to 93,427
tokens and tool error rows from nine to three. Total tokens fell from
148,813 to 136,137. Tool output grew from 78,346 to 82,731 characters.
The largest direct improvement came from avoiding invalid directory
searches with context. Keep the specific search example. Three rounds
cannot establish general savings. The continuation improvement could
reflect variation in model behavior.

## Delegation

Luna recommended solo work for all 30 ordinary trials. The parent
worked alone in all of them. I also requested two delegates for the
multi-file prompt. All three answers gave the correct facts. The
delegated median was 16.76 seconds versus 11.62 seconds solo. The
three runs used 80,377 uncached tokens and 64 calls. One run added a
third delegate because the example included verify=true. Luna suggested
solo work for all three explicit requests.

I revised [Luna's routing question](../walnut/decisions.py) and the
[delegation example](../walnut/agent.py) together. The example explains
that verification adds an agent. In three follow-up runs Luna chose
parallel work each time. Each run used exactly two delegates, returned
the correct facts and recorded zero tool errors. These runs took 27.89,
24.10 and 23.39 seconds and used 82,328 uncached tokens across 62 calls.
Keep the change for instruction following. Small lookups remain cheaper
solo in this sample. The five-task results above precede this second
change. The follow-up measures only explicit requests for two delegates.

## Open questions

Does the change preserve routing quality on ambiguous requests? Can
smaller search results reduce input while keeping all citations correct?
Would delegation help tasks with longer independent investigations?
