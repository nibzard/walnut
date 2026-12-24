# Walnut in two pictures

The model chooses how to work. A skill is a short procedure stored in SQLite.

```text
              Model
                │
               exec
             ╱      ╲
           SQL      Python
             ╲      ╱
              SQLite
                │
         Host capabilities
```

The model can delegate repeated judgments to Luna. SQLite stores the inputs
and results. The host calls Luna outside the write transaction. Python runs
on CPython in a WebAssembly sandbox. Each call to the runtime is an effect
that SQLite saves with its result. See
[Python in the sandbox](../docs/manual.md#python-in-the-sandbox) and the
[WebAssembly runtime](../notes/wasm-runtime.md).

```text
         Strong model
       plans and learns
               │
              exec
          ┌────┴────┐
         SQL       Python
          │         │
          └────┬────┘
             SQLite
               │
       Cheap decision model
```

Rust binds changing inputs to saved read queries. See [how Walnut learns](../README.md#learn-from-repeated-reads).
