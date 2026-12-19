(module
  (func (export "dbl") (param i64) (result i64) (i64.mul (local.get 0) (i64.const 2)))
  (func (export "add") (param i64 i64) (result i64) (i64.add (local.get 0) (local.get 1)))
  (func (export "half") (param f64) (result f64) (f64.div (local.get 0) (f64.const 2)))
  (func (export "sq") (param i32) (result i32) (i32.mul (local.get 0) (local.get 0)))
  (func (export "seven") (result i64) (i64.const 7))
  (func (export "eight") (result i32) (i32.const 8)))
