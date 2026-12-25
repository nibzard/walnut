# Walnut

Walnut is a Rust command-line agent. The executable `walnut` embeds the
files in `sql/` and runs Python snippets on CPython in WebAssembly (WASM).
SQLite is the workspace, memory, and recovery mechanism. Read the
[design principles](knowledge/projects/walnut/intent.md) before you change
the runtime.

## Start

1. Run `cargo run --profile ci -- --help`.
2. Read `knowledge/index.md`. Check the current code against the records.

## Verify

Run these commands before you commit. CI runs the same commands. The
`ci` profile skips link-time optimization, so a rebuild takes seconds.
Use `--release` only for a release or a benchmark.

```sh
cargo fmt --check
cargo clippy --profile ci --locked -- -D warnings
cargo build --profile ci --locked
python3 smoke/run.py --bin target/ci/walnut
```

Prove each behavior change with a case in `smoke/cases/<name>/`. A case
scripts the model replies in `case.json` and queries the workspace in
`expect.sql`. Use `chat` for a turn in a terminal, as in `approve-yolo`.
Run `python3 smoke/run.py <name> --update` to write `expect.txt`, then
read the rows before you commit them. Copy the nearest existing case. A
case with `"python": true` needs the CPython runtime. The runner skips
the case where the runtime is not installed.

## Rules

- Prefer SQL and short, editable skills to new runtime workflows.
- Commit each SQLite effect with its journal result. Keep network calls
  outside write transactions.
- Enforce permissions in the runtime. Preserve existing data.
- Add no code comments, docstrings, or Rust unit tests. Add a smoke case.
- Run a binary from a worktree only with `--db PATH` or `WALNUT_DB`. A bare
  run opens `~/.walnut.db`.
- Do not write in a document what the code, `--help`, or a shipped skill
  says. Write each other fact in one place.
- Keep TLA+ specs and Lean proofs under `formal/`. Keep `learnings.md`
  current.
