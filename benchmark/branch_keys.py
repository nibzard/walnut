import argparse
import json
import os
import sqlite3
import subprocess
import tempfile
from pathlib import Path

BASE = [
    "CREATE TABLE kv(a TEXT, b INTEGER, v TEXT, PRIMARY KEY(a, b)) WITHOUT ROWID",
    "INSERT INTO kv VALUES('x',1,'one'),('y',2,'two')",
    "CREATE TABLE tb(k BLOB PRIMARY KEY, v TEXT) WITHOUT ROWID",
    "INSERT INTO tb VALUES(x'0102','a'),(x'0304','b')",
]
REAL_KEY = [
    "CREATE TABLE r(k REAL PRIMARY KEY, v TEXT) WITHOUT ROWID",
    "INSERT INTO r VALUES(1.5,'real')",
]
KV = [("x", 1, "one"), ("y", 2, "two")]
TB = [(b"\x01\x02", "a"), (b"\x03\x04", "b")]
MERGED = '"committed":true'
CASES = [
    ("composite key: update and insert", [],
     "UPDATE kv SET v='TWO' WHERE a='y' AND b=2; INSERT INTO kv VALUES('z',3,'three')",
     "SELECT (SELECT v FROM kv WHERE a='y' AND b=2)='TWO' AND (SELECT count(*) FROM kv)=3",
     0, {"kv": [("x", 1, "one"), ("y", 2, "TWO"), ("z", 3, "three")], "tb": TB}, MERGED),
    ("composite key: delete", [], "DELETE FROM kv WHERE a='x' AND b=1",
     "SELECT count(*)=1 FROM kv", 0, {"kv": [("y", 2, "two")], "tb": TB}, MERGED),
    ("composite key: change of a key part", [], "UPDATE kv SET b=9 WHERE a='y' AND b=2",
     "SELECT (SELECT count(*) FROM kv)=2 AND NOT EXISTS(SELECT 1 FROM kv WHERE b=2)",
     0, {"kv": [("x", 1, "one"), ("y", 9, "two")], "tb": TB}, MERGED),
    ("composite key: duplicate key fails", [], "INSERT INTO kv VALUES('x',1,'dup')",
     "SELECT count(*)=3 FROM kv", 1, {"kv": KV, "tb": TB}, "UNIQUE constraint failed"),
    ("binary key: update and insert", [], "UPDATE tb SET v='B2' WHERE k=x'0304'; INSERT INTO tb VALUES(x'0506','c')",
     "SELECT (SELECT v FROM tb WHERE k=x'0304')='B2' AND (SELECT count(*) FROM tb)=3",
     0, {"kv": KV, "tb": [(b"\x01\x02", "a"), (b"\x03\x04", "B2"), (b"\x05\x06", "c")]}, MERGED),
    ("unsupported key: nothing changes", REAL_KEY, "UPDATE r SET v='changed'; INSERT INTO kv VALUES('q',4,'four')",
     "SELECT count(*)=3 FROM kv", 1, {"kv": KV, "tb": TB, "r": [(1.5, "real")]}, "unsupported primary key type"),
]


def snapshot(db):
    con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
    try:
        names = [r[0] for r in con.execute("SELECT name FROM sqlite_schema WHERE type='table' AND name IN ('kv','tb','r')")]
        return {t: con.execute(f"SELECT * FROM {t} ORDER BY 1, 2").fetchall() for t in names}
    finally:
        con.close()


def check(binary, case):
    name, extra, code, verify, status, want, mark = case
    with tempfile.TemporaryDirectory(prefix="walnut-branch-keys-") as tmp:
        db = str(Path(tmp) / "workspace.db")
        env = dict(os.environ, WALNUT_DB=db, HOME=tmp, WALNUT_NO_STATUS="1")
        subprocess.run([binary, "sql", "select 1"], env=env, cwd=tmp, check=True, capture_output=True)
        con = sqlite3.connect(db)
        for statement in BASE + extra:
            con.execute(statement)
        con.commit()
        con.close()
        spec = Path(tmp) / "race.json"
        spec.write_text(json.dumps([dict(label="cand", language="sql", code=code, verify_sql=verify)]))
        done = subprocess.run([binary, "wasm", "branch", "race", str(spec)], env=env, cwd=tmp,
                              capture_output=True, text=True, timeout=120)
        after = snapshot(db)
        detail = done.stderr.strip() or done.stdout.strip()
    same = after == want
    return (done.returncode == status and same and mark in detail), f"exit {done.returncode}, main {'as expected' if same else after}, {detail[:90]}"


def main():
    parser = argparse.ArgumentParser(description="Merge speculative branches that change tables with primary keys.")
    parser.add_argument("--binary", default="target/release/walnut")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    failed = 0
    for case in CASES:
        ok, detail = check(binary, case)
        failed += not ok
        print(f"{'pass' if ok else 'FAIL'}  {case[0]:42} {detail}")
    print(f"{len(CASES) - failed} of {len(CASES)} checks pass")
    return int(failed > 0)


if __name__ == "__main__":
    raise SystemExit(main())
