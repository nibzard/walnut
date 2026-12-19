(module
  (import "walnut" "effect" (func $effect (param i32 i32 i32 i32) (result i32)))
  (func (export "run") (result i64) (local $n i32)
    (local.set $n (i32.add (local.get $n) (call $effect (i32.const 0) (i32.const 2) (i32.const 0) (i32.const 0))))
    (i64.extend_i32_u (local.get $n)))
)
