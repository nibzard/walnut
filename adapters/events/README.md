# Send events to Walnut

Run this adapter from a trusted local process. Give it a stable event ID
and one JSON document on standard input. It imports a CSV with the event
kind, ID and payload in columns `c1`, `c2` and `c3`. Use a separate database
for each trust boundary. The adapter does not authenticate a network sender.

```sh
printf '%s' '{"severity":4}' | python3 adapters/events/import_event.py --db inbox.db message.received m1
```

Preview a routine on the printed artifact ID. For example, use the query
`SELECT c2 AS id FROM input WHERE json_extract(c3,'$.severity') >= 3`.
Enable it with the pattern `message.received.csv`. Later events go to the
[worker](../../docs/manual.md#import-routines). Repeated imports of the
same ID and canonical payload produce one run per enabled rule. Changing
the payload counts as another event. Each import still saves the file.

Only send data that the workspace may retain. The adapter accepts up to
one million bytes per call. It does not open a port or start a worker.
