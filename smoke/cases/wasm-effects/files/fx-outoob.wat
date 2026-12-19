(module
  (import "walnut" "effect" (func $effect (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"kind\": \"clock_now\"}")
  (func (export "run") (result i64) (local $n i32)
    (local.set $n (i32.add (local.get $n) (call $effect (i32.const 1024) (i32.const 21) (i32.const 65530) (i32.const 100))))
    (i64.extend_i32_u (local.get $n)))
)
