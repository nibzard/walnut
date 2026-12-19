# Complete inputs for Python programs

Research date: 2026-12-19. Sources: the
[recommendations](2026-12-18-walnut-recommendations.md) revised on
2026-12-19 against `9a33f49`, the commits `aacc240` and its successor on
the branch `complete-inputs`, the smoke cases, and the
[benchmark](../benchmark/complete_inputs.py). The revision of the
recommendations is not in that branch. This note repeats the parts of it
that the two changes implement.

The revised recommendations make two claims about one workspace. In turn
239, Walnut made 123 database reads to recover one failed command. The
command was in the journal. In turn 523, Walnut made 26 reads to recover
a pasted CSV.

## Requirements

1. Add a read-only function to the `walnut` module of Python. Rust binds
   the parameters and checks one read-only statement under the existing
   policy. Return named fields with the types of SQLite. Raise an error
   on denial or failure. Keep the time and memory limits. A result over
   the budget fails as one unit. Keep the display limits and the text
   functions. Record the read for replay.
2. Make a pasted file available through `/workspace`. Reuse the import
   path for a paste with clear file boundaries. Keep the original
   message in the journal. Give Python a unique path. Make the path
   available on later turns. Leave ordinary text alone.
3. Keep the permission rules and the sandbox.
4. Measure each change in an isolated workspace with synthetic data.
   Record the expected results without the model. Run the old build
   first. Repeat each task. Compare the results and the committed
   effects first. Then compare elapsed time, host calls, tokens, and
   the journal size. Include helper calls. Reject a change that loses
   data, bypasses a permission, or reports failed work as complete.

## Change 1: typed rows

Commit `aacc240` adds `walnut.query(sql, params)`. It runs one read-only
statement. It returns a list of dictionaries. An integer stays an
integer, a blob comes back as `bytes`, and a failed query raises
`walnut.QueryError`. The setting `query_max_bytes` (32 MiB) limits the
memory for the result of one call and the sum of the results of one
script in the journal. Walnut returns no part of a larger result. Schema
22 updates the text of the `python` skill.

The first test is in the case `python-query-recover`. One Python query
reads a failed program from the journal. The case compares the bytes
with the bytes of the original. The case `python-query` covers more than
50 rows, a value longer than 8,000 characters, quoted parameters, nulls,
and binary data. The case `python-query-errors` covers the denied reads
of protected tables and attempted writes. The case `python-query-budget`
covers a result over the budget.

## Change 2: a pasted file

A file block is a part of a message with a clear boundary. The first line
has three or more backticks and a file name. The last line has backticks
only. Walnut imports each block through the path of `walnut import`. The
model gets one reference line for each block.

```
Compare these meals with my plan.

```meals.csv
date,meal,calories
2026-10-01,breakfast,380
```
```

| Part | Behavior |
| --- | --- |
| Formats | The formats of an import, without XLSX. Only a CSV block makes a table `input_ID_1` with columns `c1` to `cN`. |
| Path | `/NAME`, or `/STEM-ID.EXT` when that path is in use. A paste never replaces a file. |
| Reference line | `Pasted file: /workspace/meals.csv (artifact 7; CSV table input_7_1 with 2 rows; columns c1 date, c2 meal, c3 calories)` |
| Journal | The `user` row holds the message with the reference lines. A `paste` row holds the complete message. A `paste_files` row lists the files. `walnut log` and the history read the `user` row. |
| Later turns | The developer message of each request lists the 10 most recent pasted files that still exist. A new session gets the same list. |
| Undo | `walnut undo` of the turn removes the file, the table, and the artifact. |
| Errors | A block with no closing line, more than 8 blocks, more than 8 MB, or an XLSX name stops the message before the model call. Walnut imports nothing. |

These parts stay text:

- A block with another label, such as ```` ```python ```` or ```` ```json ````.
- A block in four spaces or in a tab, and a block in a code block.
- A name with a space, a path, a query, a leading dot, or more than 200
  bytes.
