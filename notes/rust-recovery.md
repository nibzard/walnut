# Rust recovery prototype

2026-12-12

Use a disposable workspace initialized by [Walnut](../walnut/db.py).

```sh
work=$(mktemp -d)
uv run python3 -c 'from walnut.db import Store; import sys; Store(sys.argv[1]).db.close()' "$work/demo.db"
cargo run --locked -- remember "$work/demo.db" '{"key":"step-1","fact":"hello"}'
lean formal/lean/Recovery.lean
```

Repeat the Rust command to get the original receipt. The key applies to the
entire workspace. A different fact needs a new key. The receipt describes
the original insertion even if someone later removes the fact.

The [command](../src/main.rs) uses [deser](https://github.com/mitsuhiko/deser)
with the derive feature and deser-json 0.10.2. It opens an existing database
and uses a separate _rs_memory journal to avoid changing Python session history.
An immediate transaction serializes the lookup, insertion, and receipt.
Use trusted workspaces only. The command assumes the standard schema and
an intact journal. It does not run agent SQL.

Eight concurrent requests returned the same receipt. A conflicting key failed.
A second key for the same fact reported no insertion. A forced journal error
rolled back the new fact.

Lean 4.36.0 checked the [decision model](../formal/lean/Recovery.lean).
It abstracts each receipt as a natural number. Can
[Anneal](https://github.com/google/anneal) verify the Rust decision against
this model? How should Python turn recovery identify Rust operations?
