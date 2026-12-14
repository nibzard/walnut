# Walnut — Codebase review

I assembled **five independent review agents**, each responsible for a different subsystem of Walnut. I then consolidated their findings, inspected the relevant source code, checked for dead and orphaned code, and ran compiler and static analysis checks.

**Repository:** `/home/agent/wal`  
**Version:** `0.2.0`  
**Commit:** `44ecd39` + existing uncommitted changes  
**Mode:** Read-only review. No source files modified.

---

## 1. Executive summary

Walnut's architecture is generally coherent. The biggest problems are not obvious dead code or unnecessary modules. They are **correctness issues at the boundaries between subsystems**.

Particularly:

- SQLite transactions and undo.
- Virtual filesystem synchronization.
- Isolated agents and the main workspace.
- Python semantics and compiled WASM.
- MCP execution and replay.
- Model responses and execution lifecycle.

### Findings

| Severity | Count | Description |
|---|---:|---|
| 🔴 Critical | 3 | Potential silent data loss |
| 🟠 High | 7 | Incorrect execution, results or lifecycle management |
| 🟡 Medium | 5 | Reliability and consistency problems |
| 🔵 Maintenance | 22 | Clippy warnings |
| ⚪ Confirmed dead production modules | 0 | None established by the checks performed |

**15 substantive findings across five independent reviews.**

These are predominantly high-confidence source-level findings. I independently reproduced selected underlying SQLite behaviors, but not every failure end-to-end.

My recommendation is to prioritize correctness before expanding Walnut's capabilities further.

---

## 2. How the review was organized

After examining the repository structure, project instructions, Rust modules and embedded SQL, I divided Walnut into logical responsibilities.

```text
                     User
                      │
              CLI / Chat / Terminal
                      │
              Model orchestration
                      │
              Runtime / Turn loop
                      │
      ┌───────────────┼────────────────┐
      │               │                │
    Tools          Skills           Agents
      │               │                │
 ┌────┼────┐       Replay          Scheduling
 │    │    │          │                │
SQL Python MCP   WASM compiler     Isolation
 │    │    │          │                │
 └────┴────┴──────────┴────────────────┘
                      │
              SQLite workspace
                      │
          Journal / Recovery / Undo
```

### Review team

| Agent | Responsibility | Status |
|---|---|---|
| `walnut-22` | Persistence, migrations, recovery, undo | ✅ Completed |
| `walnut-23` | Team execution, scheduling, workers, dependencies | ✅ Completed |
| `walnut-24` | Model lifecycle, history, compaction, retries, chat | ✅ Completed |
| `walnut-25` | Python, WASM runtime, virtual filesystem, MCP | ✅ Completed |
| `walnut-26` | Skill learning, replay, compilation, routing | ✅ Completed |
| Myself | Cross-system verification, dead code, build, prioritization | ✅ Completed |

Each agent was instructed to trace callers, consider counterexamples, identify concrete failures, and avoid speculative architectural complaints.

---

# 3. Critical findings

These are the three problems I would address first.

## 🔴 BUG-01 — Recursive deletion can delete unrelated files

