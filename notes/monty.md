# Monty sandbox evaluation

Research date 2026-12-12. The Claude discussion proposed a Python sandbox
with host calls and recovery at each suspension. The native Walnut executable now uses Monty for Python. The separate
snapshot experiment below used the Python package.

## Local checks

I used `uv run --no-project --with pydantic-monty==1.7.0 python3` in two
fresh processes. Neither command installed a dependency in Walnut.
The [snapshot interface](https://github.com/pydantic/monty/blob/c0204f9134d40db27d68cf91c537e2864ede50ec/docs/snapshots.md)
supports a pause at a host function.

- A snippet set a variable to 4, then called a host function to save a
  fact. The host committed the fact, its result and the 2,270-byte
  suspension together in a temporary SQLite database.
- A second process used `load_snapshot` and supplied the saved result.
  The snippet returned 5. The table still held one fact.
- With no mounts, a file write raised `PermissionError`. Importing
  `socket` failed. A five-million-character allocation exceeded the
  configured 1 MB limit.
- A host function supplied the archive members of
  [expenses.xlsx](../examples/expenses.xlsx) as bytes. The snippet read
  column G of the first sheet with a regular expression. It counted 47
  entries and totaled 1,019,515 cents, matching
  [expenses.csv](../examples/expenses.csv). This only checks this workbook
  layout. It does not evaluate formulas or validate a general reader.

## Decision and open questions

The [native worker](../src/script.rs) embeds [Monty 1.7.0](https://docs.rs/monty/1.7.0/monty/).
It starts a fresh child of the same executable with an empty environment.
The child has a 256 MiB address space limit, a recursion limit of 128 and
a two-second interpreter limit. The parent stops it after four seconds.
Source and output limits are 32,000 characters and 256,000 bytes.

## Native suspension checks on 2026-12-13

The [dispatcher](../src/tools.rs) still supports final request values.
A direct `host` call pauses the worker. The [checkpoint](../src/suspension.rs)
includes the pending operation and up to 4 MiB of interpreter state.
Walnut authenticates the bytes, source, session, turn, call, step, operation,
request ID and format version with HMAC-SHA256 before restoring the worker.
A local private key resides outside the database. Authentication does
not encrypt local variables or protect a database from its owner.
Treat the database and backups as sensitive. The
[SQL sandbox](../src/sandbox.rs) denies access to the private tables.

A forced journal insertion failure rolled back the memory write.
Retry committed it once. In another run a modified snapshot failed
authentication. Restoring the original snapshot resumed after sleep
without repeating the write. A read of `_secrets` returned a denial.
The SQLite transaction includes the tool result. External effects retain
their existing recovery rules. The
[migration](../src/migration.rs) handles literal Lua returns, limited
arithmetic and literal requests. Unknown programs require manual review.

The [Monty security guide](https://github.com/pydantic/monty/blob/c0204f9134d40db27d68cf91c537e2864ede50ec/docs/security.md#deserializing-snapshots)
makes the caller responsible for snapshot provenance.

How should a user
recover an old suspension after an interpreter upgrade? How does the
finance task score when the model chooses the code without advance import?

## Native verification on 2026-12-12

I checked the [model request](../src/model.rs) with a loopback provider.
The provider inspected the language list and instructions, issued
`sum(range(11))` and received 55. The executable ran in a Bubblewrap
filesystem with the system libraries, time zone files, process and device
files, and a temporary workspace. No shell or Python executable was present.

- The worker evaluated 26 snippets from the README and built-in skills.
  This checks request construction. It does not call external services.
- A resumed turn ran calculations, saved and read an artifact, used a
  saved Python program, ran an older Lua program and paused. Direct
  file access and a socket import failed. A local read without permission
  also failed. Later calls in the same turn still ran.
- A resumed skill used the saved expression `42` after the current skill
  changed to `999`. A pending legacy sleep request still paused the turn.
- Two opens of a Python workspace yielded the same 13 updated defaults.
  A custom skill and a memory entry remained intact. A separate run
  preserved an edited Luna instruction.
- The worker rejected a non-string key, a sequence with 4,001 entries
  and a string of 256,001 bytes. A busy loop hit the two-second limit.

Walnut uses `deser` for its model and journal interfaces. Monty brings
its own transitive serialization dependencies, including Serde.

The locked x86-64 Linux release measured 20,958,336 bytes. It linked
to libc, libm and libgcc_s. I repeated the checks above on this binary.
Over 20 fresh child processes per language, summing squares from 0 to
999 took a median of 1.62 ms with Monty and 1.34 ms with Lua. Both
returned 332833500. This measures child startup and calculation only.
