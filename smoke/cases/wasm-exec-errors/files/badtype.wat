(module
  (memory (export "memory") 1)
  (func (export "run") (result i64)
    (i64.add (i32.const 1) (i32.const 2))))
