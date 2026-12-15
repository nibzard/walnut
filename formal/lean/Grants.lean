namespace Walnut.Grants

inductive Perm where
  | files
  | repository
  | review
  | yolo
  | ask
  | destructive
  | delivery
  deriving DecidableEq

inductive Owner where
  | none
  | child
  | chat (ask : Bool)
  deriving DecidableEq

def owned : Owner → Bool
  | .none => false
  | _ => true

def interactive : Owner → Bool
  | .chat true => true
  | _ => false

def turnOnly (p : Perm) : Bool :=
  decide (p = .files) || decide (p = .repository) || decide (p = .review) || decide (p = .yolo) || decide (p = .ask)

def grants (logged : Perm → Bool) (owner : Owner) (processYolo : Bool) (p : Perm) : Bool :=
  let kept :=
    if !owned owner then logged p && !turnOnly p
    else if logged .yolo && processYolo then logged p || decide (p = .destructive)
    else logged p && !decide (p = .yolo)
  kept || (interactive owner && decide (p = .ask))

theorem unowned_turns_lose_turn_grants (logged : Perm → Bool) (y : Bool) (p : Perm)
    (h : turnOnly p = true) : grants logged .none y p = false := by
  simp [grants, owned, interactive, h]

theorem yolo_needs_this_process (logged : Perm → Bool) (o : Owner) (y : Bool)
    (h : grants logged o y .yolo = true) : y = true := by
  cases y <;> cases o <;> simp_all [grants, owned, interactive, turnOnly]

theorem destructive_has_a_source (logged : Perm → Bool) (o : Owner) (y : Bool)
    (h : grants logged o y .destructive = true) :
    logged .destructive = true ∨ (logged .yolo = true ∧ y = true ∧ owned o = true) := by
  cases o <;> cases y <;> cases hy : logged .yolo <;> cases hd : logged .destructive <;>
    simp_all [grants, owned, interactive, turnOnly]

theorem only_chat_adds_ask (logged : Perm → Bool) (o : Owner) (y : Bool)
    (h : grants logged o y .ask = true) :
    o = .chat true ∨ (logged .ask = true ∧ owned o = true) := by
  cases o with
  | none => simp_all [grants, owned, interactive, turnOnly]
  | child => simp_all [grants, owned, interactive]
  | chat a => cases a <;> simp_all [grants, owned, interactive]

theorem no_other_new_grants (logged : Perm → Bool) (o : Owner) (y : Bool) (p : Perm)
    (h : grants logged o y p = true) :
    logged p = true ∨ p = .destructive ∨ p = .ask := by
  cases p <;> cases o <;> cases y <;> cases hp : logged .yolo <;>
    simp_all [grants, owned, interactive, turnOnly]

end Walnut.Grants
