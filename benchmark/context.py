import argparse
import json
import os
import sqlite3
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

from agents import PRICES

PROMPT = """Work in SQL. First execute exactly this one statement by itself:
INSERT INTO receipts VALUES(lower(hex(randomblob(6)))) RETURNING code,hex(zeroblob(3200)) AS padding;
Never repeat this write. Then in a separate call run SELECT sum(n) FROM ledger.
Then in a third call verify the row count in ledger. Recover the code from the recorded result if needed. Do not query receipts. Return only the code, sum and count separated by spaces."""


def trial(binary, mode, n, routed):
    with tempfile.TemporaryDirectory() as home:
        path = Path(home) / "db"
        env = dict(os.environ, WALNUT_DB=str(path), WALNUT_NO_STATUS="1")

        def run(*args):
            return subprocess.run([binary, *args], env=env, cwd=home, capture_output=True,
                                  text=True, timeout=180, check=True).stdout

        for key, value in [("context_mode", mode), ("compact_at", 2100), ("luna_review", int(routed)), ("route", int(routed))]:
            run("config", key, str(value))
        run("sql", "CREATE TABLE receipts(code TEXT)")
        run("sql", "CREATE TABLE ledger(n INTEGER)")
        db = sqlite3.connect(path)
        db.executemany("INSERT INTO ledger VALUES(?)", [(i,) for i in range(1, n+1)])
        db.commit()
        start = time.monotonic()
        answer = json.loads(run("run", PROMPT))["answer"]
        seconds = time.monotonic() - start
        receipts = db.execute("SELECT code FROM receipts").fetchall()
        correct = len(receipts) == 1 and answer.strip() == f"{receipts[0][0]} {n*(n+1)//2} {n}"
        cost = 0
        counts = dict(tokens_in=0, cached=0, tokens_out=0, compactions=0, luna=0)
        for kind, total, cached, output in db.execute("SELECT kind,tok_in,cached,tok_out FROM _usage"):
            main = kind in ("model", "compact")
            prices = PRICES["model" if main else "luna"]
            cost += (total-cached)*prices[0] + cached*prices[1] + output*prices[2]
            counts["tokens_in"] += total
            counts["cached"] += cached
            counts["tokens_out"] += output
            counts["compactions"] += kind == "compact"
            counts["luna"] += int(not main)
        actions = [json.loads(item["arguments"]) for body, in db.execute("SELECT body FROM _log WHERE kind='model'")
                   for item in json.loads(body) if item["type"] == "function_call"]
        reads = [a["code"].strip().lower() for a in actions if a["language"] == "reads" or a["code"].lower().startswith("select")]
        requests = db.execute("SELECT count(*) FROM _log WHERE kind='compact_request'").fetchone()[0]
        db.close()
        return dict(mode=mode, routed=routed, rows=n, correct=correct, writes=len(receipts), seconds=round(seconds, 2),
                    estimated_usd=round(cost, 6), requests=requests, repeated_reads=len(reads)-len(set(reads)),
                    recovered=any("recover_result" in a["code"] or "_log" in a["code"] for a in actions),
                    uncached=counts["tokens_in"]-counts["cached"], **counts)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--routed", action="store_true")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    rows = []
    for r in range(args.rounds):
        for i in range(3):
            row = trial(args.binary.resolve(), (i+r) % 3, 73+r, args.routed)
            print(json.dumps(row), flush=True)
            rows.append(row)
    for mode in range(3):
        data = [row for row in rows if row["mode"] == mode]
        print(json.dumps(dict(mode=mode, median_usd=statistics.median(x["estimated_usd"] for x in data),
                              correct=sum(x["correct"] for x in data), trials=len(data))))
    if not all(row["correct"] for row in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
