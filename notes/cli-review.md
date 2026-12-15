# Walnut command review

Reviewed on 2026-12-15 against the working tree and the release executable.

## Implementation on 2026-12-15

[Shell help](../src/terminal.rs) now leads with chat and a single task.
Use `--help-all` or `/help all` for operations and diagnostics.
[Schedule commands](../src/schedule.rs) accept `schedule list`,
`schedule cancel ID` and `worker --once`. The old forms still work.

[Run](../src/run.rs) accepts repeated `--attach PATH` arguments.
[Chat](../src/chat.rs) accepts `/attach PATH`. Both reuse the
[import code](../src/artifact.rs). Files persist in the selected workspace.
Each file keeps its own undo entry. A run commits the files and the new
turn together. Its output lists artifacts from the parent and successful children in that turn’s team.

Release checks used temporary databases and a local model stub. Chat
and run loaded 47 sample rows. A malformed workbook rolled back an
earlier attachment in the same run. Two undo operations reversed two
attachments. A nested process completed a fresh session in the same
database while its parent waited for the stub. This checks process
composition. It does not measure model decisions about delegation.

## Original review and recommendations

### Start with two ways to work

```sh
walnut
walnut run "Summarize the open tasks"
```

Use the first for a conversation. Use the second for one task from a person,
a script, another agent, or Walnut itself. Keep structured output as the
default for callers. Use `--text` for a shell. Show both forms in help.
Keep permissions visible. Put the full command reference in extended help.

## What changes for callers

[Chat](../src/chat.rs) selects the latest conversation by default.
With redirected input or output, it can finish an earlier turn and print
its answer before processing the new task. It appends piped input to the
prompt. [Run](../src/run.rs) starts a fresh session by default and gives
a prompt argument precedence over piped input. A caller can supply a
session identifier to continue or resume a paused turn.

Do not silently redirect existing bare prompts to run. First document
their chat semantics. Use run for all new automation. Give each child
a fresh session. A session separates history. It still shares workspace
data unless the caller selects another database with `--db`.

Keep [delegation](../src/team.rs) for managed children. It tracks parent
tasks, budgets and grants. A separate process does not automatically
carry those controls. Keep the decision to delegate with the agent.
Avoid prescribing a team structure in the command interface.

## Review of the top-level commands

The [dispatcher](../src/main.rs) checks command names before chat.
For example, `walnut import` requests file ingestion, even if the user
meant the word as a prompt. Moving commands out of help alone leaves
these collisions in place.

| Current interface | Recommendation |
| --- | --- |
| No arguments, `--new` | Keep chat and the option to start fresh. |
| `-c`, bare prompt | Retain for compatibility. Continuing is already the default. Keep the explicit prefix for prompts that match commands. |
| `run`, `--json`, `--non-interactive` | Advertise only `run`. Keep both top-level aliases for scripts. |
| `sessions`, `log`, `usage` | Put in extended help. Keep direct inspection available offline. |
| `import`, `artifacts`, `export` | Offer attachments and result retrieval in both modes. Keep these commands for existing scripts and offline use. |
| `sql`, `config`, `secret`, `mcp` | Keep explicit owner controls for privileged queries, settings, credentials and Model Context Protocol servers. Never pass secrets through prompts. |
| `backup`, `undo` | Keep direct recovery even when the model is unavailable. |
| `fs`, `wasm` | Move file system and WebAssembly diagnostics, replay and maintenance to developer help. |
| `schedule`, `schedules`, `cancel-schedule` | Group creation, listing and cancellation under one schedule command. Preserve explicit owner authorization for unattended work. |
| `worker`, `tick` | Keep continuous and single-pass operation. A future `worker --once` can replace `tick` after checking behavior. |
| `resume`, `deliver` | Keep separate recovery and delivery controls. Global recovery can send webhooks. Use `run --session ID --resume` for one child. |
| `team` | Move management and inspection to extended help. Keep peer permissions explicit. Use ordinary tasks for delegation. |

## Why import exists

[Import](../src/artifact.rs) saves the original, writes a workspace file,
loads spreadsheet tables and records undo information in one transaction
per file. [Chat](../src/chat.rs) includes recent table headings in context.
Reading a local path alone does not provide these effects.

Let the user attach a file to a task without granting access to the
directory. Reuse the existing file reader. Make persistence explicit.
Keep table conversion available on demand. Let the agent choose when
to use it. Avoid adding a command for each file format.

## Chat shortcuts

Keep session navigation, permission review, model selection, interruption
and recovery easy to find. Put memory, skills, schedules, team operations
and runtime inspection in topic help. Avoid merging `/artifacts` with
`/files`. The latter can request local access. Disambiguate `/watch`
for recurring work and delegated tasks, and `/result` versus `/results`
for scheduled and delegated results.

## Migration and open questions

1. Simplify help first. Preserve dispatch and the [caller contract](../README.md#call-walnut-from-another-agent).
2. Check existing scripts and published examples before removing any spelling.
   Never let a retired owner command fall through to a model prompt.
3. Compare fresh, continued, paused and nested calls with redirected input.
   Check output, exit status, grants, budget accounting and workspace changes.

External script usage is unknown. Which compatibility aliases can safely retire?
