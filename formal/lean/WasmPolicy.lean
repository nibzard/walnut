namespace Walnut.WasmPolicy

def maySqlWrite (replay readsOnly irreversible destructiveGrant : Bool) : Bool :=
  !replay && !readsOnly && (!irreversible || destructiveGrant)

def mayFsWrite (replay readsOnly : Bool) : Bool :=
  !replay && !readsOnly

def mayOutbox (replay deliveryGrant : Bool) : Bool :=
  !replay && deliveryGrant

def mayHostCall (replay localGrant ask declined : Bool) : Bool :=
  !replay && (localGrant || ask) && !declined

theorem replay_denies_all
    (readsOnly irreversible destructiveGrant deliveryGrant localGrant ask declined : Bool) :
    maySqlWrite true readsOnly irreversible destructiveGrant = false ∧
    mayFsWrite true readsOnly = false ∧
    mayOutbox true deliveryGrant = false ∧
    mayHostCall true localGrant ask declined = false := by
  simp [maySqlWrite, mayFsWrite, mayOutbox, mayHostCall]

theorem irreversible_sql_requires_grant (replay readsOnly destructiveGrant : Bool)
    (h : maySqlWrite replay readsOnly true destructiveGrant = true) :
    destructiveGrant = true := by
  cases replay <;> cases readsOnly <;> cases destructiveGrant <;> simp_all [maySqlWrite]

theorem reversible_sql_needs_no_grant (replay readsOnly destructiveGrant : Bool) :
    maySqlWrite replay readsOnly false destructiveGrant = (!replay && !readsOnly) := by
  simp [maySqlWrite]

theorem outbox_requires_delivery_grant (replay deliveryGrant : Bool)
    (h : mayOutbox replay deliveryGrant = true) :
    deliveryGrant = true := by
  cases replay <;> cases deliveryGrant <;> simp_all [mayOutbox]

theorem declined_host_call_denied (replay localGrant ask : Bool) :
    mayHostCall replay localGrant ask true = false := by
  simp [mayHostCall]

def mayMergeBranch (tableConflict fileConflict : Bool) : Bool :=
  !tableConflict && !fileConflict

theorem conflict_blocks_merge (tableConflict fileConflict : Bool)
    (h : tableConflict = true ∨ fileConflict = true) :
    mayMergeBranch tableConflict fileConflict = false := by
  rcases h with ht | hf <;> simp [mayMergeBranch, *]

end Walnut.WasmPolicy
