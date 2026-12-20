import argparse
import contextlib
import fcntl
import json
import os
import pty
import re
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve


SPIN = "while True:\n    pass\n"
INSERT = "host('sql', {'code': \"insert into public values('b')\"})\n"
WRITE = "open('notes.txt','w').write('x')\n"
HINT = "\nrequest() returns a descriptor. Make it the final expression, or use host()."
LIMIT = (
    "error: Python stopped at the time limit of 30 seconds. SQL changes before the "
    "stop stay. Split the work into smaller calls"
)
FUEL = (
    "error: Python stopped at the fuel limit of {} units. SQL changes before the "
    "stop stay. Reduce the work, or ask for a higher cpython_fuel"
)
TRAP = "error: Python trap: wasm trap: call stack exhausted"
OUTBOX = (
    "error: batch rolled back: cannot change outbox in SQL. A turn can only add a "
    "pending delivery with --allow-delivery"
)
LIST = (
    "error: use a list of up to eight file or artifact reads. Each request in the list "
    "is one request('read_local'|'search_local'|'read_artifact'|'list_artifacts', {...}). "
    "Other values stay as they are"
)
READ = "request('read_local',{'path':'Cargo.toml','offset':0})"
PASTE = "Meals, pasted.\n\ndate\tcalories\n" + "".join(
    "2026-10-%02d\t%d\n" % (n % 4 + 1, 300 + n) for n in range(1, 13)) + "Thanks."
NOTE = re.compile(
    r"^Meals, pasted\.\n\nPasted file: /workspace/table-1(?:-\d+)?\.csv \(artifact \d+; "
    r"CSV table input_\d+_1 with 12 rows; columns c1 date, c2 calories\)\nThanks\.$")
