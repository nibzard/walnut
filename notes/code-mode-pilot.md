# Code Mode on six everyday tasks

Research date 2026-12-16. Source snapshot `8d62654`.

I ran the [everyday benchmark](../benchmark/agents.py) with one pair per
task, fresh workspaces and local access. Both paths used the same release
binary with SHA-256
`88c20f4a97364fd1124ee0e7468a79e1cac39a3ef1f012fdb01dc9336829974c`.
I used a saved copy because concurrent builds replaced the shared binary.
The [tool description](../src/model.rs) already suggests batching.
The [local files skill](../sql/seeds.json) already describes Python reads.

I used `--agents walnut --final-answer` and the task order below.
The baseline went first on odd rows. A candidate wrapper passed imports
unchanged and appended two newlines and this text to each user request.

> When several lookups are needed, prefer one Python program that uses host() or read(path) to gather and filter evidence. Return only the facts and source excerpts needed to reason about the answer. Use direct SQL for simple aggregates.

The model chose its tools and wrote each answer. The added text can also
affect routing. This tests guidance on existing tasks. It does not isolate
Python execution or test the [proposed service pagination cases](code-mode.md).
The local run is `benchmark/.runs/agents-20261216-030649-a48475f8`.
The manifest hashes the original prompts before the wrapper adds guidance.

## Results

All 12 answers passed the benchmark fact checks. I also reviewed the
answers and tool choices. Both paths used gpt-6.2-sol and gpt-6-luna.
Tokens include input and output for both models, including cached input.
Time includes the run command and excludes the initial file import.

| Task | Baseline seconds | Guided seconds | Baseline tokens | Guided tokens |
| --- | ---: | ---: | ---: | ---: |
| Parcel | 10.6 | 7.5 | 7,852 | 8,493 |
| Retention | 8.2 | 6.3 | 8,601 | 6,559 |
| Files | 13.5 | 10.2 | 27,090 | 22,327 |
| Research | 9.9 | 6.5 | 19,310 | 8,684 |
| Expenses | 8.4 | 4.9 | 6,780 | 5,521 |
| Ledger | 6.7 | 5.3 | 6,476 | 5,411 |
| Total | 57.3 | 40.7 | 76,109 | 56,995 |

Main model requests fell from 27 to 21. Cached input fell from 38,900
to 27,426 tokens. Estimated cost fell from $0.0885 to $0.0650 using
the harness prices. Each path passed six tasks.

Research accounts for 10,626 of the 19,114 tokens saved. After discovery,
the guided model read chunks of local.rs and selected evidence in Python.
The baseline searched again twice. On files, both paths used batches of
search requests. On both spreadsheets the guided model chose Python and
the baseline used SQL. Parcel used four main requests each way. The
guided model also fetched a skill and used 641 more tokens overall.

Open questions remain. Do the savings persist across repeated pairs?
Does the same guidance help on unseen tasks? One pair per task cannot
separate model variation, cache effects and service latency from the
effect of guidance. Keep the runtime unchanged pending replication.

## Default prompt check on 2026-12-16

The [default prompt](../src/PROMPT.md) now includes the guidance above.
This moves it from the pilot user message to the developer instructions.
The model still chooses each tool. The [smoke case](../smoke/cases/code-mode/)
uses the fake provider to check the instructions on the first request
and after a query returns. The baseline had the guidance on 0 of 2
requests. The release build had it on 2 of 2. Both returned 42.

I also ran a scripted Python call with two files in a temporary directory.
Both files contained an irrelevant line and one amount line. With local
access, the next request contained only the two paths and amount lines
from the files. Without access, the capability check denied the call
and neither amount appeared.

I repeated the live comparison with the same baseline and unchanged user
requests. The only change under src and sql since the baseline was
the prompt. The release build used SHA-256
`d981124d8f2adfa9395f467fe5bac471993ab6a892da921ae946249521f4f444`.
The [benchmark](../benchmark/agents.py) used two pairs per task and
reversed the order for the second pair. The local run is
`benchmark/.runs/agents-20261216-083023-12df6533`.

| Measure | Baseline | Default guidance |
| --- | ---: | ---: |
| Passed fact checks | 12/12 | 12/12 |
| Seconds | 126.5 | 124.2 |
| Total tokens | 161,640 | 164,397 |
| Cached input | 88,815 | 94,217 |
| Main model requests | 60 | 57 |
| Estimated dollars | 0.1734 | 0.1685 |

The first round saved 10,532 tokens. The second used 13,289 more.
Across both rounds, files used 8,212 more tokens and research saved
5,221. Each build had one tool error on the ledger and recovered.
Only one guided trial used a Python call containing read( or host(.
The model often used existing batches of search requests instead.

The default preserves model choice. The pilot savings did not repeat.
The small timing and cost differences could reflect ordinary variation.
An open question is whether tasks with many dependent reads benefit more.
