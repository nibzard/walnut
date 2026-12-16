import argparse
import os
import sqlite3
import subprocess
import tempfile
from pathlib import Path

from fake_provider import serve


def main():
    parser = argparse.ArgumentParser(description="Create an upgrade fixture with an older walnut binary.")
    parser.add_argument("binary", help="walnut binary built from a release")
    parser.add_argument("out", help="fixture path, for example smoke/fixtures/schema-14.db")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    out = Path(args.out).resolve()
    if out.exists():
        parser.error(f"{out} exists")
    replies = [dict(exec=dict(language="sql", code="INSERT INTO ledger VALUES ('turn', 7)")), dict(text="saved")]
    with tempfile.TemporaryDirectory() as tmp, serve(replies) as provider:
        env = dict(os.environ, WALNUT_DB=str(out), HOME=tmp, WALNUT_NO_STATUS="1", **provider.env)

        def walnut(*words):
            subprocess.run([binary, *words], env=env, cwd=tmp, check=True, capture_output=True, timeout=120)

        walnut("sql", "select 1")
        walnut("config", "route", "0")
        walnut("config", "luna_review", "0")
        con = sqlite3.connect(out)
        con.executescript("""
            CREATE TABLE ledger(item TEXT, cents INTEGER);
            INSERT INTO ledger VALUES ('seed', 3);
            UPDATE skills SET body = 'Customized by the owner.' WHERE skill = 'research';
        """)
        con.commit()
        con.close()
        walnut("run", "Add a ledger row.")
    con = sqlite3.connect(out)
    con.execute("VACUUM")
    con.close()
    print(out, out.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
