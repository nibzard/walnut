# Lua, Python, and WebAssembly

Each script runs in Wasmtime. Each call to the runtime is a row in
`_wasm_effects`, so a crash or a replay does not repeat it.

## Lua and CPython (2026-12-23, 2026-12-24)

| Property | Lua 5.4.7 | CPython 3.15 |
| --- | ---: | ---: |
| Size | 259 KB in the binary | 156 MB on disk, one download |
| Start of a step in a turn | 3.7 ms | 80.9 ms |
| One command, with the process | 9 to 11 ms | 89 to 95 ms |
| Memory | 128 to 448 KiB | 40 MiB |

A model call takes 1.5 to 17 seconds, so the start of CPython is at most 5%
of one call.

**Decisions.** Lua is the default for small work. Python stays for `re`,
`datetime`, `csv`, `sqlite3`, and packages, which Lua lacks. A daemon that
kept CPython warm saved about 60 ms for each command and was removed.

In seven live turns with `glm-5.4`, Lua had 2 errors in 20 steps. Python had
none in 10, but 7 of the 10 wrote `request(...)` inside a program, which
runs nothing.

Facts about the Lua build:

- WASI has no `setjmp`. A small module with native WebAssembly exceptions
  gives `pcall`.
- `zig cc` reserves a stack of 16 MiB. `-Wl,-z,stack-size=65536` reduces
  the memory of an instance from 16 MiB to 128 KiB.
- A fixed `luai_makeseed`, `clock() = 0`, and sorted JSON keys make a
  replay give the same bytes.
- An empty table can be `[]` or `{}`. `lua_isstring` is true for a number.
- The compiler needs 0.4 seconds for the module, so its output is cached on
  disk by digest.

## Code Mode

In Code Mode, the model writes a program that calls tools, and sees only
what the program returns. Others report large savings:
[CodeAct](https://arxiv.org/abs/2402.01030) up to 20% more success,
[Anthropic](https://www.anthropic.com/engineering/advanced-tool-use) 37%
fewer tokens. [Reischl and Feurer](https://arxiv.org/abs/2612.15434) found
savings for two of six models, on one of two suites. See also
[Cloudflare](https://blog.cloudflare.com/code-mode-mcp/) and
[Anthropic on MCP](https://www.anthropic.com/engineering/code-execution-with-mcp).

On six everyday tasks (2026-12-16), a pilot with a hint to batch the reads
used 25% fewer tokens. The same hint in the default prompt, with two pairs
for each task, changed nothing: 161,640 tokens before and 164,397 after,
and 12 of 12 correct answers in both. One pair for each task cannot
separate two builds.

## SQL from Python (2026-12-19)

The CPython build has no `_sqlite3`. The package `sqlite3` is pure Python
over the effect `db_query`, because a direct open of the workspace would
bypass the permissions, the journal, and the undo. Each statement commits
at once, so `rollback()` raises. `walnut.query` is a second typed path for
one read. It fails as one unit over its limit, because a part of a result
gives a wrong total that looks right.

Differences from CPython: `lastrowid` is `None` without an insert, NaN and
infinity bind as `NULL`, `detect_types` and `:memory:` are refused, and
`executescript` drops `BEGIN` and `COMMIT`.

With typed reads and file blocks, two real tasks became much smaller
(medians of 5 runs with a stub):

| Task | Before | After |
| --- | ---: | ---: |
| Recover two failed commands: request bytes | 89,873 | 43,144 |
| Compare a pasted CSV of 207 rows: request bytes | 422,050 | 35,263 |
| The same: bytes that the model writes | 62,973 | 2,039 |

## Branches

A branch is a full copy of the workspace. A merge once erased a row that
the main workspace added at the same row ID, and removed a child row
through a cascade. It now appends rows with new IDs, deletes first, then
updates, then inserts. A swap of two unique values in one merge fails.

## Open questions

- Which typed path does a live model select, `sqlite3` or `walnut.query`?
  One of them can go.
- Can Lua return a request that Walnut runs, as the final `request(...)` of
  Python does? A cut result would then get a saved copy.
- Does a model read a pasted file with `open()`, or type it again?
