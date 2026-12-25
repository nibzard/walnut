# Where your information goes

A local SQLite file is **not** a local-only assistant. Use the fictional
[examples](../examples/) if you cannot share an input with a provider.

| Action | What can leave your machine |
| --- | --- |
| Import a file, run `walnut sql` | Nothing. A later question can include the content |
| Ask a question | Your message, earlier turns, table headings, skills, preferences, and tool results go to the model provider |
| Route or review with Luna | Parts of the task, the evidence, and the draft go to the provider of Luna |
| Allow local access | File excerpts and command output go to the model. A command can use your accounts and the network |
| Research, call a tool server, send a webhook | The inputs go to that service |
| Schedule or start a worker | A worker can make all of these calls later |

Requests to the model set `store: false`. This is not a promise of the
provider about retention. Read its terms. Do not paste keys into prompts.

## A record has more than one copy

- **The workspace** keeps the original file, its tables, the text that
  goes to the model, the results, and the earlier text of each edited local
  file. It is not encrypted. It holds secrets as plain text.
- **Undo** reverses changes. It does not erase the journal. `/forget`
  removes a preference, not the conversation. `/new` keeps the workspace.
- **Backups** are full copies in `PATH.backups/`. Walnut also makes one
  before a restore or a fresh start.
- Exports, SQLite side files, and system backups are more copies.

No command erases all copies. Do not use Walnut where you must prove a
deletion. To retire a workspace, stop its workers, then remove the file,
its side files, its backups, and its exports.

## Health and other sensitive records

**Use synthetic health records only.** Nobody has reviewed Walnut for
clinical use, compliance, or isolation between users. A different database
file is not access control, because a command of the same user can open it.

When you work with the [synthetic records](../examples/health/):

- Show dates, units, sample counts, and missing days. A missing reading is
  not zero, and silence is not health.
- Keep different units apart, and flag a conflict. Do not overwrite the
  original.
- An association is not a cause.
- Do not infer a diagnosis or change a treatment. Take the originals and
  your questions to a clinician. Never use a scheduled chat for urgent
  care.
