# Walnut

Follow the Bitter Lesson. Give the model general capabilities and let it
learn procedures. SQLite is the workspace, memory, and recovery mechanism.
Prefer SQL and short, editable skills to new Python workflows. Use Luna
for cheap decisions. Measure quality, latency, and usage before claiming savings.

Commit each SQLite effect with its journal result. Keep network calls outside
write transactions. Enforce permissions in the runtime. Preserve existing data.

Walnut has two runtimes that share one SQLite workspace. The Python
runtime is in `walnut/`. The native Rust runtime, `walnut-rs`, is in `src/`
and embeds the SQL and JSON files in `sql/`. Rust runs Python snippets
with Monty. Python runs Lua. Record each difference between the runtimes
in `notes/rust-parity.md`. Change shared data formats in both runtimes.

Start with `uv run walnut --help`, `cargo run --release -- --help` and
`knowledge/index.md`. Check current code against the records. Use `uv` for
Python and `cargo build --release --locked` for Rust. Run focused smoke
checks. Add no code comments, docstrings, or tests. Keep TLA+ specs and
Lean proofs under `formal/`. Keep `learnings.md` current.
