namespace Walnut.Interruption

inductive Phase where
  | pending
  | approved
  | recorded
  deriving DecidableEq

inductive Event where
  | rollback
  | commitSql
  | approveCommand
  | recordCommand
  deriving DecidableEq

structure State where
  phase : Phase
  sqlEffects : Nat
  commandStarts : Nat

def step (s : State) (e : Event) : State :=
  match s.phase, e with
  | .pending, .commitSql => { s with phase := .recorded, sqlEffects := s.sqlEffects + 1 }
  | .pending, .approveCommand => { s with phase := .approved, commandStarts := s.commandStarts + 1 }
  | .approved, .recordCommand => { s with phase := .recorded }
  | _, _ => s

def run (s : State) (events : List Event) : State :=
  events.foldl step s

def consistent (s : State) : Prop :=
  s.sqlEffects + s.commandStarts ≤ 1 ∧
  (s.phase = .pending → s.sqlEffects + s.commandStarts = 0) ∧
  (s.sqlEffects = 1 → s.phase = .recorded)

theorem step_preserves (s : State) (e : Event) (h : consistent s) :
    consistent (step s e) := by
  obtain ⟨phase, sql, starts⟩ := s
  cases phase <;> cases e <;> simp [consistent, step] at * <;> omega

theorem trace_preserves (events : List Event) (s : State) (h : consistent s) :
    consistent (run s events) := by
  induction events generalizing s with
  | nil => exact h
  | cons e rest ih => exact ih (step s e) (step_preserves s e h)

theorem at_most_once (events : List Event) :
    let final := run ⟨.pending, 0, 0⟩ events
    final.sqlEffects + final.commandStarts ≤ 1 :=
  (trace_preserves events _ (by simp [consistent])).1

theorem after_approval (events : List Event) (s : State) (h : s.phase ≠ .pending) :
    (run s events).commandStarts = s.commandStarts := by
  induction events generalizing s with
  | nil => rfl
  | cons e rest ih =>
    have stable : (step s e).phase ≠ .pending ∧ (step s e).commandStarts = s.commandStarts := by
      obtain ⟨phase, sql, starts⟩ := s
      cases phase <;> cases e <;> simp_all [step]
    exact (ih (step s e) stable.1).trans stable.2

theorem rollback_then_retry (n : Nat) :
    run ⟨.pending, 0, 0⟩ (List.replicate n .rollback ++ [.commitSql]) =
      ⟨.recorded, 1, 0⟩ := by
  induction n with
  | zero => rfl
  | succ n ih => simpa [run, List.replicate_succ, step] using ih

end Walnut.Interruption
