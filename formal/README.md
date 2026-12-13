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
check_walnut_model Scheduler Scheduler
```

All three checks should finish without errors. Terminal states are intentional.
The runtime and scheduler check progress with temporal properties.

Run the following commands separately to reproduce the two old failures.
Each command should exit with an invariant violation.

```bash
check_walnut_model Legacy Outbox
check_walnut_model LegacyRetry Outbox
```

When a transaction boundary or retry rule changes, compare its source with
the [guarantees](../notes/runtime-guarantees.md). Update the relevant actions
and record the new [results](../notes/formal-verification.md).

## Check the Lean models

Install Lean 4. The recorded run used Lean 4.36.0. Run each file from the
repository root. Each command prints nothing on success.

```bash
for f in formal/lean/*.lean; do lean "$f" || break; done
```

## Verify the automatic approval decision

Run these commands from the repository root on x86-64 Linux. The first
two commands install the [Anneal command](https://crates.io/crates/cargo-anneal/0.2.0-alpha.18)
and its pinned toolchain. The verifier uses a Linux namespace sandbox.

```bash
cargo install --locked cargo-anneal --version '=0.2.0-alpha.18'
cargo anneal setup
mkdir -p target
cargo anneal verify rustc src/approval.rs \
  --crate-name walnut_approval \
  --spec-file Spec=formal/anneal/Spec.lean \
  --proof-file Proof=formal/anneal/Proof.lean \
  --receipt-out target/approval-receipt.json
```

Check the exit status and the receipt together. Expect `crate_verified`
and an empty `taint_reasons` list. Compare the source digest with
`sha256sum src/approval.rs`.

The [specification](anneal/Spec.lean) requires termination and the correct
Boolean result for every input. The [proof](anneal/Proof.lean) checks the
compiler representation of [the function](../src/approval.rs) in isolation.
Walnut includes this same file as a module. The proof assumes the caller
supplies accurate ownership, journal and process flags. It excludes the
database queries, flag parsing, full binary and operating system.
