namespace Walnut

inductive Decision where
  | apply
  | replay (id : Nat)
  | conflict

def decide (fact : String) : Option (String × Nat) → Decision
  | none => .apply
  | some (saved, id) => if saved = fact then .replay id else .conflict

theorem replay (fact : String) (id : Nat) :
    decide fact (some (fact, id)) = .replay id := by
  simp [decide]

theorem committed_never_applies (fact saved : String) (id : Nat) :
    decide fact (some (saved, id)) ≠ .apply := by
  by_cases h : saved = fact <;> simp [decide, h]

end Walnut
