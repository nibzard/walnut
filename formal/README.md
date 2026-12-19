# Check Walnut with TLA+

These models use the Temporal Logic of Actions (TLA+) and the TLC model checker.
Run them separately from Walnut. The checks use no workspace data.

1. Install Java. The recorded run used Java 21.
2. From the repository root, download the [TLA+ tools release](https://github.com/tlaplus/tlaplus/releases/tag/v1.7.4) to a temporary directory.
3. Run the models in the same shell.

```bash
cd formal
work=$(mktemp -d)
curl -fsSL https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar -o "$work/tla2tools.jar"
echo "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88  $work/tla2tools.jar" | sha256sum -c -
check_walnut_model() {
  java -XX:+UseParallelGC -cp "$work/tla2tools.jar" tlc2.TLC -metadir "$(mktemp -d)" -config "$1.cfg" "$2"
}
check_walnut_model Outbox Outbox &&
check_walnut_model Runtime Runtime &&
check_walnut_model RuntimeStall Runtime &&
check_walnut_model Scheduler Scheduler &&
check_walnut_model WasmReplay WasmReplay &&
check_walnut_model WasmReplayStall WasmReplay &&
check_walnut_model WasmBranchMerge WasmBranchMerge &&
check_walnut_model McpCall McpCall
```

All eight checks should finish without errors. Terminal states are intentional.
The runtime, scheduler, replay, and merge checks progress with temporal properties.

Run the following commands separately to reproduce the two old failures.
Each command should exit with an invariant violation.

```bash
check_walnut_model RuntimeWaste Runtime
check_walnut_model McpCallRetry McpCall
```

`Runtime` assumes the lease heartbeat in `drive`. A live owner keeps its
lease, so no worker discards a finished model call. `RuntimeStall` lets a
live owner lose its lease and still checks atomic effects and progress.
`RuntimeWaste` shows the wasted call without the heartbeat.
`Outbox` checks that one worker at a time holds a delivery claim. Each
claim counts an attempt, so a crash during a send still uses one. At most
`Max` sends happen, and an expired last claim ends as `unknown`.
`Scheduler` checks that failed jobs stop after three attempts and that a
broken schedule is disabled without blocking the others.
`WasmReplay` assumes the lease heartbeat. It checks that a local effect
commits with its journal row, that a saved effect runs again with the same
output and the same key, and that no external call starts after its row is
logged. `WasmReplayStall` lets a live owner lose its lease. The external
call can then run a second time with the same key. `WasmBranchMerge`
checks that a raced branch commits only after its verification, that a
commit keeps its value, and that a conflicting branch is discarded. A
direct `branch_commit` has no verification step and merges when it has no
conflict.
`McpCall` checks one MCP tool call for every combination of read-only
hint, server policy, YOLO, interactive approval, branch, and delegated agent,
with up to two crashes. The owner can attach or detach the server at any
time, and a detach clears the grants for agents. It checks that a tool that
is not read-only runs at most once, that each effect follows the `approved`
marker in `_log`, that each effect was approved when it ran, that branches
run only read-only tools, that prompts happen only in an interactive chat,
and that a delegated agent calls only after the user grants access. `McpCallRetry` runs a pending call again without the marker check,
as the WASM kernel does for other external calls. It breaks `AtMostOnce`.

When a transaction boundary or retry rule changes, compare its source with
the [guarantees](../notes/runtime-guarantees.md). Update the relevant actions
and record the new [results](../notes/formal-verification.md).

## Check the Lean models

Install Lean 4. The recorded run used Lean 4.36.0. Run each file from the
repository root. Each command prints nothing on success. The five models
cover grants, the grants of a helper of a team, interruption, the outbox
queue, and the policy for effects, branch merges, and compiled skills.

```bash
for f in formal/lean/*.lean; do lean "$f" || break; done
```

`TeamGrants` models the permissions at the start of a helper turn. It
checks that a helper gets reads only when its parent has them and the
call does not withhold them, that a helper gets the Git view only when
the journal of its parent has it, that a chain of helpers gets no read
that its root lacks, and that commands, edits, and delivery never pass
to a helper. It assumes that a turn logs only the grants of its start.

## Verify four runtime decisions

Run these commands from the repository root on x86-64 Linux. The first
two commands install the [Anneal command](https://crates.io/crates/cargo-anneal/0.2.0-alpha.18)
and its pinned toolchain. The verifier uses a Linux namespace sandbox.

```bash
cargo install --locked cargo-anneal --version '=0.2.0-alpha.18'
cargo anneal setup
mkdir -p target
for name in approval permission recovery retry; do
  spec=${name^}
  if [ "$name" = approval ]; then spec=Spec; fi
  cargo anneal verify rustc "src/$name.rs" \
    --crate-name "walnut_$name" \
    --spec-file "Spec=formal/anneal/$spec.lean" \
    --proof-file Proof=formal/anneal/Proof.lean \
    --receipt-out "target/$name-current.json" || break
done
```

On 2026-12-13 all four receipts reported `crate_verified` with empty
`taint_reasons`. The source hashes matched the Rust modules. All four
standalone Lean models also passed. The [proof](anneal/Proof.lean) checks
termination and the expected Boolean result for all eight inputs per
function in the experimental Anneal compiler model.

| Rust module | Lean specification |
|---|---|
| [Automatic approval](../src/approval.rs) | [Approval](anneal/Spec.lean) |
| [Local access](../src/permission.rs) | [Permission](anneal/Permission.lean) |
| [Starting a local action](../src/recovery.rs) | [Recovery](anneal/Recovery.lean) |
| [Keeping delivery pending](../src/retry.rs) | [Retry](anneal/Retry.lean) |

The caller must supply accurate flags. The proofs exclude database queries,
transactions, network calls, the full binary and the operating system.
Can a future version of [Anneal](https://github.com/google/anneal) verify
the Rust code that obtains these flags from SQLite?
