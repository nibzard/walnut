---
oak:
  kind: spec
  status: current
  as_of: 2026-12-16
  sources:
    - ../../../walnut-spec.html
---
# Walnut project intent

Walnut should handle general knowledge work. It should save evidence and
deliverables so a user can inspect them later, and continue interrupted
work from the steps it already committed. SQLite is the workspace for
that work. See the [product and architecture spec](../../../walnut-spec.html)
for the current design.

## User outcomes

Help people understand their information, finish useful work and delegate
repeated responsibilities. Challenge an assumption when records conflict
or coverage is incomplete. Preserve the evidence, explain what remains
unknown and keep the user in control of sharing and schedules.

Demonstrate these outcomes with [tested fictional examples](../../../examples/README.md).
Keep domain rules in inspectable procedures, not in the general runtime.

## Principles

Every recurring task is an opportunity to turn inference into computation.
Keep the runtime general. Let each workspace learn verified, editable
procedures. Fix stable rules, bind changing inputs, and read current data.
Use Luna to select relevant skills. Fall back to the model when a skill
no longer fits. Check new procedures on previous and unseen inputs.
Verify the answer independently. Measure quality, latency, and token use
before claiming savings.

Follow the Bitter Lesson. Give the model general capabilities.
Prefer SQL and short, editable skills to new runtime workflows.
