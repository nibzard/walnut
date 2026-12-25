# The gate on reversibility

Decision of 2026-12-19: a change of the model needs `--allow-destructive`
only if it has no inverse. Before, the sandbox refused `UPDATE`, `DELETE`,
`DROP`, and `ALTER` by name, and the model then asked for a flag that only
a new process can give.

The sandbox reads the plan of a statement with the authorizer, writes the
inverse of each change to `_undo`, runs the statement, and compares the two.
A changed table without an inverse rolls the batch back.

## What has no inverse

- `ALTER TABLE ... DROP COLUMN`.
- A change of `sqlite_sequence` or of a shadow table.
- `DROP TABLE` on a virtual table.
- A row of an fts5 table with external content, or without content. An
  insert has an inverse if the table sets `contentless_delete=1`.
- A merge of a branch that changes the data of a virtual table.
- A regular fts5 table whose rows all read as `NULL`, or that has a column
  named `rowid`.
- A trigger of the owner that writes to an external-content table makes the
  write of its base table need the grant.

A maintenance command of fts5, such as `rebuild`, passes without an inverse
on a regular table. A merge that makes a virtual table grow also passes
without one.

## Cost

An fts5 table accepts no trigger. The inverse of an insert is a delete by
rowid (1 to 2 ms). Each other change copies the table first: 21 ms for
20,000 rows, and more for a larger table. `_undo` holds one row for each row
of a dropped table until the turn is undone.

## Two facts about SQLite

- `pragma_table_list` reads the columns of each view at its first step, not
  at the prepare. SQLite ignores a denial there and ends the statement
  without an error. The authorizer permits a read only during that step.
  SQLite 3.45.1 does this at the prepare, so test such a question on the
  bundled version.
- SQLite counts no changed rows for `CREATE`.

## Open work

- An inverse for a dropped virtual table, a dropped column, and a merge
  that makes a virtual table grow.
- Does a real model use the new freedom without damage to the data?
