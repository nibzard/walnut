# Open work

Updated 2027-01-02.

## Defects

- **`walnut sql` takes one statement and says so badly.**
  `walnut sql "create table t(x); insert into t values (1)"` gives
  `no such table: t` and creates nothing.
- **A webhook row without `url`** gives an error about a column type.
- **The sign-in check has two limits.** `granted()` in
  `benchmark/authorization.py` needs exactly one grant row for a root.
  `allowed()` accepts `HTTP 500` and a timeout.

## Known limits

- A [Pocket retry](../smoke/cases/pocket-view/check.py) can identify an
  identical write after a view fails. A different SQL statement can still
  repeat the same change. Can we separate writes from presentation without
  adding another way to run code?

- After an interrupt, a call of a tool server that is not read-only can
  run again with a new call ID. A repair needs a durable record of each call
  with an unknown outcome.
- A stopped isolated worker continues in its copy while the lease of the
  copy is valid. Walnut never merges that copy.
- While a parent waits for delegated tasks, `/resume` in a second process
  can take over the turn.
- `edit_local` and `command` do not run in a branch.
- No smoke case covers a branch merge that puts a file above a path that the
  main workspace added. The merge reports a conflict.
- An HTTP call of a tool server stops only at `mcp_timeout`, not at Ctrl+C.
- The binary needs glibc 2.39. A static build passed its checks on
  2026-12-16, and no release has one.

## Release checks without a result

- [Authorization at a real provider](releases.md#the-check-with-a-real-provider).
  A person must do it.
- The live comparison of two builds with `benchmark/everyday.sh`.

Each note ends with its open questions.
