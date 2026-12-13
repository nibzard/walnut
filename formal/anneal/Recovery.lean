module
prelude
public import Trusted.MirSemantics

@[expose] public section
namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def call (owned approved recorded : Bool) : Query :=
  { args := [.bool owned, .bool approved, .bool recorded] }

def result (owned approved recorded : Bool) : TerminalOut :=
  .returned ⟨.bool (owned && !approved && !recorded), ⟨[]⟩⟩

noncomputable def decision (program : Program) : Prop :=
  ∀ owned approved recorded : Bool,
    let entry := entryProgForBody program 0
    let query := call owned approved recorded
    let expected := result owned approved recorded
    SatisfiesPost entry query (fun out => out = expected) ∧
      (¬ Diverges entry query) ∧ Behavior entry query expected

noncomputable def specs : Specs := ⟨fun _ _ => True, decision⟩
end Spec
end