CASES = [
    ("drop column denied", [], "sql", "alter table public add column extra; alter table public drop column k", None,
     "error: batch rolled back: cannot drop a column from public. The column data has no undo. Copy the other columns into a new table, or start a new turn with --allow-destructive", "a"),
    ("delete granted", ["--allow-destructive"], "sql", "delete from public", None,
     ("start", "ok, 1 rows changed"), ""),
    ("alter with undo", [], "sql", "alter table public add column x", None,
     ("start", "ok, 0 rows changed"), "a"),
    ("outbox delete", [], "sql", "delete from outbox", None, OUTBOX, None),
    ("outbox update", [], "sql", "update outbox set status='sent'", None, OUTBOX, None),
    ("outbox insert", [], "sql", "insert into outbox(kind,prc) values('webhook','{}')", None,
     "error: batch rolled back: cannot queue delivery. Start a new turn with --allow-delivery", None),
    ("unknown skill", [], "skill", "nosuchskill", None,
     "error: no skill named nosuchskill. List names with SELECT DISTINCT skill FROM skills", None),
    ("artifact scope", [], "reads", "select id, name from _artifacts", None,
     "error: batch rolled back: cannot read _artifacts in this SQL scope. List the artifacts with "
     "request('list_artifacts', {}) or host('list_artifacts', {})", None),
    ("read_artifact without id", [], "python", "request('read_artifact', {'id': 1})", None,
     "error: read_artifact needs artifact_id. List the IDs with request('list_artifacts', {})", None),
    ("search without a match", ["--allow-local"], "python",
     "request('search_local',{'path':'benchmark/fixtures/parcel','query':'no_such_word'})", None,
     '{"matches": [], "skipped": 0, "limited": false, "scanned": 2, '
     '"files": ["benchmark/fixtures/parcel/dispatch.py", "benchmark/fixtures/parcel/rates.py"]}', None),
    ("text skill", [], "skill", "local_files", None,
     "error: skill local_files has no single executable section. Read it with SELECT section,body FROM skills WHERE skill='local_files'", None),
    ("sql request in list", ["--allow-local"], "python",
     f"[request('reads',{{'code':'select 1'}}),{READ}]", None, LIST, None),
    ("nine reads", ["--allow-local"], "python", f"[{READ}]*9", None, LIST, None),
    ("mixed list", ["--allow-local"], "python",
     "from datetime import date, timedelta\n[(date(2026, 3, 10) + timedelta(days=i)).isoformat() for i in (45, 46)]"
     f" + [{READ}]", None, ('start', '["2026-04-24", "2026-04-25", "[package]'), None),
    ("syntax error", [], "python", "[request('reads', {'code': 'select 1'})", None,
     "error: line 1: [request('reads', {'code': 'select 1'})\nSyntaxError: '[' was never closed (<walnut>, line 1)", None),
    ("assigned request", [], "python",
     'rows = request("reads", {"code": "select 1 as a"})\nprint(rows[0]["a"])', None,
     "error: line 2: print(rows[0][\"a\"])\nKeyError: 0" + HINT, None),
    ("request in print", [], "python",
     'print(request("reads", {"code": "select 1 as a"})["a"])', None,
     "error: line 1: print(request(\"reads\", {\"code\": \"select 1 as a\"})[\"a\"])\nKeyError: 'a'" + HINT, None),
    ("plain error", [], "python", "x = 1\nprint(x[0])", None,
     "error: line 2: print(x[0])\nTypeError: 'int' object is not subscriptable", None),
    ("final request", [], "python", 'request("reads", {"code": "select 1 as a"})', None,
     ("start", "[1] a"), None),
    ("time limit keeps SQL", [], "python", INSERT + SPIN, None, LIMIT, "a,b"),
    ("fuel limit", [], "python", "x = 0\nfor i in range(10**9):\n    x += i\nx", 3_000_000,
     FUEL.format(3_000_000), "a"),
    ("fuel limit keeps SQL", [], "python", INSERT + SPIN, 100_000, FUEL.format(100_000), "a,b"),
    ("error keeps SQL", [], "python", INSERT + "print([1][5])", None,
     "error: line 2: print([1][5])\nIndexError: list index out of range", "a,b"),
    ("time limit keeps no file", [], "python", WRITE + SPIN, None, LIMIT, "a"),
    ("error keeps no file", [], "python", WRITE + "print([1][5])", None,
     "error: line 2: print([1][5])\nIndexError: list index out of range", "a"),
    ("trap", [], "python", "x = []\nfor i in range(200000):\n    x = [x]\nprint(len(repr(x)))", None,
     TRAP, "a"),
    ("host denied", [], "python", "host('list_artifacts', {})", None,
     "error: line 1: host('list_artifacts', {})\nRuntimeError: host_call denied by capability policy. "
     "Start a chat with walnut --allow-local", None),
    ("sqlite3 rows", [], "python",
     "import sqlite3\ndb = sqlite3.connect()\n"
     "db.execute(\"insert into public(k) values ('b')\")\n"
     "print(db.execute('select k from public order by rowid').fetchall())", None,
     "[('a',), ('b',)]", "a,b"),
    ("sqlite3 rollback", [], "python", "import sqlite3\nsqlite3.connect().rollback()", None,
     "error: line 2: sqlite3.connect().rollback()\nOperationalError: cannot roll back. Walnut commits "
     "each statement when it runs. Use executescript(sql) for statements that must succeed together", None),
    ("sqlite3 write stays after error", [], "python",
     "import sqlite3\nsqlite3.connect().execute(\"insert into public(k) values ('b')\")\nprint([1][5])", None,
     "error: line 3: print([1][5])\nIndexError: list index out of range", "a,b"),
    ("python delete with undo", [], "python", "host('sql', {'code': 'delete from public'})", None,
     '"ok, 1 rows changed"', ""),
    ("python drop column denied", [], "python", "host('sql', {'code': 'alter table public add column extra; alter table public drop column k'})", None,
     '"error: cannot drop a column from public. The column data has no undo. Copy the other columns into a new table, or start a new turn with --allow-destructive"', "a"),
]


def query(path, sql):
    db = sqlite3.connect(path, timeout=30)
    try:
        return db.execute(sql).fetchall()
    finally:
        db.close()


def state(path):
    rows = query(path, "select group_concat(k) from public")[0][0] or ""
    files = query(path, "select count(*) from fs_entries where kind='file'")[0][0]
    return rows, files


def last_output(path):
    rows = query(path, "select body from _log where kind='result' order by id desc limit 1")
    return json.loads(rows[0][0]).get("output") if rows else None


@contextlib.contextmanager
def opened_chat(binary, env, home):
    master, slave = pty.openpty()
    fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
    child = subprocess.Popen([binary], stdin=slave, stdout=slave, stderr=slave, env=env,
                             cwd=home, start_new_session=True)
    os.close(slave)
    os.set_blocking(master, False)
    shown = bytearray()
    try:
        yield child, master, shown
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        os.close(master)


def read_for(master, shown, seconds):
    end = time.time() + seconds
    while time.time() < end:
        try:
            data = os.read(master, 65536)
        except BlockingIOError:
            time.sleep(0.1)
            continue
        except OSError:
            break
        if not data:
            break
        shown.extend(data)


def answers(workspace):
    return query(workspace, "select count(*) from _log where kind='model'")[0][0]


def wait_turn(master, shown, workspace, seen, seconds):
    deadline = time.time() + seconds
    while time.time() < deadline and answers(workspace) == seen:
        read_for(master, shown, 0.5)


