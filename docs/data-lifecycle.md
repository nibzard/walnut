# A record can have more than one copy

1. **Source.** Import reads the supplied file. It does not move or erase it.
   An [artifact](../src/artifact.rs) stores bytes and a digest. `_inputs`
   maps spreadsheet headings to `input_*` tables. `fs_entries` and `fs_blobs`
   support a separate workspace file representation.
2. **Use.** The [schema](../sql/schema.sql) includes `_log`, `_decisions`,
   `_undo`, `_local_edits`, `walnut_memory`, `skills`, `_skill_runs`, `_proposals`, team
   records and artifacts. A derived report, literal, filename, instruction,
   model result or inverse SQL statement can retain sensitive information.
   `_local_edits` holds the earlier
   text of each local file that the model edited, until you undo the turn.
   See [decision inputs](../src/decisions.rs) and [skill snapshots](../src/tools.rs).
3. **Recovery.** Undo can reverse tracked changes, not recall an external
   message, remove the source, or guarantee that history was erased.
   `/forget ID` removes a preference, not the conversation. `/new` keeps
   the workspace. `/fresh` backs up the old database before resetting it.
4. **Copies.** [Managed backups](../src/workspace.rs) are beside the
   database, for example `project.db.backups/`. Old versions can also be
   saved before upgrades or restores. Custom snapshots, exports, SQLite
   sidecars, branch copies, terminal transcripts and system backups are not
   one retention unit. Protect them like the original.

## Check the boundary

Run `python3 smoke/run.py --bin target/ci/walnut` after
building. A synthetic filename and value are imported into A, backed up,
then undone. A no longer lists the artifact, but the owner log still names
the file. The snapshot still returns the value. A new database B has no
artifact or matching log entry. This checks logical separation for those
operations, **not** process isolation, secure deletion or provider behavior.

## Retire a workspace

Identify the exact database and list `walnut --db PATH backups`. Review
`/tasks`, stop workers, close chat sessions and stop other processes using
the database. Inventory snapshots, exports, original files, external
destinations and any retention obligations before authorized disposal.
Never remove SQLite sidecars from a live database. Apply the storage and
backup owners' approved disposal procedures. Review schedules before
restoring a snapshot: replaying old jobs can repeat external effects.

There is no verified all-copies erase operation in this workflow. Do not
use it where guaranteed deletion is required. [Readiness checklist](sensitive-data.md).
