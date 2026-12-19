(module
  (memory (export "memory") 1)
  (func (export "alloc") (param i32) (result i32) i32.const 8)
  (func (export "run") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 8) (i64.const 32)) (i64.const 300000))))
