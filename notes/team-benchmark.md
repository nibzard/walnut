# Solo and team expense analysis

Measured on 2026-12-12 with [Walnut](../walnut/agent.py), the
[team runtime](../walnut/team.py), and the [sample expenses](../examples/expenses.csv).

## Method

Use two new local databases with the default models and settings.
Import `examples/expenses.csv` in each. The resulting table is `input_1_1`.
Run one prompt in each database. Sum tokens across all sessions in
`_usage`. Measure wall time from the first to the last parent journal row.
Check the totals with an independent query.

```sql
SELECT count(*), round(sum(c7), 2) FROM input_1_1;
```

Solo prompt

> Work alone without delegation. Count rows in input_1_1 and sum column c7 in that table. Verify both findings and give the count and total.

Team prompt

> Use the delegate operation once with two independent subagents. One must count rows of input_1_1 and the other must sum column c7 in that table. Include a verifier with verify=true. Give the count and total.

## Findings

| Run | Result | Seconds | Main calls | Luna calls | Input tokens | Output tokens |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Solo | 47 and €10,195.15 | 8.34 | 4 | 2 | 5,423 | 466 |
| Parent, two workers and verifier | 47 and €10,195.15 | 16.40 | 11 | 6 | 13,118 | 583 |

The two worker sessions overlapped for 2.85 seconds. The verifier started
after both finished and independently calculated 1,019,515 cents. The
child budget recorded 7,753 tokens. The parent accounted for the rest.
Luna recommended parallel work for the team prompt and solo work for the
solo prompt. This comparison preceded the separate conflict question.
A later live run with that question used a named checker and a temporary
agent. Both independently calculated 19 × 21 as 399.

In temporary workspaces, two concurrent queue consumers ran six simulated
assignments once each. Other checks covered nested delegation, retries,
cancellation during an active call, subscriber wakeups, shared token limits,
and [peer delivery](../walnut/peers.py). A second synchronization delivered
no duplicates. An unlisted recipient received no task.

## Open questions

Which larger tasks justify the coordination cost? How often does a verifier
catch a real error? How do provider limits affect parallel runs? One small
comparison cannot establish general timing, accuracy, or billing results.
