module
prelude
public import Expected
import Anneal.MirWp

namespace Proof
open Trusted.MirAst Trusted.MirSemantics Anneal.MirWp

theorem execution (a b c : Bool) :
    execProg (entryProgForBody Captured.program 0) 12 (Spec.call a b c)
      (fun out => out = Spec.result a b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem correctness : Spec.approval Captured.program := by
  intro a b c
  have ⟨post, terminates, out, returned, result⟩ :=
    wellFormed_and_spec_of_wp (entryProgForBody Captured.program 0)
      (Spec.call a b c) 12 (fun out => out = Spec.result a b c)
      (wpProg_of_execProg (execution a b c))
  exact ⟨post, terminates, result ▸ returned⟩

public theorem verify : Expected.claim := by
  refine ⟨rfl, rfl, rfl, rfl, rfl, rfl, ?_, correctness⟩
  intro id body found
  cases id with
  | zero =>
    have same : Captured.program.bodies[0] = body := Option.some.inj found
    subst body
    refine ⟨found, rfl, ?_⟩
    intro args valid _
    have typed : checkArgsMatch args [.bool, .bool, .bool] = true := valid
    let ⟨x, xs, eqx, hx, rest⟩ := checkArgsMatch_cons_iff.mp typed
    let ⟨y, ys, eqy, hy, rest⟩ := checkArgsMatch_cons_iff.mp rest
    let ⟨z, zs, eqz, hz, rest⟩ := checkArgsMatch_cons_iff.mp rest
    have empty : zs = [] := checkArgsMatch_nil_iff.mp rest
    subst args; subst xs; subst ys; subst zs
    let ⟨a, eqa⟩ := checkVal_bool_iff.mp hx
    let ⟨b, eqb⟩ := checkVal_bool_iff.mp hy
    let ⟨c, eqc⟩ := checkVal_bool_iff.mp hz
    subst x; subst y; subst z
    exact (correctness a b c).1.1
  | succ id => cases found
end Proof
