# Live finance comparison on 2026-12-13

I ran the [finance prompt](../benchmark/finance.md) on the five example
files. The [runner](../benchmark/run.py) used the same snapshot, prompt,
models, 50-call limit and 300-second timeout for both runtimes. Only the
native binary option differed. Each runtime ran solo first and team
second. The Python reference uses Lua. Rust uses Monty. No workbook
was imported ahead of time. These runs measure the complete assistant,
including model decisions and network time.

```bash
cargo build --release --locked --features benchmark
cp target/release/walnut-rs target/walnut-bench
uv run python3 benchmark/run.py --live --case finance --modes solo team --calls 50 --timeout 300
uv run python3 benchmark/run.py --live --case finance --modes solo team --calls 50 --timeout 300 --native target/walnut-bench
cargo build --release --locked
```

- Source snapshot `683bad2f8c56f65ff73a208de8adf55d1c45129de19a85f6fe066bf1f538befb`
- Native executable `7dd09e74addc4229280d09959f7e136d0aa3b4f10781bc66bab55746ae63ea04`
- Local run IDs `20261213-081707-369ff49b` and `20261213-082740-0cc11996`

The score counts eleven pattern matches and subtracts a penalty for a
specific false invoice claim. It cannot assess every factual statement,
explanation or citation. Both Python answers included training totals
but omitted the two differences from budget. The Python team also missed
the Vienna rate pattern.

I estimated token charges from each call in the local trace using
[OpenAI standard pricing](https://developers.openai.com/api/docs/pricing).
Subtract cached input from total input before applying the first rate.
These estimates exclude other charges and discounts.

| Model | Uncached input per million | Cached input per million | Output per million |
|---|---:|---:|---:|
| gpt-6.2-sol | $2 | $0.10 | $10 |
| gpt-6-luna | $0.10 | $0.01 | $0.50 |

## Results

| Runtime | Mode | Score out of 11 | Seconds | Calls | Tokens | Estimated USD |
|---|---|---:|---:|---:|---:|---:|
| Python | Solo | 8 | 67.725 | 14 | 85,546 | 0.08887 |
| Rust | Solo | 8 | 64.320 | 15 | 97,280 | 0.09166 |
| Python | Team | 7 | 128.957 | 46 | 215,686 | 0.25240 |
| Rust | Team | 8 | 82.833 | 34 | 165,347 | 0.17098 |

I rescored the saved answers after fixing a numeric boundary error in the
[scorer](../benchmark/run.py). It previously counted €1,432.20 as a
match for €32.20. All four scores dropped by one. The original run files
retain the initial scores. No answer supplied the travel overrun.

All four runs completed. Neither Rust answer stated the €310.00 training
overrun or the €170.00 approved-only headroom. No answer triggered the
false invoice penalty. Rust solo matched the Rust team score at lower
cost. Python used four child agents and Rust used three. One run per
combination cannot isolate runtime performance or predict future savings.

Would importing the budget sheet before the run improve coverage of
training variances? Do the results persist across repeated runs with
alternating runtime order?

## Live Rust prompt comparison on 2026-12-13

I ran two [matched pairs](../benchmark/README.md#compare-live-solo-finance-trials)
in baseline, candidate, candidate, baseline order. Both binaries used
the same files, solo prompt, models, 50-call limit and 300-second timeout.
The [comparison](../benchmark/compare.py) rescored all four saved answers
with the corrected amount boundaries. All scored 8/11. All missed the
travel overrun and both training differences. No false invoice penalty applied.

| Run ID | Build | Seconds | Main calls | Total tokens | Uncached input | Tool errors |
|---|---|---:|---:|---:|---:|---:|
| 20261213-095253-90c63f5e | Baseline | 55.188 | 12 | 73,485 | 16,706 | 0 |
| 20261213-095348-6045e528 | Candidate | 68.211 | 18 | 170,071 | 26,429 | 3 |
| 20261213-095457-43a7cabc | Candidate | 54.217 | 13 | 84,547 | 19,216 | 1 |
| 20261213-095552-01d10e0d | Baseline | 55.811 | 12 | 76,470 | 17,772 | 0 |

Each trial also made two Luna calls. Neither build used direct Monty
host calls or executed a saved skill. Each baseline submitted Python
with aggregate functions. The candidate submitted one SQL aggregation
in the first run and Python in the second. Its first run included two
failed requests mentioning an unsupported `read_xlsx` operation.

The candidate used more total and uncached input tokens in both pairs.
Two pairs cannot establish a general effect. These single-turn runs
cannot evaluate history previews. The baseline digest appears above.
The candidate used the binary from the [local benchmark](local-benchmark.md).

I checked the [workbook](../examples/expenses.xlsx) directly. Its Budget
sheet gives €1,200 for training and €1,400 for travel. The runner did
not import it. The [file reader](../src/local.rs) expects text. A new
`--budget-sheet` option supplies only the category limits. Both offline
runners passed with it. Would live runs with these inputs reduce retries
and recover the three missing checks?
