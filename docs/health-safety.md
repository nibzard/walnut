# Health example boundaries

The [Ana dataset](../examples/health/) is synthetic. Use it to check record
quality and practice preparing questions, not to make decisions about a
person. This is not a validated clinical tool or emergency monitor.

- Show source dates, units, sample counts, missing dates and exclusions.
  Never turn a missing reading into zero or infer wellness from silence.
- Keep distinct units separate unless compatibility and conversion have
  been independently verified. Flag conflicting results; do not overwrite
  the original. Check every value against its source before sharing.
- Distinguish a recorded association from causation. Travel, changes in
  routine, device coverage and selection effects can change comparisons.
- Do not infer diagnoses, change medication or treatment, or interpret
  personal baselines as safety thresholds. Bring originals and questions
  to a qualified clinician. Do not rely on scheduled chat for urgent care.
- A report is a draft for review. Do not send, schedule or share it on
  someone else's behalf without explicit authorization.

Real health data needs a separate privacy, security, intended-use and
clinical review. No wearable sync, medical PDF extraction or clinical
validation is implied. See the [open requirements](sensitive-data.md).
