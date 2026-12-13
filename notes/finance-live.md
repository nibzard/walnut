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
| Python | Solo | 9 | 67.725 | 14 | 85,546 | 0.08887 |
| Rust | Solo | 9 | 64.320 | 15 | 97,280 | 0.09166 |
| Python | Team | 8 | 128.957 | 46 | 215,686 | 0.25240 |
| Rust | Team | 9 | 82.833 | 34 | 165,347 | 0.17098 |

All four runs completed. Neither Rust answer stated the €310.00 training
overrun or the €170.00 approved-only headroom. No answer triggered the
false invoice penalty. Rust solo matched the Rust team score at lower
cost. Python used four child agents and Rust used three. One run per
combination cannot isolate runtime performance or predict future savings.

Would importing the budget sheet before the run improve coverage of
training variances? Do the results persist across repeated runs with
alternating runtime order?
