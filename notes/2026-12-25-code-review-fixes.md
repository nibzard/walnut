# Fixes from the code review of 2026-12-25

Research date: 2026-12-25. Source: a review of the whole codebase at
`3ec64af`. The review reported 15 defects. Each fix has a smoke case. Each
case fails on the build of `3ec64af` and passes on the build with the fix.

| Defect | Behavior now | Smoke case |
|---|---|---|
| `lua_map` changed an existing table with no undo | The change is in `_undo`. A table of a different shape is refused | `lua-map-table` |
| A shorter `lua_map` run left old rows | A run replaces all rows and reports `replaced` | `lua-map-table` |
| Ctrl+C did not stop `lua_map` | No actor starts after the interrupt | `lua-map-interrupt` |
| A script ran twice when the Python daemon stopped | After the first host call, the run ends with an error | `python-daemon-dies` |
| A nested Python run waited for the daemon | One process uses the daemon for one script at a time. Other scripts use the local worker | `python-daemon-nested` |
| The MCP approval prompt cut the arguments | The prompt shows all arguments | `mcp-approve-long` |
| A file could have child paths | The write is refused | `fs-file-parent` |
| An isolated agent kept refreshed OAuth tokens in its branch | The main workspace holds the tokens | `mcp-oauth-isolated` |
| A stray request ended the MCP sign-in | Walnut waits for a callback with the correct `state` | `mcp-oauth-stray-callback`, `mcp-oauth` |
| Metadata of an issuer with a path was not found | Walnut tries the RFC 8414 address first | `mcp-oauth-issuer-path` |
| `python.cwasm` was written in place | Walnut renames a complete file over the old file | `cpython-recompile` |
| `walnut worker` retried a failing wakeup with no limit | Three attempts, after 0, 30, and 120 seconds | `worker-wakeup-limit` |
| A swarm stopped after `64 * workers` launches | The limit is 64 runs for each task | `delegate-many` |
| `/resume` discarded a finished answer | The last `model` row without a tool call is the answer | `resume-keeps-answer` |
| A short rate limit counted as a used-up plan | A wait of 60 seconds or less causes a retry | `rate-limit-retry` |

## Details

- `_wakeup_retries` is in `sql/schedule.sql`. The schema version does not
  change, because the scheduler creates its tables on first use.
- HTTP 402 and codes such as `insufficient_quota` still fail at once, also
  when the reply gives a short wait.
- An HTTP failure of the Luna review does not stop a turn. The lost answer
  occurs when an interrupt stops the review.
- A process lock prevents two OAuth refreshes at the same time in one
  process. Two processes can still send the same refresh token. The process
  that fails reads the row again and uses the new token.
- Sources: [RFC 8414, section 3.1](https://www.rfc-editor.org/rfc/rfc8414#section-3.1)
  for the metadata address, and
  [RFC 6749, section 4.1.2](https://www.rfc-editor.org/rfc/rfc6749#section-4.1.2)
  for `state` in the callback.

## Open questions

- No case covers two processes that refresh the same token.
- No case covers a branch merge that puts a file above a path that the main
  workspace added. The merge reports a conflict.
