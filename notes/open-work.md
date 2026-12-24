# Open work

Updated 2026-12-24. This list replaces the improvement plan, the audits,
and the reviews of 2026-12-15 to 2026-12-19. Their items are done or are
listed here. The git history of `notes/` holds the full records.

## Defects

- **A help request can open the workspace.** On `v0.5.5`,
  `walnut mcp add --help`, `config --help`, `sql --help`, `skill --help`,
  and `chat --help` create and open the default workspace, and can upgrade
  it. The last two then ask the model provider for a route. Read the help
  before the workspace opens, and add a smoke case for each command.
- **`walnut sql` takes one statement and says so badly.**
  `walnut sql "create table t(x); insert into t values (1)"` gives
  `no such table: t` and creates nothing.
- **A webhook row without `url`** gives an error about a column type.
- **The sign-in check has two limits.** `granted()` in
  `benchmark/authorization.py` needs exactly one grant row for a root.
  `allowed()` accepts `HTTP 500` and a timeout.

## Known limits

- After an interrupt, a call of a tool server that is not read-only can
  run again with a new call ID. The model `McpCallRetry` shows this. A
  repair needs a durable record of each call with an unknown outcome.
- A stopped isolated worker continues in its copy while the lease of the
  copy is valid. Walnut never merges that copy.
- While a parent waits for delegated tasks, `/resume` in a second process
  can take over the turn.
- `edit_local` and `command` do not run in a branch.
- An HTTP call of a tool server stops only at `mcp_timeout`, not at
  Ctrl+C.
- An outbox or an effect journal with bad rows keeps its old table without
  checks. A later open does not try the rebuild again.
- The binary needs glibc 2.39. A static build passed its checks on
  2026-12-16, and no release has one.

## Release checks without a result

- Authorization at a real provider. [A person must do it](guide-checks.md#the-check-with-a-real-provider).
- The live comparison of two builds with `benchmark/everyday.sh`.

## Questions

- Walnut has two learners: a pattern learner for simple reads, and
  proposals from the model. Does the pattern learner still find something
  that the model does not? Measure it, then keep one.
- `direct` at `2` saves both model calls of a repeated request. Which
  check stops the lookalikes that Luna accepts?
- How often does a verified skill run again before the schema changes?
- Does a real model pass `wait: false` when the owner asks for work in the
  background?
- Two manuals describe the same product: `docs/index.html` and
  `docs/manual.md`. Which one is the source?

## Old workspace on this machine

The workspace of the owner before 2026-12-15 is the managed backup
`20261215-223918-322979654`. It has 40 conversations and three custom
skills. `walnut restore 20261215-223918-322979654` brings it back.
