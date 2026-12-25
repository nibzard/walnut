# Walnut knowledge

This folder follows [OAK-0001 v0.5.2](https://oakspec.dev/oak-0001.txt).

- [Walnut in two pictures](architecture.md)
- [Run a team of Walnuts](teams.md)
- [Isolated benchmarks](../benchmark/README.md)
- [Smoke cases](../smoke/run.py): scripted model replies, journal rows, and workspace upgrades. Run `python3 smoke/run.py`
- [How Walnut checks reusable SQL and Python calculations](../notes/futamura.md)
- [WebAssembly runtime](../notes/wasm-runtime.md): CPython in WASM, effects, branches, and compiled skills
- [MCP client](../notes/mcp-client.md): optional servers, attached for each chat
- [Code Mode for agents](../notes/code-mode.md) and how to measure it
- [Runtime decisions](topics/sqlite-runtime.md)
- [Walnut Cloud on one node](../notes/walnut-cloud-v1.md) and the [long-term vision](../notes/walnut-cloud-spec.md)
- [Project intent](projects/walnut/intent.md)
- [Research notes](../notes/sqlite-runtime.md) and [implementation learnings](../learnings.md)
- [Improvement plan](../notes/improvement-plan.md): the order of work from the lessons of 2026-12-15
- [Audit fixes and code reduction](../notes/2026-12-18-audit-fixes.md): the shared helpers of the audit of 2026-12-17, the defects that it showed, and the proofs of each change
- [Bug fixes from a workspace review](../notes/2026-12-19-review-bug-fixes.md): the authorizer for Python SQL writes, and local reads for a spawned helper
- [Gate on reversibility](../notes/2026-12-19-reversibility-gate.md): the undo of each SQL change of the model, and the grant only for a change without an inverse
- [One fork primitive](../notes/2026-12-19-one-fork-primitive.md): `delegate` with `wait: false` in the place of `spawn`, and the grants of a helper at any depth
- [SQLite access for Python](../notes/2026-12-19-python-sqlite3.md): the package `sqlite3` over the effect `db_query`, typed values, the ceilings, the differences from CPython, and a comparison with `walnut.query` after the merge of `main`
- [Complete inputs for Python programs](../notes/2026-12-19-complete-inputs.md): typed rows from `walnut.query`, a pasted file as a file block, and the measurements of each change
- [Providers with an OpenAI-compatible API](../notes/openai-compatible-providers.md): named providers, the Responses-only decision, and the Z.ai endpoints and terms
- [Fixes from the code review of 2026-12-25](../notes/2026-12-25-code-review-fixes.md): 15 defects in `lua_map`, the Python daemon, MCP sign-in, retries, and swarms, with a smoke case for each

Start here to find context. Read records as history, references as current
understanding, and specs as intended behavior. Verify current state in its
source. Use a spec only when the current request covers it. Skip revoked
notes and follow replacement links from superseded notes.
