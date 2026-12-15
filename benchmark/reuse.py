import argparse
import json
import os
import sqlite3
import subprocess
import tempfile
import time
from pathlib import Path

from agents import read_walnut

FUNNEL = Path(__file__).with_name("funnel.sql").read_text()
TASKS = [
    ("invoice-total", "sum", "sum", sum),
    ("shipment-count", "count", "number", len),
    ("ledger-maximum", "max", "maximum", max),
]


def turn(binary, folder, prompt):
    start = time.monotonic()
    env = dict(os.environ, WALNUT_DB=str(folder / "walnut.db"))
    result = subprocess.run([binary, "run", prompt], cwd=folder, env=env, text=True,
                            capture_output=True, timeout=180, check=True)
    (folder / "stdout.txt").write_text(result.stdout)
    return json.loads(result.stdout)["turn"], read_walnut(folder), time.monotonic()-start


def measure(args, name, operation, label, calculate, i):
    table = name.split("-")[0]
    values = [8, 24, 39, 61, 105, 117, 200 + i]
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        path = root / "walnut.db"
        subprocess.run([args.binary, "--db", path, "sql", "SELECT 1"], check=True, capture_output=True)
        db = sqlite3.connect(path)
        db.execute(f"CREATE TABLE {table}(amount INTEGER)")
        db.executemany(f"INSERT INTO {table} VALUES(?)", [(v,) for v in values])
        db.commit()
        question = f"Give the {label} of {table} amounts strictly above {{}}. Return only the integer."
        training = (f"Save a reusable skill named {name} with section reads and body "
                    f"SELECT {operation}(amount) FROM {table} WHERE amount > :value . "
                    "Add a description section explaining the integer input and purpose. Run it. ")
        _, first, _ = turn(args.binary, root, training + question.format(10))
        if first["answer"].strip() != str(calculate(values[1:])):
            raise ValueError(f"{name} training failed: {first['answer']}")
        threshold = 26 + i
        values.append(300 + i)
        db.execute(f"INSERT INTO {table} VALUES(?)", [values[-1]])
        db.commit()
        expected = str(calculate([v for v in values if v > threshold]))
        for binary in ([args.binary, *args.candidates][::1 if i % 2 == 0 else -1]):
            folder = root / binary.name
            folder.mkdir()
            clone = sqlite3.connect(folder / "walnut.db")
            db.backup(clone)
            turn_id, answer, elapsed = turn(binary, folder, question.format(threshold))
            clone.executescript(FUNNEL)
            record = clone.execute("SELECT offered,selected,attempts,successes FROM _skill_funnel WHERE turn=? AND skill=? AND section='reads'",
                                   (turn_id, name)).fetchone() or (0, 0, 0, 0)
            print(json.dumps(dict(name=name, run=i, binary=binary.name, funnel=record,
                                  correct=answer["answer"].strip()==expected, answer=answer["answer"], expected=expected,
                                  tokens=answer["tokens_in"]+answer["tokens_out"], seconds=elapsed,
                                  cost=answer["cost"])), flush=True)
            clone.close()
        db.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("candidates", type=Path, nargs="*")
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    args.binary = args.binary.resolve(strict=True)
    args.candidates = [path.resolve(strict=True) for path in args.candidates]
    for i in range(args.runs):
        for task in TASKS:
            measure(args, *task, i)
