(module
  (import "wasi_snapshot_preview1" "path_create_directory" (func $mkdir (param i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "made")
  (func (export "run") (result i64)
    (i64.extend_i32_u (call $mkdir (i32.const 3) (i32.const 1024) (i32.const 4)))))
