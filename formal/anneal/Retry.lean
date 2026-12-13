module
prelude
public import Trusted.MirSemantics

@[expose] public section
namespace Spec
open Trusted.MirAst Trusted.MirSemantics

def call (sent success exhausted : Bool) : Query :=
  { args := [.bool sent, .bool success, .bool exhausted] }

def result (sent success exhausted : Bool) : TerminalOut :=
  .returned ⟨.bool (!sent && !success && !exhausted), ⟨[]⟩⟩

noncomputable def decision (program : Program) : Prop :=
  ∀ sent success exhausted : Bool,
    let entry := entryProgForBody program 0
    let query := call sent success exhausted
    let expected := result sent success exhausted
    SatisfiesPost entry query (fun out => out = expected) ∧
      (¬ Diverges entry query) ∧ Behavior entry query expected

noncomputable def specs : Specs := ⟨fun _ _ => True, decision⟩
end Spec
end