def chat_interrupt(binary, env, workspace, home):
    with opened_chat(binary, env, home) as (child, master, shown):
        read_for(master, shown, 2)
        seen = answers(workspace)
        os.write(master, b"exercise\r\n")
        wait_turn(master, shown, workspace, seen, 90)
        time.sleep(3)
        os.kill(child.pid, signal.SIGINT)
        read_for(master, shown, 6)
        output = last_output(workspace)
        os.write(master, b"/exit\r\n")
        child.wait(timeout=60)
    return output, b"Interrupted" in shown


def chat_paste(binary, env, workspace, home):
    with opened_chat(binary, env, home) as (child, master, shown):
        read_for(master, shown, 2)
        seen = answers(workspace)
        os.write(master, b"\x1b[200~" + PASTE.encode() + b"\x1b[201~\r")
        wait_turn(master, shown, workspace, seen, 60)
        os.write(master, b"/exit\r\n")
        child.wait(timeout=60)
    user = query(workspace, "select json_extract(body,'$') from _log where kind='user' order by id desc limit 1")[0][0]
    inputs = query(workspace, "select i.table_name from _inputs i join _artifacts a on a.id = i.artifact_id "
                              "where a.name = 'table-1.csv'")
    rows = query(workspace, f'select count(*) from "{inputs[0][0]}"')[0][0] if len(inputs) == 1 else 0
    return user, bool(NOTE.match(user)) and rows == 12, bytes(shown[-300:])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    parser.add_argument("--only", default="", help="a comma-separated list of case names")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    wanted = set(filter(None, args.only.split(",")))
    cases = [case for case in CASES if not wanted or case[0] in wanted]
    interrupt = not wanted or "chat interrupt" in wanted
    paste = not wanted or "chat paste" in wanted
    if not cases and not interrupt and not paste:
        sys.exit("no case matches --only")
    if not {"README.md", "Cargo.toml"} <= {p.name for p in Path.cwd().iterdir()}:
        sys.exit("run from the repository root")
    results = []
    with tempfile.TemporaryDirectory(prefix="wal-messages-") as home:
        workspace = f"{home}/state"
        with serve() as server:
            env = dict(os.environ, WALNUT_DB=workspace,
                       OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}", OPENAI_API_KEY="offline")

            def command(*words):
                subprocess.run([binary, *words], env=env, check=True, capture_output=True, timeout=200)

            def sql(statement):
                done = subprocess.run([binary, "sql", statement], env=env, cwd=home, check=True,
                                      capture_output=True, text=True, timeout=120)
                return done.stdout.strip()

            sql("select 1")
            command("config", "route", "0")
            command("config", "luna_review", "0")
            for name, flags, language, code, fuel, expected, rows in cases:
                sql("drop table if exists public")
                sql("create table public(k text)")
                sql("insert into public values('a')")
                command("config", "cpython_fuel", str(fuel or 5_000_000_000))
                server.replies.append(dict(exec=dict(language=language, code=code)))
                started = time.perf_counter()
                subprocess.run([binary, "run", *flags, "exercise"], env=env, cwd=Path.cwd(),
                               capture_output=True, text=True, timeout=200)
                output, (kept, files) = last_output(workspace), state(workspace)
                want = expected if isinstance(expected, str) else expected[1]
                same = output == want if isinstance(expected, str) else output.startswith(want)
                same &= files == 0 and (rows is None or kept == rows)
                results.append((name, same, time.perf_counter() - started, output, kept if rows is not None and kept != rows else None))
            if interrupt:
                command("config", "cpython_fuel", str(5_000_000_000))
                server.replies.append(dict(exec=dict(language="python", code=SPIN)))
                started = time.perf_counter()
                output, shown = chat_interrupt(binary, env, workspace, home)
                results.append(("chat interrupt", output == "error: interrupted" and shown,
                                time.perf_counter() - started, output, None if shown else "no notice"))
            if paste:
                fresh = dict(env, WALNUT_DB=f"{home}/paste")
                for words in (("sql", "select 1"), ("config", "route", "0"), ("config", "luna_review", "0")):
                    subprocess.run([binary, *words], env=fresh, cwd=home, check=True, capture_output=True, timeout=120)
                server.replies.append(dict(text="ok"))
                started = time.perf_counter()
                user, same, hint = chat_paste(binary, fresh, fresh["WALNUT_DB"], home)
                results.append(("chat paste", same, time.perf_counter() - started, user,
                                None if same else f"the pasted table is not a file: {hint!r}"))
    for name, same, seconds, output, kept in results:
        print(f"{'pass' if same else 'FAIL'}  {name:26} {seconds:5.1f} s  {output!r}"
              + (f"  public={kept!r}" if kept else ""))
    print(f"{sum(same for _, same, *_ in results)} of {len(results)} cases pass")
    sys.exit(0 if all(same for _, same, *_ in results) else 1)


main()
