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

A script constructs a request as its final expression. The existing
[dispatcher](../src/tools.rs) applies permissions, records results and
commits SQLite effects. The recovery boundary is the tool call. A retry
can rerun uncommitted calculations. No interpreter snapshot enters the
workspace. The [seed migration](../src/store.rs) checks the hash of each
shipped instruction before changing it. Keep Lua available for stored
programs and historical calls.

For possible future support for calls within a running script, consider
the following constraints.

Each host call needs the current turn's permission checks. Bind a stored
suspension to its program version, turn, call and step. Apply SQLite effects
and save the response in one transaction. Recheck ownership after network
calls. Never store secrets in a snapshot. On resume, validate the producer
version and integrity before loading opaque bytes. The
[Monty security guide](https://github.com/pydantic/monty/blob/c0204f9134d40db27d68cf91c537e2864ede50ec/docs/security.md#deserializing-snapshots)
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
