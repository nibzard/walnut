(module
  (import "wasi_snapshot_preview1" "path_remove_directory" (func $rmdir (param i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 1050) "out/deep")
  (func (export "run") (result i64)
    (i64.extend_i32_u (call $rmdir (i32.const 3) (i32.const 1050) (i32.const 8)))))