**Location:** [src/wasm/vfs.rs:122–157](src/wasm/vfs.rs#L122)

Walnut's virtual filesystem uses SQLite `LIKE` expressions to identify descendants of directories.

The implementation builds a pattern equivalent to:

```rust
let like_pat = format!("{path}/%");
```

And executes:

```sql
DELETE FROM fs_entries
WHERE path = ?1 OR path LIKE ?2
```

The problem is that `_` and `%` have special meanings in SQL pattern matching.

### Example

Imagine the workspace contains:

```text
/report_1/data.csv
/reportA1/data.csv
/reportB1/data.csv
```

The user deletes:

```text
/report_1
```

Walnut generates:

```sql
LIKE '/report_1/%'
```

All three paths match.

I independently confirmed the underlying SQLite behavior:

```sql
SELECT '/reportA1/data.csv' LIKE '/report_1/%';
```

Result:

```text
1
```

### Impact

- Deletion of unrelated files.
- Incorrect directory listings.
- Incorrect directory-empty checks.
- Unexpected changes during Python workspace synchronization.

### Recommended fix

Use literal, case-sensitive prefix comparison with explicit directory boundaries.

Centralize descendant matching in one implementation so that listing, deletion and synchronization cannot disagree.

**Priority: Immediate. Confidence: High.**

---

## 🔴 BUG-02 — Undo can destroy newer changes

**Locations:** [src/owner.rs:72–85](src/owner.rs#L72), [src/undo.rs:114–133](src/undo.rs#L114)

Walnut records inverse SQL operations for later undo.

For an inserted row, the inverse is effectively:

```sql
DELETE FROM expenses WHERE rowid = 42;
```

However, it does not establish that the row still contains the state produced by the original operation.

### Example

| Turn | Operation |
|---|---|
| 100 | Insert an expense for €100 |
| 101 | Correct the expense to €250 |
| 102 | Attach additional information |
| 103 | Undo turn 100 |

The undo operation can delete the entire row, including the changes made by turns 101 and 102.

Similarly, undoing an older update can overwrite newer values.

Reused rowids can make this even more dangerous by targeting unrelated records.

### Why transactions don't solve this

The undo transaction is atomic. But atomicity does not establish that the operation is still valid.

Walnut is missing conflict detection.

### Recommended fix

Store enough information to verify the expected post-operation state before applying an inverse.

```text
Record previous state
        ↓
Apply mutation
        ↓
Record expected resulting state
        ↓
Undo requested
        ↓
Compare current state with expected state
        ↓
Match → reverse
Conflict → refuse and explain
```

The existing isolated-branch merge machinery may provide a useful model.

**Priority: Immediate. Confidence: High.**

---

## 🔴 BUG-03 — Python workspace synchronization can lose newly created files

**Locations:** [src/wasm/vfs.rs:48–68](src/wasm/vfs.rs#L48), [339–358](src/wasm/vfs.rs#L339), [414–424](src/wasm/vfs.rs#L414), [src/wasm/cpython.rs:1538–1545](src/wasm/cpython.rs#L1538)

The workspace synchronization implementation applies writes before deletions.

This creates a problem when an existing file is replaced with a directory.

### Example

Initial workspace:

```text
/workspace/report
```

Python executes:

```python
from pathlib import Path

p = Path("/workspace/report")

p.unlink()
p.mkdir()

(p / "summary.csv").write_text("hello")
```

Expected result:

```text
/workspace/report/
    summary.csv
```

But the generated workspace difference includes:

```text
WRITE  /report/summary.csv
DELETE /report
```

The current implementation applies the write, then recursively deletes `/report`.

The newly created file disappears.

### Recommended fix

- Represent directory changes explicitly.
- Validate parent entry types.
- Apply conflicting removals before dependent writes.
- Verify the resulting filesystem against the intended final state.

**Priority: Immediate. Confidence: High.**

---

# 4. Multi-agent and scheduling problems

**Reviewer:** `walnut-23`

This subsystem deserves considerable attention because Walnut is increasingly dependent on delegated execution.

The common issue is that isolated execution has two sources of state:

1. The isolated branch database.
2. The main workspace database.

The runtime does not always reconcile them correctly.

## 🟠 BUG-04 — Paused isolated agents can be marked as completed

**Locations:** [src/team.rs:981–1019](src/team.rs#L981), [src/runtime.rs:465–485](src/runtime.rs#L465), [src/tools.rs:172–177](src/tools.rs#L172)

Walnut permits an agent to pause using `sleep_until`.

The runtime represents this as:

```rust
Ok(None)
```

However, the isolated execution path handles completion approximately like this:

```rust
match drive_res {
    Ok(_) => {
        // Verify and merge
    }
}
```

It does not distinguish completed execution from paused execution.

### Consequences

- Partial work can be merged.
- A paused task can be marked `done`.
- A scheduled wakeup can be lost.
- Dependent agents can start prematurely.
- The recorded answer can be empty.

### Fix

Handle the outcomes explicitly:

```rust
match drive_res {
    Ok(Some(answer)) => complete(answer),
    Ok(None) => pause(),
    Err(error) => fail(error),
}
```

If isolated pauses are not supported, reject them explicitly rather than treating them as successful completion.

---

## 🟠 BUG-05 — Cancelled isolated agents can still commit changes

**Locations:** [src/team.rs:439–455](src/team.rs#L439), [501–514](src/team.rs#L501), [1014–1019](src/team.rs#L1014), [src/wasm/branch.rs:377–385](src/wasm/branch.rs#L377)

Consider this sequence:

```text
Agent starts
    ↓
Workspace branch created
    ↓
User cancels agent
    ↓
Main database records cancellation
    ↓
Agent finishes inside its branch
    ↓
Branch merges into main workspace
```

The agent can still commit changes because its execution is based on a snapshot that does not reflect the cancellation.

The main task can remain marked `cancelled` even though the workspace was modified.

### Fix

Inside the merge transaction, validate:

- Current task state.
- Execution ownership.
- Cancellation status.
- Remaining budget.
- Lease validity.

The workspace merge and successful task completion should be one atomic operation.

---

## 🟠 BUG-06 — Concurrent workers can execute the same isolated task twice

**Locations:** [src/team.rs:776–782](src/team.rs#L776), [888–896](src/team.rs#L888), [941–953](src/team.rs#L941), [1093–1112](src/team.rs#L1093)

The runtime uses execution leases, but an isolated worker's lease can be acquired inside the isolated database rather than the authoritative main database.

Another worker draining the same queue may consequently see the task as runnable.

### Potential impact

- Duplicate model calls.
- Duplicate token expenditure.
- Competing branches.
- Duplicate or conflicting work.
- Unpredictable completion behavior.

### Fix

Acquire and maintain the execution lease in the main database before creating the isolated branch.

Require the same lease identity when applying results.

### Architectural recommendation

These three bugs should be addressed together.

Introduce a single authoritative task lifecycle:

```text
queued
   │
   ▼
claimed ────────► cancelled
   │
   ▼
running ────────► paused
   │                │
   │◄───────────────┘
   ▼
verifying
   │
   ▼
committing
   │
   ▼
completed
```

**The main database owns lifecycle state. The isolated branch owns proposed workspace changes.**

That separation would simplify several existing interactions.

---

# 5. Learning, replay and compilation

**Reviewer:** `walnut-26`

This is arguably the most important subsystem strategically.

Walnut's core philosophy is:

> Every recurring task is an opportunity to turn inference into computation.

That philosophy depends on computations remaining equivalent to the procedures they replace.

Two findings directly threaten that guarantee.

## 🟠 BUG-07 — Compiled Python skills can silently return incorrect arithmetic

**Locations:** [src/wasm/compile.rs:914–929](src/wasm/compile.rs#L914), [src/replay.rs:315–343](src/replay.rs#L315), [592–602](src/replay.rs#L592), [src/wasm/mod.rs:274–282](src/wasm/mod.rs#L274)

The compiler translates certain Python arithmetic expressions into native WASM integer operations.

For example:

```python
value * value
```

Can become:

```text
i64.mul
```

But Python integers have arbitrary precision. WASM `i64` arithmetic has fixed-width wrapping semantics.

### Example

```python
value = 4294967296

value * value
```

| Execution path | Result |
|---|---:|
| Python | `18446744073709551616` |
| Wrapping WASM i64 | `0` |

A skill verified against small examples can later produce incorrect results for larger inputs.

The execution path accepts successful compiled output without detecting arithmetic overflow.

### Recommended fix

Either:

1. Generate checked arithmetic and fall back to Python on overflow.
2. Compile only expressions whose intermediate ranges are proven safe.

I prefer the first approach, provided fallback preserves execution semantics.

**A slower correct answer is preferable to a faster incorrect answer.**

---

## 🟠 BUG-08 — MCP replay can falsely verify learned skills

**Locations:** [src/mcp.rs:792–803](src/mcp.rs#L792), [src/replay.rs:172–176](src/replay.rs#L172), [296–313](src/replay.rs#L296), [src/wasm/runtime.rs:363–400](src/wasm/runtime.rs#L363)

When replaying recorded MCP operations, Walnut retrieves a matching response using:

```sql
ORDER BY e.seq
LIMIT 1
```

This selects the first matching recorded response.

### Example

Suppose a procedure queries a changing data source twice:

```python
first = read_balance()
second = read_balance()

second - first
```

The original recorded results were:

```text
Call 1 → 100
Call 2 → 150
```

Correct result:

```text
50
```

Replay can instead supply:

```text
Call 1 → 100
Call 2 → 100
```

Replayed result:

```text
0
```

The bigger issue is that both the original procedure and candidate learned skill may be evaluated against this distorted history.

They can appear equivalent when they are not.

### Recommended fix

Treat recorded effects as ordered occurrences.

```text
Request A → response 1
Request A → response 2
Request B → response 3
```

Each replay execution should have an independent cursor. Exhausted or ambiguous recordings should fail verification rather than silently reuse a response.

**This is a high-priority issue for the credibility of Walnut's learning system.**

---

## 🟡 BUG-09 — Skill discovery and routing disagree about executable languages

**Locations:** [sql/skills.sql:3–10](sql/skills.sql#L3), [sql/route.sql:2–5](sql/route.sql#L2), [src/runtime.rs:287–299](src/runtime.rs#L287)

The execution runtime supports:

```text
python
cpython
sql
reads
wasm
wat
wasi
```

But routing uses a narrower classification:

```sql
s.section NOT IN ('python','sql','reads')
```

As a result, executable WASM and CPython skills can be presented as documentation or truncated source excerpts rather than executable skills.

### Impact

- Learned optimizations may not be used.
- Increased token usage.
- Unnecessary inference.
- Inconsistent skill discovery behavior.

### Fix

Define executable skill classification once and reuse it across discovery, routing and execution.

This is an opportunity to remove duplicated knowledge rather than patch another list.

---

# 6. Model lifecycle and conversation management

**Reviewer:** `walnut-24`

## 🟠 BUG-10 — Incomplete model responses can finish successfully

**Locations:** [src/model.rs:204–210](src/model.rs#L204), [src/runtime.rs:222–230](src/runtime.rs#L222), [442–457](src/runtime.rs#L442)

The model response handling checks that the output array is nonempty.

It does not adequately validate that the response actually completed successfully.

An HTTP 200 response can contain:

```json
{
  "status": "incomplete",
  "output": [
    {
      "type": "message"
    }
  ]
}
```

A reasoning-only response can also have a nonempty output array without a usable final answer.

### Impact

- Truncated answers recorded as successful.
- Empty answers accepted as completion.
- Delegated tasks incorrectly marked complete.
- Downstream work proceeding with missing information.

### Fix

Validate response-level completion before accepting the output.

Explicitly distinguish:

```text
Completed
Incomplete
Refused
Failed
Tool call pending
```

Do not allow empty terminal output to become successful completion without an intentional reason.

---

## 🟠 BUG-11 — Ctrl+C can leave model retries running

**Locations:** [src/model.rs:56–113](src/model.rs#L56), [src/chat.rs:988–989](src/chat.rs#L988), [src/runtime.rs:477–485](src/runtime.rs#L477)

Model requests run on a separate thread.

When the user interrupts the operation, the caller can return an interruption error while the underlying request thread continues independently.

That thread may continue retrying.

### Impact

- Requests issued after cancellation.
- Unnecessary API expenditure.
- Overlap with resumed operations.
- Resource consumption invisible to the user.

The abandoned thread cannot directly journal its eventual answer through the dropped receiver, but network activity can continue.

### Fix

Use a request-scoped cancellation token that:

- Survives changes to global interrupt state.
- Is checked before every attempt.
- Interrupts retry backoff.
- Cancels in-flight transport where supported.

Cancellation should be a property of the execution, not just the terminal interface.

---

## 🟡 BUG-12 — Context compaction can discard unread team messages

**Locations:** [src/model.rs:141–151](src/model.rs#L141), [268–297](src/model.rs#L268), [src/team.rs:1190–1211](src/team.rs#L1190), [sql/history.sql:1–19](sql/history.sql#L1)

The compaction logic assumes that the last history entry is the current user request.

This assumption can become false when a team message arrives during turn initialization.

### Failure sequence

```text
User request arrives
    ↓
Team message arrives
    ↓
Message marked as seen
    ↓
Compaction removes last history item
    ↓
Team message excluded from summary
    ↓
History boundary advances
    ↓
Only user request restored
```

The message remains in the raw journal but may never reach the model.

### Fix

Select messages by stable identity and type, not by position.

Separate:

- Current user request.
- Unconsumed team messages.
- Historical conversation.
- Active tool interactions.

Only compact material that has actually been consumed.

---

# 7. Persistence and undo reliability

**Reviewer:** `walnut-22`

In addition to the critical undo conflict issue, two more problems were identified.

## 🟡 BUG-13 — `WITHOUT ROWID` tables silently escape undo tracking

**Locations:** [src/undo.rs:63–101](src/undo.rs#L63), [src/sandbox.rs:393–396](src/sandbox.rs#L393), [425–435](src/sandbox.rs#L425)

The undo implementation has an early return for tables without a SQLite rowid.

```rust
if without {
    return Ok(());
}
```

These tables can be modified without inverse-recording triggers being installed.

### Impact

A turn touching multiple tables can be only partially undone.

```text
Normal table       → reversed
WITHOUT ROWID      → unchanged
```

The user may believe the entire operation has been reversed.

### Fix

Support inverses based on declared primary keys, including composite keys.

Until that is implemented, refuse unsupported reversible operations or explicitly mark them as non-undoable.

The similar early return when all available rowid aliases are shadowed by declared columns also deserves attention.

---

## 🟡 BUG-14 — Valid multirow changes can produce invalid undo sequences

**Locations:** [src/store.rs:219](src/store.rs#L219), [src/undo.rs:120–133](src/undo.rs#L120), [src/owner.rs:73–84](src/owner.rs#L73)

Consider a self-referencing table:

```sql
CREATE TABLE t (
    id INTEGER PRIMARY KEY,
    parent INTEGER REFERENCES t(id)
);
```

A valid operation:

```sql
INSERT INTO t VALUES
    (1, 2),
    (2, NULL);
```

The full insert succeeds because the parent exists when the statement completes.

Undo reverses the individual row operations separately.

It may first execute:

```sql
DELETE FROM t WHERE id = 2;
```

But row 1 still references row 2.

SQLite rejects the operation.

I reproduced the underlying behavior in an independent in-memory SQLite database:

```text
FOREIGN KEY constraint failed
```

### Fix

Evaluate deferring foreign-key checks for the complete undo transaction, with final integrity validation before commit.

The undo system should reverse a logical transaction, not merely execute a collection of individually reversed statements.

---

# 8. MCP integration

**Reviewer:** `walnut-25`

## 🟡 BUG-15 — MCP tool failures can be recorded as successes

**Locations:** [src/mcp.rs:616–619](src/mcp.rs#L616), [652–697](src/mcp.rs#L652), [src/tools.rs:133–149](src/tools.rs#L133), [537–543](src/tools.rs#L537)

MCP distinguishes between transport success and tool execution success.

A server can return a valid protocol response containing:

```json
{
  "isError": true,
  "content": [
    {
      "type": "text",
      "text": "Query failed"
    }
  ]
}
```

The direct tool-dispatch path can convert this into a successful Rust string containing an error message.

As a result, internal success tracking can disagree with the actual tool outcome.

### Impact

- Incorrect execution metrics.
- Misleading skill success rates.
- Failed operations treated as successful.
- Potentially unreliable learning decisions.

### Fix

Preserve three distinct outcomes:

```text
Transport failure
Tool execution failure
Tool execution success
```

Retain the diagnostic response in all cases, but propagate the correct execution status.

The raw Python MCP interface may intentionally expose structured error responses, so that behavior should be considered separately.

---

# 9. Dead code and orphan code review

I performed additional checks independently because functional review agents naturally prioritize execution bugs over unused implementation.

## 9.1 Rust compiler analysis

Executed:

```bash
cargo check --offline --locked --all-features
```

Result:

```text
Finished dev profile
Exit 0
```

No compiler-reported dead-code warnings appeared in this configuration.

I also checked for explicit `dead_code` suppressions in the Rust source and did not find any.

## 9.2 Clippy

Executed:

```bash
cargo clippy --locked --offline --all-features
```

Result:

```text
22 warnings
7 automatically applicable suggestions
0 compilation errors
```

Examples:

| Location | Problem |
|---|---|
| [src/mcp.rs:35](src/mcp.rs#L35) | Complex type |
| [src/mcp.rs:274](src/mcp.rs#L274) | Complex type |
| [src/mcp.rs:955](src/mcp.rs#L955) | Complex type |
| [src/mcp.rs:1553](src/mcp.rs#L1553) | Unnecessary clone |
| [src/replay.rs:536](src/replay.rs#L536) | Complex type |
| [src/replay.rs:685](src/replay.rs#L685) | Complex type |
| [src/team.rs:989](src/team.rs#L989) | Unnecessary reference |
| [src/team.rs:1023](src/team.rs#L1023) | Unnecessary reference |
| [src/tls.rs:5](src/tls.rs#L5) | Complex type |
| [src/wasm/branch.rs:190](src/wasm/branch.rs#L190) | Complex type |
| [src/wasm/branch.rs:664](src/wasm/branch.rs#L664) | Simplifiable sorting |
| [src/wasm/compile.rs:198](src/wasm/compile.rs#L198) | Simplifiable control flow |
| [src/wasm/udf.rs:321](src/wasm/udf.rs#L321) | Unnecessary borrow |
| [src/wasm/mod.rs:37](src/wasm/mod.rs#L37) | Complex type |

These are maintenance issues rather than evidence of functional failures.

I would address the mechanical warnings separately from the correctness fixes.

## 9.3 Legacy Python directories

The repository still contains local directories associated with its earlier Python implementation:

```text
walnut/
    __pycache__/

tests/
    __pycache__/

walnut.egg-info/
```

The repository scan found no Git-tracked files under these paths.

**Classification:** Local residue, not active production code.

These are cleanup candidates after checking that no local workflow depends on them.

## 9.4 Embedded SQL files

I checked SQL assets against Rust source references.

Every file in `sql/` had a corresponding filename reference in the Rust source.

**No clearly orphaned SQL file was identified.**

That does not prove every execution path is reachable, but there is no obvious abandoned SQL asset to remove.

## 9.5 Database objects

Several database objects initially looked suspicious because of their low number of references.

| Object | Finding | Recommendation |
|---|---|---|
| `_team_identity` | Used by peer identity | Keep |
| `_executions` | Used by other views and sandbox exposure | Keep |
| `_legacy_skills` | Written by migration; no ordinary reader found | Review retention policy |

### `_legacy_skills`

**Locations:** [sql/schema.sql:120](sql/schema.sql#L120), [src/migration.rs:109](src/migration.rs#L109)

This appears to be archival storage for legacy skills.

It is a possible example of orphaned data rather than orphaned code.

I would not delete it automatically. First establish whether it is intended as a recovery archive, then either expose a recovery path or document its retention purpose.

## 9.6 Legacy Lua support

**Location:** [src/runtime.rs:289–298](src/runtime.rs#L289)

The active execution loop still supports translating legacy Lua into Python.

This is **not confirmed dead code**. Existing saved workspaces may still depend on it.

However, it is misplaced compatibility logic.

I would prefer:

```text
Legacy workspace
       ↓
Migration
       ↓
Current representation
       ↓
Normal runtime
```

Rather than:

```text
Every execution
       ↓
Check whether legacy translation is needed
```

Move this responsibility out of the runtime after establishing upgrade coverage for saved skills and pending calls.

---

# 10. Architectural problems behind the bugs

The most valuable outcome of this review is not the individual list of bugs. It is the recurring patterns behind them.

## Problem A — Success is overloaded

Several independent bugs originate from the same conceptual problem.

| Subsystem | What looks successful | What actually happened |
|---|---|---|
| MCP | Valid response | Tool failed |
| Model | Nonempty output | Generation incomplete |
| Team | `Ok(None)` | Execution paused |
| Compiler | WASM returned a value | Arithmetic overflowed |
| Undo | Inverse statements executed | Some changes were untracked |

These systems use different representations of success, some of which do not capture the full state of the operation.

### Recommendation

Make terminal outcomes explicit at subsystem boundaries.

Conceptually:

```rust
enum Outcome<T> {
    Completed(T),
    Paused,
    Cancelled,
    Incomplete,
    Failed(Error),
}
```

Not necessarily one universal Rust enum everywhere. The important part is that each subsystem distinguishes the states it actually supports.

Avoid letting `Ok`, an empty string, or a nonempty array implicitly mean completion.

---

## Problem B — Multiple sources of truth

The team subsystem is the clearest example.

```text
Main database
Branch database
In-memory execution state
Worker lease
Task status
```

These can disagree.

Similar issues exist in undo and workspace synchronization.

### Recommendation

Define ownership explicitly.

| State | Authoritative owner |
|---|---|
| Task status | Main SQLite database |
| Execution lease | Main SQLite database |
| Cancellation | Main SQLite database |
| Proposed isolated changes | Branch database |
| Recorded effects | Ordered journal |
| Workspace contents | Committed filesystem state |
| Skill eligibility | Shared skill metadata |

Other representations should be derived from these authorities rather than independently deciding the same facts.

---

## Problem C — Verification does not always establish equivalence

A procedure passing several historical inputs does not necessarily establish equivalence with a new implementation.

The arithmetic overflow bug and MCP replay bug demonstrate this.

Walnut needs three separate guarantees:

```text
Historical examples pass
          +
Recorded effects are faithfully replayed
          +
Execution semantics are preserved
```

The first alone is insufficient.

This matters particularly because learning and specialization are Walnut's differentiating features.

---

## Problem D — Duplicated definitions drift apart

The clearest example is executable language classification.

The same kind of drift can occur with:

- Tool execution status.
- Supported skill formats.
- Replay behavior.
- Filesystem path matching.
- Task completion.
- Migration logic.

This is where I would apply the **Bitter Lesson** to the codebase itself.

Do not add more special cases whenever two representations disagree. Remove the duplicate representation where possible.

---

# 11. Recommended implementation roadmap

I would divide the work into six focused pull requests.

| Order | PR | Priority | Findings |
|---|---|---|---|
| 1 | Workspace data integrity | 🔴 P0 | 01, 03 |
| 2 | Reliable undo | 🔴 P0 | 02, 13, 14 |
| 3 | Authoritative agent lifecycle | 🟠 P1 | 04, 05, 06 |
| 4 | Trustworthy learning and replay | 🟠 P1 | 07, 08, 09 |
| 5 | Execution outcome consistency | 🟠 P1 | 10, 11, 12, 15 |
| 6 | Simplification and cleanup | 🟡 P2 | Maintenance |

### PR 1 — Workspace data integrity

```text
src/wasm/vfs.rs
src/wasm/cpython.rs
```

Acceptance criteria:

- Literal `_` and `%` filenames behave correctly.
- Similarly named sibling directories remain untouched.
- File-to-directory conversions preserve new contents.
- Directory-to-file conversions work consistently.
- Committed workspace state matches the intended state.

### PR 2 — Reliable undo

```text
src/undo.rs
src/owner.rs
src/sandbox.rs
src/store.rs
sql/schema.sql
```

Acceptance criteria:

- Undo refuses to overwrite intervening changes.
- Unsupported operations cannot silently escape tracking.
- A complete reversal preserves database integrity.
- Existing workspace compatibility is maintained.

### PR 3 — Authoritative agent lifecycle

```text
src/team.rs
src/runtime.rs
src/wasm/branch.rs
src/schedule.rs
```

Acceptance criteria:

- Only one worker can own an execution.
- Cancellation prevents subsequent commits.
- Paused work cannot be marked complete.
- Dependencies are released only after successful completion.
- Workspace merge and task finalization are atomic.

### PR 4 — Trustworthy learning and replay

```text
src/replay.rs
src/wasm/compile.rs
src/wasm/runtime.rs
src/mcp.rs
sql/skills.sql
sql/route.sql
```

Acceptance criteria:

- Accelerated execution preserves supported Python semantics.
- Unsupported arithmetic falls back safely.
- Repeated MCP requests preserve recorded occurrence order.
- Discovery, routing and execution agree on supported skill formats.

### PR 5 — Execution outcome consistency

```text
src/model.rs
src/runtime.rs
src/chat.rs
src/mcp.rs
src/tools.rs
sql/history.sql
```

Acceptance criteria:

- Incomplete generations do not become successful answers.
- Cancelled requests stop retrying.
- Unconsumed team messages survive compaction.
- MCP tool-level errors are reflected in execution metrics.

### PR 6 — Simplification and cleanup

Address:

- Clippy warnings.
- Legacy Lua handling.
- Complex repeated types.
- Duplicate classifications.
- Local Python residue.
- Legacy data retention documentation.

This should be a separate, behavior-preserving cleanup PR rather than bundled with correctness fixes.

---

# 12. Verification and coverage

### Completed

| Check | Result |
|---|---|
| Repository structure inspection | ✅ |
| Five independent agent reviews | ✅ |
| Current working-tree inspection | ✅ |
| Rust compilation, all features | ✅ Passed |
| Clippy, all features | ⚠️ 22 warnings |
| SQL asset reference scan | ✅ |
| Rust dead-code warning check | ✅ |
| Legacy directory inspection | ✅ |
| SQLite wildcard behavior reproduction | ✅ Confirmed |
| Foreign-key undo behavior reproduction | ✅ Confirmed |
| Selected cross-agent source verification | ✅ |

### Remaining verification gaps

- Full end-to-end regression suite.
- Concurrent multi-process worker reproduction.
- Live MCP failure and replay experiments.
- Live model cancellation experiments.
- Exhaustive migration testing across historical workspaces.
- Exhaustive reachability analysis.
- Formal verification of proposed corrections.
- Dedicated review of every adapter, import format, peer interaction and delivery path.

The source scan also found no conventional `#[test]` attributes in the inspected Rust source. Walnut does have separate benchmark and formal verification infrastructure, so this should not be interpreted as having no verification whatsoever.

Given the project's instructions against adding conventional tests, I would use focused smoke fixtures, existing benchmark infrastructure and formal specifications where appropriate.

---

# 13. Final assessment

| Area | Assessment |
|---|---|
| Core architectural direction | 🟢 Strong |
| General-purpose execution model | 🟢 Strong |
| SQLite-centered design | 🟢 Strong |
| Learning and specialization concept | 🟢 Strong |
| Dead-code hygiene | 🟢 Reasonable |
| Code simplicity | 🟡 Needs attention |
| Model lifecycle | 🟡 Needs attention |
| MCP integration consistency | 🟡 Needs attention |
| Replay correctness | 🟠 Significant concerns |
| Multi-agent concurrency | 🟠 Significant concerns |
| Undo guarantees | 🔴 Immediate attention |
| Virtual filesystem integrity | 🔴 Immediate attention |

## What I would not do

- Rewrite Walnut.
- Replace SQLite.
- Introduce another orchestration framework.
- Split the application into microservices.
- Add abstraction layers simply to organize existing code.
- Delete compatibility code without checking persisted workspaces.
- Optimize inference costs before ensuring execution correctness.

## What I would do

- Make execution outcomes explicit.
- Make SQLite the authoritative owner of lifecycle state.
- Make undo conflict-aware.
- Make replay faithful.
- Make compiled execution semantically equivalent.
- Remove duplicated definitions.
- Reduce special-case behavior.

**Walnut's biggest opportunity is not adding another capability. It is making its existing capabilities trustworthy enough that users can confidently delegate increasingly important work to it.**

The codebase does not need a major rewrite. It needs a concentrated correctness and simplification pass, starting with the three potential data-loss bugs.

No source files were changed during this review.