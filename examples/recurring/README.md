# The recurring analyst

Use a fresh scratch database. These pages and counts are fictional.
The first file has two quiet cases. One page lost exactly 20 percent.
The other lost only 70 clicks.

```sh
export WALNUT_DB="$(mktemp -d)/analyst.db"
walnut import examples/recurring/sample.csv
walnut routine load traffic examples/recurring/traffic.sql
walnut routine preview traffic 1
walnut routine enable traffic 1 'week-*.csv'
walnut import examples/recurring/week-01.csv
walnut worker --once
walnut routine receipt 1
```

Expect one alert for `/docs`, which lost 201 clicks. Repeat the import
and the worker command. The worker stays quiet. Run
`walnut sql 'SELECT * FROM walnut_skill_usage'` to check the count.

To start from a conversation, attach a file and ask Walnut to save the rule
as a skill called `traffic` in the `routine` section. Review the query with
`/skill traffic`. Use `/routine preview traffic 1` and
`/routine enable traffic 1 week-*.csv`. The chat accepts a pattern without
shell quotes. Use the actual artifact number shown by `/attach`.

[How to manage a routine](../../docs/manual.md#import-routines)
