module
prelude
public import Trusted.MirSemantics

@[expose] public section
namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def call (localGrant ask declined : Bool) : Query :=
  { args := [.bool localGrant, .bool ask, .bool declined] }

def result (localGrant ask declined : Bool) : TerminalOut :=
  .returned ⟨.bool ((localGrant || ask) && !declined), ⟨[]⟩⟩

noncomputable def decision (program : Program) : Prop :=
  ∀ localGrant ask declined : Bool,
    let entry := entryProgForBody program 0
    let query := call localGrant ask declined
    let expected := result localGrant ask declined
    SatisfiesPost entry query (fun out => out = expected) ∧
      (¬ Diverges entry query) ∧ Behavior entry query expected

noncomputable def specs : Specs := ⟨fun _ _ => True, decision⟩
end Spec
end
