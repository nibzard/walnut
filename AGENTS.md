# Walnut

Walnut is a Rust command-line agent. The executable `walnut` embeds the
files in `sql/` and runs Python snippets on CPython in WebAssembly (WASM).
SQLite is the workspace, memory, and recovery mechanism. Read the
[design principles](knowledge/projects/walnut/intent.md) before you change
the runtime.

## Start

1. Run `cargo run --release -- --help`.
2. Read `knowledge/index.md`. Check the current code against the records.

## Verify

Run these commands before you commit. CI runs the same commands.

```sh
cargo fmt --check
cargo clippy --release --locked --all-features -- -D warnings
cargo build --release --locked
python3 smoke/run.py
```

Prove each behavior change with a case in `smoke/cases/<name>/`. A case
scripts the model replies in `case.json` and queries the workspace in
`expect.sql`. Run `python3 smoke/run.py <name> --update` to write
`expect.txt`, then read the rows before you commit them. Copy the nearest
existing case.

## Rules

- Prefer SQL and short, editable skills to new runtime workflows.
- Commit each SQLite effect with its journal result. Keep network calls
  outside write transactions.
- Enforce permissions in the runtime. Preserve existing data.
- Add no code comments, docstrings, or Rust unit tests. Add a smoke case.
- Keep TLA+ specs and Lean proofs under `formal/`. Keep `learnings.md`
  current.
