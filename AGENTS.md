# Walnut

Every recurring task is an opportunity to turn inference into computation.
Keep the runtime general. Let each workspace learn verified, editable
procedures. Fix stable rules, bind changing inputs, and read current data.
Use Luna to select relevant skills. Fall back to the model when a skill
no longer fits. Check new procedures on previous and unseen inputs.
Verify the answer independently. Measure quality, latency, and token use
before claiming savings.

Follow the Bitter Lesson. Give the model general capabilities.
Prefer SQL and short, editable skills to new runtime workflows.
SQLite is the workspace, memory, and recovery mechanism.

Commit each SQLite effect with its journal result. Keep network calls outside
write transactions. Enforce permissions in the runtime. Preserve existing data.

Rust is the product. The executable `walnut` embeds files from `sql/`
and runs Python snippets on CPython in WASM. Preserve existing SQLite workspaces.

Start with `cargo run --release -- --help` and
`knowledge/index.md`. Check current code against the records. Use `uv` for
Python and `cargo build --release --locked` for Rust. Run focused smoke
checks. Add no code comments, docstrings, or tests. Keep TLA+ specs and
Lean proofs under `formal/`. Keep `learnings.md` current.