- A block in a schedule prompt or in a worker assignment. A worker
  assignment is text that the model wrote.

The interactive editor keeps the message open while a file block has no
closing line. Enter starts a new line. A hint shows the line that closes
the block. The skill `python` now says that pasted file blocks are files
in `/workspace`. Schema 23 adds the index `_log_paste_files` and the new
skill text.

The smoke case `paste-file` is the first test of the recommendations. A
Python script reads 207 rows with `csv.DictReader` and writes 55 daily
totals. They equal the totals of the generator. A second paste has one
amount that is 250 higher. Only `2026-10-11` changes, by 250. A new
session reads the file with two model requests and no read of the
journal. The case `paste-rules` covers the rules, the error messages,
the undo, a schedule, and a worker assignment. The case
`upgrade-from-22` covers the schema change.

## Measurements

The benchmark runs each task on three builds in a new workspace. The
provider is a local stub. The builds are `base` (`9a33f49`, before both
changes), `c1` (`aacc240`, typed rows), and `c2` (both changes). Each
cell is the median of 5 runs. All 30 runs gave the expected result. The
byte counts were equal in each run of one build, with a difference of at
most 9 bytes in `new bytes` from request times.

| Task | Build | Correct | Requests | Read statements | Request bytes | New bytes | Model bytes | Effects | Journal bytes | Workspace growth | Seconds |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `recover` | `base` | 5 of 5 | 8 | 42 | 89,873 | 51,075 | 33,689 | `wasi_fs_commit` 1 | 37,229 | 57,344 | 0.26 |
| `recover` | `c1` | 5 of 5 | 5 | 0 | 43,144 | 24,230 | 11,201 | `sql_query` 2, `wasi_fs_commit` 1 | 24,989 | 36,864 | 0.24 |
| `recover` | `c2` | 5 of 5 | 5 | 0 | 43,144 | 24,230 | 11,201 | `sql_query` 2, `wasi_fs_commit` 1 | 24,989 | 36,864 | 0.23 |
| `meals` | `base` | 5 of 5 | 16 | 19 | 422,050 | 147,891 | 62,973 | `wasi_fs_commit` 1 | 104,107 | 118,784 | 0.41 |
| `meals` | `c1` | 5 of 5 | 16 | 19 | 422,866 | 148,707 | 62,973 | `wasi_fs_commit` 1 | 104,107 | 118,784 | 0.41 |
| `meals` | `c2` | 5 of 5 | 6 | 0 | 35,263 | 19,484 | 2,039 | `wasi_fs_commit` 1 | 42,848 | 176,128 | 0.37 |

**Task `recover`.** Turn 1 runs two programs that fail. The text of each
command in the journal has 4,919 and 4,253 characters. These are the
lengths of the commands in turn 239. Turn 2 is the same on `c1` and
`c2`: one Python call with two `walnut.query` calls reads the commands
from the journal. The files are equal to the originals. On `base`, turn
2 needs 5 requests and 42 read statements: the IDs, then the commands as
hexadecimal text in pieces of 225 characters. Compared with `base`, the
task sends 52% fewer request bytes and 53% fewer new bytes. The model
writes 67% fewer bytes. The journal is 33% smaller. The real turn 239
needed 123 reads in 8 calls. The script needs 42, so the old cost in the
table is a lower bound.

**Task `meals`.** Turn 1 reads the CSV. Turn 2 compares it with a copy
in which one amount is 250 higher. Turn 3 reads the file in a new
session. On `base` and `c1`, the model reads the CSV from the journal
with 19 read statements and types it three times in Python. On `c2`, the
CSV is a file block in each of the first two messages.

| Turn | `base` and `c1`: requests, request bytes | `c2`: requests, request bytes |
| --- | --- | --- |
| 1 | 5, 137,383 | 2, 11,414 |
| 2 | 5, 228,364 | 2, 12,466 |
| 3, new session | 6, 56,303 | 2, 11,383 |

