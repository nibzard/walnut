# Context, history, and caching

Research of 2026-12-17. It started with the series
[Advent of Harnesses](https://www.thetypicalset.com/tags/advent-of-harnesses).

## Keep recorded results until a compaction

An earlier query cut old results from the history. A replay of 64 recorded
model calls showed 25 changes to earlier items, and these calls used 250,697
input tokens that the cache could not serve. The current query changes no
earlier item. The largest history grew from 156,270 to 236,693 characters.

The provider does not cache the `instructions` field. Walnut sends that
text as the first message. This cut the cost of 36 trials by 30%.

The time of the request is in the second message. The first request of a
turn thus shares only the instructions with the turn before it.

## `context_mode` showed no gain

The goal was 10% less cost without a lost fact. Medians of three runs, with
a threshold of 2,100 tokens to force a summary:

| Mode | Cost in US dollars | Seconds | Summaries |
| --- | ---: | ---: | ---: |
| 0: automatic | 0.051 | 21.7 | 2 |
| 1: add result IDs to a summary | 0.057 | 22.3 | 3 |
| 2: the model can also ask for a summary | 0.055 | 24.4 | 3 |

All nine answers were correct. The model never asked for a summary. The
author of the series saw 12 such requests in 59 tasks, and no use of a pin
or a restore. The default stays `0`.

## Open questions

- Do larger histories cause earlier compactions that cost more than the
  cache saves?
- Is `context_mode` worth its code? It has no measured use.
