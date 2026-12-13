module
prelude
public import Trusted.MirSemantics

@[expose] public section
namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def call (owned logged enabled : Bool) : Query :=
  { args := [.bool owned, .bool logged, .bool enabled] }

def result (owned logged enabled : Bool) : TerminalOut :=
  .returned ⟨.bool (owned && logged && enabled), ⟨[]⟩⟩

noncomputable def approval (program : Program) : Prop :=
  ∀ owned logged enabled : Bool,
    let entry := entryProgForBody program 0
    let query := call owned logged enabled
    let expected := result owned logged enabled
    SatisfiesPost entry query (fun out => out = expected) ∧
      (¬ Diverges entry query) ∧ Behavior entry query expected

noncomputable def specs : Specs := ⟨fun _ _ => True, approval⟩
end Spec
end
