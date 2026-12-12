namespace Walnut.Outbox

inductive Status where
  | pending
  | sent
  | failed
  deriving DecidableEq

structure State where
  status : Status
  attempts : Nat

def record (s : State) (ok : Bool) : State :=
  let attempts := s.attempts + 1
  let status :=
    if s.status = .sent ∨ ok = true then Status.sent
    else if attempts ≥ 5 then Status.failed
    else Status.pending
  ⟨status, attempts⟩

theorem attempts_increase (s : State) (ok : Bool) :
    (record s ok).attempts = s.attempts + 1 := rfl

theorem success_survives_late_result (s : State) (ok : Bool) :
    (record (record s true) ok).status = .sent := by
  simp [record]

theorem exhausted (s : State) (pending : s.status = .pending) (h : 4 ≤ s.attempts) :
    (record s false).status = .failed := by
  have limit : 5 ≤ s.attempts + 1 := Nat.succ_le_succ h
  simp [record, pending, limit]

theorem results_commute (s : State) (a b : Bool) :
    record (record s a) b = record (record s b) a := by
  cases a <;> cases b <;> simp [record]

end Walnut.Outbox