The task sends 92% fewer request bytes and 87% fewer new bytes. The model
writes 97% fewer bytes. The journal is 59% smaller. The workspace grows
48% more, because each paste is an artifact, a blob, a table, and a
`paste` row. The real turn 523 needed 26 reads in 6 calls. The script
needs 19.

**Time.** The ranges overlap: `meals` 0.40 to 0.46 seconds on `base` and
0.36 to 0.41 seconds on `c2`. `recover` 0.24 to 0.27 seconds on `base`
and 0.23 to 0.26 seconds on `c2`. A turn with Python takes about 0.12
seconds on this machine. The change does not show in the elapsed time.

**Limits of the measurement.**

- The stub reports a fixed token usage. Request bytes, new bytes, and
  model bytes are proxies for input tokens, uncached input tokens, and
  output tokens.
- `new bytes` is the growth of each request after its longest common
  prefix with the previous request of the same run.
- The scripts select the method. They do not show which method a live
  model selects, or whether it types the content of a file again.
- The workspaces have no routing and no draft review, so no helper call
  is in the numbers.

To repeat the measurement, follow the steps in the
[benchmark guide](../benchmark/README.md#measure-complete-inputs).

## Check on a copy of a real workspace

I made one check on a copy of the workspace of the review. The copy is
deleted. The provider was the local stub. The network was blocked.

- The upgrade from schema 18 to 23 succeeded.
- A real paste of 17,212 characters (a heading and 207 rows in 6 columns,
  55 days) became one file. The `user` row has the message with one
  reference line and without the rows. The turn made 2 model requests.
  No request held a row of the CSV. The daily totals of a Python script
  were equal to an independent SQL aggregation.
- A second paste with one amount that is 250 higher changed one day.
- A new session gave the same totals from `/workspace/meals.csv` with 2
  model requests.
- The two commands of turn 239 came back with `walnut.query` in 2 model
  requests. The lengths and the digests were equal to the originals.

The paste had no line break after its last row. The closing line shared
that row. Walnut rejected the message with `the file block meals.csv has
no closing line with 3 backticks`, and imported nothing. The check passed
with the closing line on its own line.

## Costs that stay

- A paste needs more space. The content is in the artifact, in
  `/workspace`, in the `paste` row, and for CSV in the table.
- Pasted files count toward the limit of 64 MiB for `/workspace` at the
  start of a script.
- A file with a line of three backticks needs a block of four backticks.

## Observations outside the two changes

- The second developer message of a request starts with the time of the
  request. Thus the first request of a turn shares only the instructions
  and a part of that message with the last request of the previous turn.
  In the requests of the case `paste-file`, the common prefix is 2,113 of
  5,845 bytes at a turn boundary, and 3,914 of 6,216 bytes between two
  requests of one turn. This is a fact about bytes. I did not measure
  tokens.
- `walnut worker --help` opened the default workspace and upgraded it.
  A command that only asks for help must not open the workspace.

## Not done

The recommendations name three tests for later work. Each one needs a
live model, a private workspace, or new code.

- Learn an editable `log_meal` procedure and measure it on unseen
  entries.
- Check a claimed write against its journal result for the turns 497 and
  483.
- Compare the history layouts and the routing decision for turns 239 and
  515.

## Open questions

- How large can a typed result be before Python needs to read it in
  batches?
- How can the terminal tell a file paste from a message that mixes
  instructions and data? The file block is one answer. A paste without a
  block is ordinary text.
- Does a live model read a pasted file with `open()`, or does it type the
  content again? The scripts select the method, so the benchmark cannot
  answer this. One request to a live model with a block of three rows
  used the table of the reference line in one `sql` call. That is one
  observation.
- Does the time of the request before the history cause cache misses at
  the start of each turn? What caused the cache misses in turn 239?
- How often does a verified diary procedure work on unseen entries?
