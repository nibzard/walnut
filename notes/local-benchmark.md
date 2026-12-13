# Local computation and history on 2026-12-13

I ran the [three-turn benchmark](../benchmark/local.py) with the
[release build](../src/benchmark.rs) and 12 seeds. See the
[reproduction steps](../benchmark/README.md#measure-local-computation-and-history-previews).
All 72 trials returned the exact count, total and reference. Each
configuration occupied each position twice. The fixture changed
between seeds. Every group of six used the same fixture.

The table reports medians across the 12 trials per configuration.
Calls count main model requests over the three turns. Bytes measure
the serialized input arrays across those requests. Lookup bytes cover
the final turn alone and are included in total input.

| Computation | History | Calls | Total input bytes | Lookup bytes | Seconds |
|---|---|---:|---:|---:|---:|
| Separate SQL requests | Full | 6 | 29,096 | 6,032 | 0.438 |
| Separate SQL requests | Preview | 7 | 25,225 | 10,675 | 0.448 |
| One Monty script | Full | 5 | 23,398 | 5,990 | 0.446 |
| One Monty script | Preview | 6 | 22,323 | 10,591 | 0.468 |
| One SQL query | Full | 5 | 23,104 | 5,843 | 0.416 |
| One SQL query | Preview | 6 | 21,882 | 10,297 | 0.431 |

With full history, Monty saved one call and 5,698 input bytes versus
two separate requests. A SQL subquery saved the same call and another
294 bytes. Prefer SQL for this aggregation. Monty can combine operations
that require different tools.

The [preview](../sql/history.sql) forced one retrieval in every trial
that used it. With a single query, the median paired difference was
1,222 fewer bytes overall and 4,454 more bytes on the lookup turn.
Retaining full history minimized calls when the user needed the old
detail. Previews minimized total input size.

The broker scripted each decision. Token counts are placeholders.
Timing includes fixture setup and excludes provider latency. A release
build ran concurrently. Treat timing as descriptive only. How often do
live follow-ups need omitted data? Does a change to the cached prefix
offset the smaller input? Compare uncached tokens, model calls, latency
and answer quality on live conversations before claiming savings.

Local run `local-20261213-085959-2ddfaf1f` used binary SHA-256
`8c2ea92d6dcb506fbcf674e662fc48667c152aa362f6210eef4d2f817292c8f2`.
