# Where your information goes

A local SQLite file is **not** a local-only assistant. Use the fictional
[examples](../examples/) if you cannot share the input with a provider.
Before using a workspace, check its path with `walnut --db PATH info`.

| Action | Local record | Possible disclosure |
| --- | --- | --- |
| Import a file | Original content, spreadsheet tables, headings, workspace file and journal | The import itself is local. Later questions can include these values or excerpts. |
| Chat or run a prompt | Messages, context, calls, results, answers and usage | The configured model receives request context. It can include prior questions, schema, skills, relevant memory and tool output. |
| Route or review with Luna | Decision inputs, questions and results | A separate model request can include parts of the task, evidence or draft. |
| Save a rule | Skills, examples, query text and versions | A later request may include the procedure. Text and SQL literals may identify a person. |
| Grant local access | Permission events and tool results | Excerpts can go to the model. Commands may use account credentials and the network. |
| Delegate, research, connect tools or deliver | Tasks, evidence, responses or queued payloads | Workers, remote sources, MCP servers, peers or delivery endpoints can get inputs. Review each destination. |
| Back up, export or schedule | Copies, prompts, results and job state | Export destinations and backup services have their own policies. A running worker can make further calls. |

The [model payload](../sql/respond.sql) requests `store: false`. This is not
an offline switch or a guarantee about provider retention. Review provider
terms, endpoint settings and account policies separately. Do not paste keys
into prompts. Avoid broad grants, including `--yolo`, on untrusted files.

**For a local check** inspect or import `examples/health/sleep.csv` with `walnut import` and `walnut sql`. This path runs
owner imports and local read-only SQL. It does not start chat, research,
connect a tool server, run a worker or make a model call. `--keep` retains
the demo; it does not send a follow-up. Opening a chat and asking questions
is a separate decision.

[Retention and recovery](data-lifecycle.md) · [Sensitive-data review](sensitive-data.md) ·
[Health limits](health-safety.md) · [Permission reference](manual.md#give-extra-permissions)
