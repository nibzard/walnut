# Tool output study

Research date 2026-12-12. I compared the current Walnut working tree
with [focused instructions](../benchmark/variants/focused-output.patch)
and the same instructions plus [optional read controls](../benchmark/variants/read-controls.patch).
The [runner](../benchmark/everyday.sh) rotated three versions over
three rounds of five tasks. Each trial used a fresh database and the
same source snapshot. The continuation task had one setup turn.
The [query](../benchmark/everyday.sql) excludes that turn and counts
all calls in the scored turn, including Luna and delegates.

I used the [grading criteria](../benchmark/README.md#compare-everyday-tasks)
from the previous evaluation. Each answer needs all requested facts.
The decision uses the total output characters, uncached input tokens,
error rows and median elapsed time across 15 turns per version. Adoption
requires equal or better correctness, at least 30% less output and 15%
less uncached input, with no increase in median latency or tool errors.

I checked the proposed parameters against the existing local permission
gate. Denied reads, hidden paths and symlinks remained blocked. A range
containing multibyte text, quotes and escapes survived repeated reads
under a 70-character cap. Other checks covered invalid ranges and limits,
distinct paths and match counts. The benchmark patches reproduced the
candidate source files byte for byte.

## Results

All 45 answers contained the requested facts. I checked the final
answers manually and matched call counts and total tokens against the
journal for every scored turn. Some optional line references were off
by one. See the [trial measurements](../benchmark/variants/tool-output.csv).

| Version | Output characters | Uncached input | Calls | Median seconds | Error rows |
| --- | ---: | ---: | ---: | ---: | ---: |
| Current | 82,834 | 101,772 | 95 | 8.460 | 3 |
| Instructions | 75,750 | 98,939 | 94 | 7.719 | 3 |
| Instructions and controls | 61,249 | 98,703 | 96 | 6.824 | 4 |

Keep the current defaults. The controls cut output by 26.1% and uncached
input by 3.0%. The median dropped by 19.3%, but summed time changed from
126.19 to 125.16 seconds. The extra error row came from the expense
task in aggregate. The counts do not establish that the controls
caused the error.

In the 15 trials with controls, Walnut requested line ranges in seven,
match limits in six and paths only in two. It never specified max_chars.
All three research trials used ranges and limits. Together they reduced
output from 19,500 to 7,737 characters and uncached input from 16,150 to
13,781 tokens. The multi-file task returned less output but used 29
calls instead of 26 and 35,647 uncached tokens instead of 33,330.
Expenses returned 12,174 characters versus 8,414. Three repetitions
per case cannot establish general savings.

Can one focused batch replace a search followed by a
second request for context without losing source evidence?
