(module
  (import "walnut" "effect" (func $effect (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"kind\": \"host_call\", \"arguments\": {\"operation\": \"read_local\", \"arguments\": {\"path\": \"notes.txt\"}}}")
  (func (export "run") (result i64) (local $n i32)
    (local.set $n (i32.add (local.get $n) (call $effect (i32.const 1024) (i32.const 99) (i32.const 8192) (i32.const 4096))))
    (i64.extend_i32_u (local.get $n)))
)
