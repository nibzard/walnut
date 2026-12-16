# Cost of repeated reads

Research date 2026-12-16

The [reuse benchmark](../benchmark/reuse.py) asks for one integer.
The [baseline](implementation.md#L130) used the saved skill nine times.
The [route](../sql/route.sql) offers a skill to the model.
The [executor](../src/tools.rs) checks and records the requested skill.
The model still has to request execution and return the integer.

I compared the nine plan-search records in the local file
`/tmp/plan-reuse.log` with direct queries on disposable databases.
For each run index i from 0 to 2, I used the seven original values and
the added row 300 + i. I timed a fresh Walnut process through receipt of
the result, excluding database creation. Each query used amount > 26 + i.
The sums were 822, 824 and 826. All counts were 6. The maxima were
300, 301 and 302. All nine matched the recorded answers.

| Path | Median elapsed time | Median model tokens |
| --- | ---: | ---: |
| Historical model run with a saved skill | 2,268 ms | 2,337 |
| Direct owner SQL | 3.44 ms | 0 |

The model runs used 21,048 tokens in total. These measurements use
different builds and dates. The shared release binary changed during
the investigation. The timed copy had SHA-256
`1e066e28dad82db5ff28e2975ed6ea01e08a0caf396169fd4e00fa76ab81e1fe`.
Owner SQL skips language interpretation, sandbox checks and skill
journaling. This measures the cost of a known calculation only.

Open question: Can an explicit skill name and integer use the existing
sandbox and journal without a model call? Compare both paths on the
same build. Check changed data, stale schemas and denied writes.
