# Roadmap audit demo

On 2026-12-12, a local read-only review of the completed session journal
and [usage ledger](../walnut/db.py) found 32 calls and 351,604 tokens,
including 288,708 cached input tokens. The parent used 338,227 tokens.
The last call added 31,076 tokens after the draft measured usage.

Two specialists ran in parallel. The verifier reviewed selected evidence.
The parent created a workspace table to share evidence, collected file
excerpts and queried its own usage. Luna flagged continuation and conflict.
The [local action guard](../walnut/agent.py) already checks approval by
call ID. A new call ID for the same action needs separate investigation.
The [importer](../walnut/workspace.py) takes headings from the first row
and requests cached Excel values.

## Open questions

Compare solo and delegated audits on the same repository snapshot.
Score verified findings, missed issues, elapsed time and uncached tokens.
Does providing read-only evidence to workers reduce parent effort?
Does the verifier catch errors that a solo audit misses?

## Benchmark implementation on 2026-12-12

The [runner](../benchmark/run.py) alternates paired modes on one hashed
allowlist. The first isolation attempt using unprivileged user namespaces
failed on this machine. The [worker](../benchmark/worker.py) used
[Landlock and seccomp](../benchmark/isolation.py) instead. A file read
outside the snapshot, a source write and socket creation failed as
expected. Two offline pairs completed in alternating order. A one-call
limit invalidated both arms. A loopback model stub checked the live
broker path, including output files and credential separation.

The offline replies check mechanics only. The effect on quality, time
and token consumption with a real provider remains open. Use the
[scoring procedure](../benchmark/README.md) with a reviewed snapshot.

## One live pair on 2026-12-12

The [runner](../benchmark/run.py) completed solo in 70.541 seconds
with 21 calls and 196,268 tokens. The team hit the 100-request broker
limit after 223.913 seconds. All three specialists and the verifier
finished. The parent returned no final report. The last observed ledger
had 99 calls and 1,630,659 tokens. These are lower bounds. The broker
counts requests while SQLite records returned usage. The failed trial
JSON omitted usage. Can the runner retain partial usage and reserve
capacity for a final answer? One pair cannot establish a quality trend.

## Cache and coordination review on 2026-12-12

All source hashes in the live manifest matched the checkout during review.
The [broker](../benchmark/run.py) assigns one nonce per arm and keeps each
session key stable. Divide cached input by total input across recorded
calls. This is a token share, not the percentage of requests with hits.

| Run | Calls | Cached input | Uncached input | Output | Cached input share |
| --- | ---: | ---: | ---: | ---: | ---: |
| Interactive demo | 32 | 288708 | 54447 | 8449 | 84.13% |
| Solo | 21 | 152742 | 39231 | 4295 | 79.56% |
| Team partial ledger | 99 | 1348906 | 250398 | 31355 | 84.34% |

The demo specialists received curated rows, one read and a short answer
target. The [benchmark](../benchmark/worker.py) requires a source operation
by each specialist and verifier. A search with no hits qualifies. A dependent
assignment suffices for the verifier check. The team's failed trial lost
its source trace, so the amount of repeated reading is unknown.

The [agent](../walnut/agent.py) injects mail at turn start. Assignment
discovery filters on owner. The [worker](../walnut/team.py) provides
dependency results, with no sibling assignment list. How much does a brief
shared assignment list help? Compare the same task and snapshot in solo,
free delegation and forced independent inspection modes. Preserve
per-call usage and source fingerprints on failure.
