# Walnut in two pictures

The model chooses how to work. A skill is a short procedure stored in SQLite.

```text
              Model
                │
               exec
             ╱      ╲
           SQL      Monty
             ╲      ╱
              SQLite
                │
         Host capabilities
```

The model can delegate repeated judgments to Luna. SQLite stores the inputs
and results. The host calls Luna outside the write transaction.

```text
         Strong model
       plans and learns
               │
              exec
          ┌────┴────┐
         SQL       Monty
          │         │
          └────┬────┘
             SQLite
               │
       Cheap decision model
```

Rust binds changing inputs to saved read queries. See [how Walnut learns](../README.md#learn-from-repeated-reads).
