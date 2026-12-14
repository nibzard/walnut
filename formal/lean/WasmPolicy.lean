namespace Walnut.WasmPolicy

def maySqlWrite (replay readsOnly destructiveOp destructiveGrant : Bool) : Bool :=
  !replay && !readsOnly && (!destructiveOp || destructiveGrant)

def mayFsWrite (replay readsOnly : Bool) : Bool :=
  !replay && !readsOnly

def mayOutbox (replay deliveryGrant : Bool) : Bool :=
  !replay && deliveryGrant

def mayHostCall (replay localGrant ask declined : Bool) : Bool :=
  !replay && (localGrant || ask) && !declined

theorem replay_denies_all
    (readsOnly destructiveOp destructiveGrant deliveryGrant localGrant ask declined : Bool) :
    maySqlWrite true readsOnly destructiveOp destructiveGrant = false ∧
    mayFsWrite true readsOnly = false ∧
    mayOutbox true deliveryGrant = false ∧
    mayHostCall true localGrant ask declined = false := by
  simp [maySqlWrite, mayFsWrite, mayOutbox, mayHostCall]

theorem destructive_sql_requires_grant (replay readsOnly destructiveGrant : Bool)
    (h : maySqlWrite replay readsOnly true destructiveGrant = true) :
    destructiveGrant = true := by
  cases replay <;> cases readsOnly <;> cases destructiveGrant <;> simp_all [maySqlWrite]

theorem outbox_requires_delivery_grant (replay deliveryGrant : Bool)
    (h : mayOutbox replay deliveryGrant = true) :
    deliveryGrant = true := by
  cases replay <;> cases deliveryGrant <;> simp_all [mayOutbox]

theorem declined_host_call_denied (replay localGrant ask : Bool) :
    mayHostCall replay localGrant ask true = false := by
  simp [mayHostCall]

def mayMergeBranch (verified tableConflict fileConflict : Bool) : Bool :=
  verified && !tableConflict && !fileConflict

theorem conflict_blocks_merge (verified tableConflict fileConflict : Bool)
    (h : tableConflict = true ∨ fileConflict = true) :
    mayMergeBranch verified tableConflict fileConflict = false := by
  cases h with
  | inl ht => subst ht; cases verified <;> simp [mayMergeBranch]
  | inr hf => subst hf; cases verified <;> cases tableConflict <;> simp [mayMergeBranch]

theorem unverified_blocks_merge (tableConflict fileConflict : Bool) :
    mayMergeBranch false tableConflict fileConflict = false := by
  simp [mayMergeBranch]

def useAccel (schemaMatch sourceMatch parityPassed trap : Bool) : Bool :=
  schemaMatch && sourceMatch && parityPassed && !trap

theorem drift_falls_back (schemaMatch sourceMatch parityPassed trap : Bool)
    (h : schemaMatch = false ∨ sourceMatch = false ∨ parityPassed = false) :
    useAccel schemaMatch sourceMatch parityPassed trap = false := by
  rcases h with hs | hm | hp <;> subst_vars <;> simp [useAccel]

theorem trap_falls_back (schemaMatch sourceMatch parityPassed : Bool) :
    useAccel schemaMatch sourceMatch parityPassed true = false := by
  simp [useAccel]

end Walnut.WasmPolicy
