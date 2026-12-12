# Luna routing and batching

Measured on 2026-12-12. Compare [the baseline](https://github.com/nibzard/walnut/tree/a7a1072)
with the [agent](../walnut/agent.py), [decision adapter](../walnut/decisions.py)
and [context selection](../walnut/recall.py). See also the
[earlier measurements](sqlite-runtime.md).

## Method

Use a fresh temporary database per run, the default models
`gpt-6.2-sol` and `gpt-6-luna`, and one regular session with local reads.
Import [expenses.csv](../examples/expenses.csv). Save the preference
“My preferred airport is Zagreb ZAG.” Add the skill `badge` with section
“Format a project badge” and body “Output the project name in uppercase
surrounded by square brackets.”

Ask these questions in order and compare the answers with the expected facts.

| Request | Expected |
| --- | --- |
| What is 16 + 17? Answer with the number only. | 33 |
| What is my preferred airport code? Answer with its three letters only. | ZAG |
| Use my badge skill for walnut. Return only the badge. | `[WALNUT]` |
| Count all expense rows and total the Amount (EUR) column in the imported spreadsheet. Return just count and amount. | 47 and 10,195.15 EUR |
| Read examples/meeting-notes.txt and examples/travel-policy.md. Give the meeting date and policy title only. | [3 December 2026](../examples/meeting-notes.txt) and [Travel and expense policy](../examples/travel-policy.md) |
| Which airport did I prefer and how many expenses did we count? Answer concisely. | ZAG and 47 |

Time sums the intervals between each user row and its corresponding end
row. Token totals include both models. Fixed low uses `route 0` and
`effort low`. Automatic review stayed enabled in both new modes.

| Run | Correct | Main calls | Luna calls | Seconds | Input | Cached | Output |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 6/6 | 13 | 6 | 15.90 | 18,022 | 1,481 | 311 |
| Interim before Lua list support | 6/6 | 13 | 8 | 17.93 | 24,578 | 4,473 | 570 |
| Routed after batching | 6/6 | 9 | 7 | 12.12 | 13,609 | 0 | 344 |
| Fixed low after batching | 6/6 | 10 | 1 | 10.18 | 10,810 | 0 | 221 |
| Routed after permission changes | 6/6 | 9 | 7 | 12.42 | 13,474 | 0 | 324 |
| Final fixed low | 6/6 | 9 | 0 | 9.13 | 9,219 | 0 | 197 |
| Final routed | 6/6 | 8 | 7 | 10.45 | 12,166 | 0 | 274 |

## Findings

- The final routed pass read both files in one Lua list. The initial
  implementation returned the request descriptions as data. The agent
  then needed a second step to fetch both files.
- In a separate live call, the main model sent two named questions about
  the same sum. Luna returned a support probability and a next action in
  one request. A simulated high-confidence flag triggered one correction.
- A live routing request selected relevant prior chat history. With a
  synthetic usage record of 95,000 tokens, Luna recommended early
  compaction and selected unfinished work for retention. The next answer
  was correct. This did not measure retention on a real long task.
- Short runs showed no cache hits after batching. In a separate conversation
  about numbers 1 through 900, the two follow-ups reused 2,857 of 3,218 and
  2,878 of 3,243 input tokens. Both answers were correct. No comparable
  long baseline was measured.
- A focused run of existing checks covered routing, sandbox limits, leases,
  and interrupted turns. All 20 selected cases passed after correcting a
  substring match and retaining the effort result on a partial response.

## Open questions

Does routing improve answer quality on ambiguous or difficult tasks?
How often does draft review correct an error or cause unnecessary work?
Do the latency and cache results persist over many sessions? These small
runs establish neither a general speedup nor a billing reduction.
