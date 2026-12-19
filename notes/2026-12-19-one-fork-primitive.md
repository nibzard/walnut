# One fork primitive

Research date: 2026-12-19. Sources: recommendation 2 of the
[recommendations](2026-12-18-walnut-recommendations.md) as commit
`d2f1c44` holds it ("Merge `spawn` into `delegate`. A helper inherits
the grants of its parent, or fewer."), and [Bug 2 of the bug
fixes](2026-12-19-review-bug-fixes.md#bug-2-spawn-ignores-local-true) of
the same day. The owner of the project approved the recommendation on
2026-12-19. I ran each statement on the build of `9a33f49` (sha256
`f8fda7ba`) and on the build with this change (sha256 `ca7a6fb7`). The
team code of `9a33f49` and of `3c08540` is the same.

## Defect

The model had two operations for one job. `delegate` took a list of
tasks and always joined them. `spawn` took one task and queued it. A
turn that used both needed two argument shapes and two result shapes.

The rule for local reads then failed a helper of a helper. `delegate`
wrote the rows in `_team_roots` only when the delegating session was the
root. Bug 2 of the bug fixes gave the same grant to a direct `spawn` with
`local: true`. A call from a helper got "local reads cannot be delegated
beyond direct researchers". Commit `d2e6f5f` of 2026-12-15 introduced
that limit. A helper of a helper got no local reads, and its parent could
not give them.

## Change

- `src/team.rs`: `delegate` reads `wait`. The default joins the
  assignments. `wait: false` returns the list of assignments at once and
  adds no row to `_team_waits`. `spawn` is no longer a model operation.
- `src/tools.rs`: `spawn` returns "spawn is removed. Use delegate with
  wait false for work in the background". `local: true` from a session
  with the `local` grant needs no question.
- `src/team.rs`: `delegate` writes the `_team_roots` rows of all of its
  tasks when the delegating session has the `local` grant and the call
  does not set `local: false`. A helper inherits the grant at any depth.
- `src/chat.rs`: the question for local reads now ends with "Reads cover
  this chat and its agents. Excerpts go to the model and journal."

The owner commands `walnut team spawn PROMPT` and `/spawn` do not change.
They queue work without a model turn. The internal function `spawn`
creates each task for `delegate`, for a wakeup, and for a schedule.

| Call from a session with the `local` grant | Build `3c08540` | This build |
| --- | --- | --- |
| `delegate` without `wait` | queues and joins | queues and joins |
| `delegate` with `wait: false` | `wait` is ignored, the call joins | returns the assignments |
| `delegate` twice with the same key | reuses the task | reuses the task |
| `spawn` | queues one task without reads | error that names `delegate` |
| Reads of a helper of a helper | none | the grant of its parent, unless `local: false` |
| `local: true` from a helper with the grant | "local reads cannot be delegated beyond direct researchers" | no question, and the helper of the helper gets the reads |
| `local: true` from a session without the grant | "directory reads unavailable or declined; no researchers started" | the same |

A task in a list has the key `CALL:INDEX` unless it sets `key`. `CALL`
is the id of the tool call and `INDEX` is the position in the list. The
same key in the same budget and the same owner reuses the task.

The Git view follows the same path. `execute` gives `repository` to a
helper when its `_team_roots` row exists and the logged permissions of
the budget turn contain `repository`. The budget turn of a nested task
is the turn of its helper.

Children still get no command approval, no local edit, no delivery, and
no `--yolo`. A wakeup for a message subscription, a schedule, or a peer
request gets no grant, because no model session delegates it.

## Case

`smoke/cases/delegate-local-read` replaces `spawn-local-read`. It puts
`notes.txt` beside the workspace. Each `delegate` call has its own call
id.

1. Session `parent` with `--allow-local` queues a reader with
   `wait: false`. The call returns `[{"task": 1, "agent": "walnut-1",
   "budget": 1}]`. The reader queues a reader of its own in the
   background. Task 2 is owned by `agent-team-1`. Both read the file.
   `wait` on task 1 returns `[[1, "done", "quoted"]]`.
2. The same session queues a reader with the key `again`, then repeats
   the call. The second call returns `"reused": true` and starts no
   task. The count of done tasks is 2 before the wait.
3. The same session calls `delegate` with `wait: true`. The call joins.
   Then it calls `spawn` and gets the error.
4. Session `withheld` with the flag passes `local: false`. Its helper
   reads nothing. The helper queues a reader of its own, and that reader
   also reads nothing. A call with `local: true` from the helper returns
   "directory reads unavailable or declined; no researchers started".
5. Session `second` without the flag passes `local: true`. The call
   returns the same message and starts no task. A second call without
   `local` starts a helper that reads nothing.
6. Session `later` queues one task with `wait: false` and does not wait.
   The call returns `[{"task": 8, "agent": "walnut-8", "budget": 4}]`.
   The task stays `queued` when the turn ends. A `wait` or a worker
   runs it.

**Old build.** The same case on `f8fda7ba` fails. `delegate` with
`wait: false` joins, so the helper gets `[[2, "done", "quoted"]]` in the
place of the assignments. The nested reader has no row in `_team_roots`,
and its read gets "host_call denied by capability policy". The parent
then gets "wait only for your own assignments" for the task of its
helper. `spawn` starts task 5 for `agent-parent`, and it stays `queued`
when the process ends.

**New build.** The case passes, also with `wait: true`.

The case `team-cancel-task` now starts its tasks with `delegate` and
`wait: false`.

## Benchmark

`benchmark/permissions.py` passes 50 of 50 checks offline: `delegation`
11, `delivery` 16, `git_views` 13, `denials` 10. Three checks changed.

- "a researcher hands its local reads to a nested helper under --yolo".
  The nested helper reads the folder.
- "a nested helper gets no local reads after local false under --yolo".
- "a nested researcher inherits the Git view after the Git choice". A
  chat that answers `g` to the question delegates twice. The nested
  helper runs `git status` and reads a file. The permissions of both
  helpers are `["local","repository"]`.

## Formal model

[TeamGrants.lean](../formal/lean/TeamGrants.lean) models the permissions
at the start of a turn of a helper. Lean 4.36.0 accepts the five
theorems. See [the record](formal-verification.md#helper-grants-on-2026-12-19).

## Documentation, skill text, and schema 23

`knowledge/teams.md`, `README.md`, `docs/index.html`, and `src/chat.rs`
now state the new rule. The `team` skill in `sql/seeds.json` says
"Helpers inherit the grants of this session, so they read the approved
local files. Pass local=False to withhold local reads." Its third line
shows `delegate` with `wait: false`.

The schema version is now 23. `sql/previous-defaults.json` holds the
hash of the old `team` body (`e815b311`). The new body has the hash
`613de011`.

| Workspace before one open with the new build | After the open |
| --- | --- |
| new | schema 23, new `team` body |
| schema 22 with the old body | schema 23, new body, one backup |
| schema 22 with a `team` body that the user changed | schema 23, the body of the user stays, one backup |
| schema 23 | no change, no backup |
| fixtures `schema-9.db` to `schema-17.db` | schema 23, new body |
| build `f8fda7ba` on a workspace at 23 | "workspace version 23 requires a newer Walnut (supported version 21)" |

The five `upgrade-from-*` cases expect `23` and the new hash. The
README and the docs name no schema number for this rule.

## Decisions that the owner can reverse

- **`spawn` is removed, not kept as another name.** An alias keeps two
  names for one operation in the prompt and in the journal. The error
  names the replacement, so a model that calls the old name gets the
  correction in the same turn. A skill of the user that calls `spawn`
  gets the error until its text changes.
- **Reads pass to a helper of a helper.** This reverses the limit of
  `d2e6f5f`. The grant stays the same for the root session: a helper
  reads only what the owner approved for that folder. To restore the
  limit, write the `_team_roots` rows only when the delegating session
  is the root.

## Open questions

- Does a real model pass `wait: false` when the owner asks for work in
  the background? The skill text shows it, but only a real model can
  answer. A measurement needs model calls, which this project forbids
  in tests. See the `todo` note of the commit.
- I did not test `local: true` in a turn of `walnut worker`. The
  question needs a terminal. `walnut run` without a terminal refuses the
  call (a check of the benchmark), and the message "directory reads
  unavailable or declined; no researchers started" does not name
  `--allow-local`. Should it?
- `repository` stays joined to the root row and to the log of the budget
  turn. A session with the Git choice always has `local`, so no case
  needs `repository` without `local`. A future grant for Git alone must
  split the two.
