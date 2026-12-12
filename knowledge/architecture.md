# Walnut in two pictures

The model chooses how to work. A skill is a short procedure stored in SQLite.

```text
              Model
                │
               exec
             ╱      ╲
           SQL      Lua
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
         SQL       Lua
          │         │
          └────┬────┘
             SQLite
               │
       Cheap decision model
```
