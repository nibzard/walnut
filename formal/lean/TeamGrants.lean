namespace Walnut.TeamGrants

inductive Perm where
  | reads
  | repository
  | destructive
  | commands
  | edits
  | delivery
  deriving DecidableEq

structure Turn where
  start : Perm → Bool
  logged : Perm → Bool

def Honest (t : Turn) : Prop := ∀ p, t.logged p = true → t.start p = true

def rootRow (parent : Turn) (withhold : Bool) : Bool :=
  parent.start .reads && !withhold

def child (parent : Turn) (withhold rootDestructive : Bool) (p : Perm) : Bool :=
  let row := rootRow parent withhold
  (row && decide (p = .reads))
    || (row && parent.logged .repository && decide (p = .repository))
    || (rootDestructive && decide (p = .destructive))

inductive Tree where
  | root (t : Turn)
  | helper (parent : Tree) (withhold : Bool) (rootDestructive : Bool) (own : Perm → Bool)

def turn : Tree → Turn
  | .root t => t
  | .helper parent withhold rootDestructive own =>
      ⟨fun p => child (turn parent) withhold rootDestructive p, own⟩

def HonestTree : Tree → Prop
  | .root _ => True
  | .helper parent _ _ _ => HonestTree parent ∧ Honest (turn parent)

def origin : Tree → Turn
  | .root t => t
  | .helper parent _ _ _ => origin parent

def inherited (p : Perm) : Bool :=
  decide (p = .reads) || decide (p = .repository)

theorem child_reads_need_an_unwithheld_grant (parent : Turn) (w r : Bool) (p : Perm)
    (hp : p = .reads ∨ p = .repository) (h : child parent w r p = true) :
    parent.start .reads = true ∧ w = false := by
  cases hp with
  | inl hl => subst hl; simpa [child, rootRow] using h
  | inr hr =>
      subst hr
      have top : (parent.start .reads = true ∧ w = false) ∧ parent.logged .repository = true := by
        simpa [child, rootRow] using h
      exact top.1

theorem child_gets_no_new_read (parent : Turn) (w r : Bool) (p : Perm)
    (honest : Honest parent) (hp : inherited p = true) (h : child parent w r p = true) :
    parent.start p = true := by
  cases p with
  | reads => have := (child_reads_need_an_unwithheld_grant parent w r .reads (Or.inl rfl) h).1; simpa using this
  | repository =>
      have top : (parent.start .reads = true ∧ w = false) ∧ parent.logged .repository = true := by
        simpa [child, rootRow] using h
      exact honest .repository top.2
  | destructive => simp [inherited] at hp
  | commands => simp [inherited] at hp
  | edits => simp [inherited] at hp
  | delivery => simp [inherited] at hp

theorem child_gets_no_action_grant (parent : Turn) (w r : Bool) :
    child parent w r .commands = false ∧ child parent w r .edits = false ∧
      child parent w r .delivery = false := by
  simp [child]

theorem destructive_needs_the_root (parent : Turn) (w r : Bool)
    (h : child parent w r .destructive = true) : r = true := by
  simpa [child, rootRow] using h

theorem reads_come_from_the_root (t : Tree) (ok : HonestTree t) (p : Perm)
    (hp : inherited p = true) (h : (turn t).start p = true) : (origin t).start p = true := by
  induction t with
  | root t => exact h
  | helper parent w r own ih =>
      refine ih ok.1 ?_
      exact child_gets_no_new_read (turn parent) w r p ok.2 hp (by simpa [turn] using h)

end Walnut.TeamGrants
