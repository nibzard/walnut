import argparse
import fcntl
import gzip
import json
import os
import pty
import re
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "smoke"))
from fake_provider import serve

FIXTURE = ROOT / "smoke" / "fixtures" / "schema-9.db.gz"
CODE_SKILLS = (("context_index", "context-index.sql"), ("recover_result", "recover-result.sql"))
ASK = b"[y/N] "
USAGE = "Walnut · usage: walnut [--db PATH] info | backup [PATH] | backups | restore ID_OR_PATH | --fresh"
FRESH = "Start from defaults without previous chats, memory, custom skills, files or schedules."
CONFIRM = "Walnut · workspace change requires interactive confirmation"
KEY = "restore-check-1"
CHAT = b"  commands"
RUN_TABLES = {"_runs", "_decisions", "_usage", "_usage_turns"}
FIELDS = ["Workspace", "Schema", "Size", "Conversations", "Custom skills", "Memories", "Imports", "Files",
          "Schedules", "Last backup"]
NAMES = ["Conversations", "Custom skills", "Memories", "Imports", "Files", "Schedules"]
ZERO = dict.fromkeys(NAMES, "0")
PLANT = [
    ("INSERT INTO skills VALUES('custom_one','does a custom thing','SELECT 1')", ()),
    ("INSERT INTO walnut_memory(fact) VALUES('the server is called oak')", ()),
    ("INSERT INTO _log(session,turn,kind,body,at) VALUES('backup-check',1,'user',?,0)", ['"what is two plus two?"']),
    ("INSERT INTO _log(session,turn,kind,body,at) VALUES('backup-check',1,'end',?,1)", ['{"answer":"four"}']),
    ("CREATE TABLE pad(id INTEGER PRIMARY KEY, body TEXT)", ()),
]


class Report:
    def __init__(self):
        self.ok = self.total = 0

    def check(self, name, passed, detail=""):
        self.total += 1
        self.ok += bool(passed)
        print(f"{'PASS' if passed else 'FAIL'} {name}" + (f" :: {detail}" if detail and not passed else ""), flush=True)

    def info(self, text):
        print(f"INFO {text}", flush=True)

    def done(self):
        print(f"{self.ok}/{self.total} checks passed")
        return self.ok == self.total


class Sink(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        with self.server.lock:
            self.server.hits.append((self.path, body.decode(), self.headers.get("Idempotency-Key")))
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()


def env(work, extra):
    for folder in ("home", "tmp"):
        (work / folder).mkdir(exist_ok=True)
    out = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LANG": "C.UTF-8", "TMPDIR": str(work / "tmp"),
           "TERM": "dumb", "COLUMNS": "120", "LINES": "40"}
    out.update(extra)
    out.update(HOME=str(work / "home"), WALNUT_DB=str(work / "state.db"))
    return out


def kill(child):
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait()


def finish(child, seconds):
    try:
        try:
            out, err = child.communicate(timeout=seconds)
        except subprocess.TimeoutExpired:
            kill(child)
            out, err = child.communicate()
            return -999, out, err + f"\ntimeout after {seconds} seconds"
        return child.returncode, out, err
    finally:
        if child.poll() is None:
            kill(child)
        child.wait()


def call(binary, work, extra, *args):
    child = subprocess.Popen([str(binary), *args], env=env(work, extra), cwd=work, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
    code, out, err = finish(child, 120)
    return subprocess.CompletedProcess(args, code, out, err)


def shown_until(master, shown, pattern, seconds):
    end = time.time() + seconds
    while time.time() < end:
        try:
            data = os.read(master, 65536)
        except BlockingIOError:
            time.sleep(0.02)
            continue
        except OSError:
            return pattern is None
        if not data:
            return pattern is None
        shown.extend(data)
        if pattern is not None and pattern in shown:
            return True
    return False


def prompt(binary, work, extra, args, steps):
    master, slave = pty.openpty()
    fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
    child = subprocess.Popen([str(binary), *args], stdin=slave, stdout=slave, stderr=slave,
                             env=env(work, extra), cwd=work, start_new_session=True)
    os.close(slave)
    os.set_blocking(master, False)
    shown = bytearray()
    try:
        for until, text in steps:
            if not shown_until(master, shown, until, 60):
                break
            try:
                os.write(master, text)
            except OSError:
                break
        shown_until(master, shown, None, 60)
    finally:
        if child.poll() is None:
            kill(child)
        child.wait()
        os.close(master)
    return child.returncode, shown.decode(errors="replace")


def lines_of(shown):
    return [line.strip() for line in shown.replace("\r\n", "\n").splitlines() if line.strip()]


def saved_target(shown, db):
    found = re.search(rf"^Save {re.escape(str(db))} as (.+?)\s*$", shown, re.M)
    return found[1] if found else None


def quoted(names):
    return ", ".join('"' + name.replace('"', '""') + '"' for name in names)


def readonly(path):
    db = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=30)
    db.execute("PRAGMA busy_timeout=30000")
    return db


def rows(path, sql):
    db = readonly(path)
    try:
        return db.execute(sql).fetchall()
    finally:
        db.close()


def content(path):
    db = readonly(path)
    try:
        out = {}
        for (name,) in db.execute("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'"):
            cols = quoted([found[1] for found in db.execute(f"PRAGMA table_info({quoted([name])})")])
            out[name] = {tuple(str(value) for value in row) for row in db.execute(
                f"SELECT {cols} FROM {quoted([name])}")} if cols else set()
        return out
    finally:
        db.close()


def backups(work):
    folder = work / "state.db.backups"
    return sorted(folder.glob("*.db")) if folder.is_dir() else []


def listing(files):
    return "".join(f"{file.stem}  {file}\n" for file in reversed(files))


def info(binary, work, extra):
    done = call(binary, work, extra, "info")
    fields = {found[1]: found[2] for line in done.stdout.splitlines()
              if (found := re.match(r"(.+?)\s{2,}(.*)", line))}
    return done, fields


def counts(fields):
    return {name: fields.get(name) for name in NAMES}


def move_aside(db):
    for suffix in ("", "-wal", "-shm"):
        if Path(str(db) + suffix).exists():
            os.rename(str(db) + suffix, str(db) + suffix + ".moved")


def kept(before, after):
    return all(after.get(table, set()) >= held for table, held in before.items() if table not in RUN_TABLES)


def restore_ok(report, binary, work, extra, label, args, source, file=None):
    db = work / "state.db"
    before, count = content(db), len(backups(work))
    code, shown = prompt(binary, work, extra, args, [(ASK, b"y\n")])
    files = backups(work)
    target = saved_target(shown, db)
    want = [f"Restore {file or source} including saved schedules and pending work.", f"Save {db} as {target}",
            f"Replace workspace {db}? [y/N] y", f"Saved {target}", f"Restored {db}"]
    report.check(f"{label}: the restore prints its source, the saved backup and the prompt",
                 code == 0 and target is not None and lines_of(shown) == want, " | ".join(lines_of(shown))[:360])
    report.check(f"{label}: the workspace holds each row of the backup", content(db) == content(source))
    report.check(f"{label}: the replaced rows are saved as one new managed backup",
                 target is not None and len(files) == count + 1 and files[-1] == Path(target)
                 and content(files[-1]) == before, f"{count} -> {len(files)} backups")
    return files[-1] if files else None


def refused(report, work, label, code, shown, first, error, answer="y", terminal=True, joined=False):
    db = work / "state.db"
    target = saved_target(shown, db)
    want = [first, f"Save {db} as {target}"]
    if terminal:
        line = f"Replace workspace {db}? [y/N] {answer}"
        want.append(line + error if joined else line.rstrip())
    if not joined:
        want.append(error)
    report.check(f"{label}: the command ends with status 1 and one clear message",
                 code == 1 and target is not None and lines_of(shown) == want, " | ".join(lines_of(shown))[:360])


def unchanged(report, work, label, before, count, same=None):
    if same is None:
        same = content(work / "state.db") == before and len(backups(work)) == count
    report.check(f"{label}: the workspace keeps each row and adds no backup", same)


def restore_head(first):
    return f"Restore {first} including saved schedules and pending work."


def lock_error(db):
    return f"Walnut · cannot lock {db} (database is locked). Close other chats and workers first"


def check_start(report, binary, work, extra):
    db = work / "state.db"
    done = call(binary, work, extra, "info")
    report.check("info of a missing workspace names the file and creates nothing",
                 done.returncode == 1 and done.stderr.strip() == f"Walnut · no workspace file at {db}"
                 and not db.exists(), f"{done.returncode} {done.stderr.strip()[:160]}")
    done = call(binary, work, extra, "sql", "select 1")
    report.check("the first command creates the workspace", done.returncode == 0 and db.is_file(),
                 done.stderr.strip()[:160])
    done, fields = info(binary, work, extra)
    version = fields.get("Schema", "").split(" ")[0]
    report.check("info of a new workspace prints the path, the schema and no backup",
                 done.returncode == 0 and list(fields) == FIELDS and fields["Workspace"] == str(db)
                 and fields["Schema"] == f"{version} (supported {version})" and fields["Last backup"] == "none",
                 done.stdout.strip()[:200])
    done = call(binary, work, extra, "backups")
    report.check("backups of a workspace without a backup says so",
                 done.returncode == 0 and done.stdout.strip() == f"No managed backups for {db}",
                 done.stdout.strip()[:160])
    return int(version) if version.isdigit() else None


def plant(report, binary, work, extra, port):
    db = work / "state.db"
    done = call(binary, work, extra, "schedule", "2026-12-16T00:00:00Z", "say hi")
    report.check("a schedule in the past is accepted", done.returncode == 0 and done.stdout.strip() == "1",
                 done.stderr.strip()[:160])
    call(binary, work, extra, "config", "webhook_private", "1")
    keeper = sqlite3.connect(db, timeout=30)
    for statement, values in PLANT:
        keeper.execute(statement, values)
    keeper.executemany("INSERT INTO pad VALUES(?,?)", [(n, str(n) * 12) for n in range(1, 401)])
    keeper.execute("INSERT INTO outbox(kind,payload,key,status,attempts) VALUES('webhook',?,?,'pending',0)",
                   [json.dumps(dict(url=f"http://127.0.0.1:{port}/x", body="hello")), KEY])
    keeper.commit()
    return keeper


def check_backup(report, binary, work, extra, keeper):
    db = work / "state.db"
    _, fields = info(binary, work, extra)
    report.check("info counts one conversation, one custom skill, one memory and one schedule",
                 counts(fields) == dict(ZERO, Conversations="1", **{"Custom skills": "1"}, Memories="1",
                                        Schedules="1"), str(counts(fields)))
    wal = Path(str(db) + "-wal")
    report.info(f"write-ahead log at the backup: {wal.stat().st_size if wal.is_file() else 0} bytes")
    done = call(binary, work, extra, "backup")
    files = backups(work)
    report.check("backup prints one managed backup",
                 done.returncode == 0 and len(files) == 1 and done.stdout.strip() == str(files[0]) and done.stderr == "",
                 f"{done.returncode} {done.stdout.strip()[:120]} {done.stderr.strip()[:120]}")
    report.check("a managed backup holds each row of the workspace",
                 len(files) == 1 and content(files[0]) == content(db))
    keeper.close()
    done = call(binary, work, extra, "backups")
    report.check("backups lists the managed backup with its identifier",
                 done.returncode == 0 and done.stdout == listing(files), done.stdout[:200])
    _, fields = info(binary, work, extra)
    report.check("info names the last backup", fields.get("Last backup") == str(files[-1]),
                 fields.get("Last backup", ""))
    copy = work / "copy.db"
    done = call(binary, work, extra, "backup", "copy.db")
    report.check("backup PATH writes a copy with each row and prints nothing",
                 done.returncode == 0 and done.stdout == "" and done.stderr == "" and copy.is_file()
                 and content(copy) == content(db), f"{done.returncode} {done.stdout[:80]} {done.stderr[:160]}")
    (work / "other.db").write_text("keep this file")
    first = call(binary, work, extra, "backup", "other.db")
    again = call(binary, work, extra, "backup", "copy.db")
    report.check("backup PATH does not replace a file",
                 first.returncode == 1 and (work / "other.db").read_text() == "keep this file"
                 and again.returncode == 1 and content(copy) == content(db),
                 f"{first.returncode} {first.stderr.strip()[:80]} | {again.returncode} {again.stderr.strip()[:80]}")
    done = call(binary, work, extra, "backups")
    report.check("a copy outside the managed folder is not listed",
                 done.returncode == 0 and done.stdout == listing(files), done.stdout[:200])
    return files[0], copy


def check_pending(report, binary, work, extra, sink, first):
    db = work / "state.db"
    done = call(binary, work, extra, "worker", "--once")
    report.check("the first worker pass delivers the webhook and runs the schedule",
                 done.returncode == 0 and sink.hits == [("/x", "hello", KEY)]
                 and rows(db, "SELECT status,attempts FROM outbox") == [("sent", 1)]
                 and rows(db, "SELECT done,attempts FROM _jobs") == [(1, 0)]
                 and rows(db, "SELECT closed FROM _schedules") == [("finished",)],
                 f"{done.returncode} {sink.hits} {done.stderr.strip()[:200]}")
    restore_ok(report, binary, work, extra, "restore by identifier", ["restore", first.stem], first)
    report.check("a restore brings back the pending webhook and the due schedule",
                 rows(db, "SELECT status,attempts FROM outbox") == [("pending", 0)]
                 and rows(db, "SELECT due_at IS NOT NULL,closed FROM _schedules") == [(1, None)]
                 and rows(db, "SELECT count(*) FROM _jobs") == [(0,)])
    done = call(binary, work, extra, "worker", "--once")
    report.check("the next worker pass delivers the restored webhook with the same key",
                 done.returncode == 0 and sink.hits == [("/x", "hello", KEY)] * 2, str(sink.hits))
    report.check("the next worker pass runs the restored schedule",
                 rows(db, "SELECT done FROM _jobs") == [(1,)]
                 and rows(db, "SELECT count(*) FROM _log WHERE session='scheduled-1' AND kind='end'") == [(1,)])
    done = call(binary, work, extra, "backups")
    report.check("backups lists the newest backup first",
                 done.returncode == 0 and len(backups(work)) == 2 and done.stdout == listing(backups(work)),
                 done.stdout[:200])


def check_cancellation(report, binary, work, extra, first):
    db = work / "state.db"
    for label, args, keys, answer in (
            ("restore declined with n", ["restore", first.stem], b"n\n", "n"),
            ("restore declined with an empty answer", ["restore", first.stem], b"\n", ""),
            ("restore declined at the end of the input", ["restore", first.stem], b"\x04", ""),
            ("fresh declined with n", ["--fresh"], b"n\n", "n")):
        before, count = content(db), len(backups(work))
        code, shown = prompt(binary, work, extra, args, [(ASK, keys)])
        head = FRESH if args[0] == "--fresh" else restore_head(first)
        refused(report, work, label, code, shown, head, "Walnut · cancelled", answer=answer, joined=keys == b"\x04")
        unchanged(report, work, label, before, count)
    for label, args, head in (("restore", ["restore", first.stem], restore_head(first)), ("fresh", ["--fresh"], FRESH)):
        before, count = content(db), len(backups(work))
        done = call(binary, work, extra, *args)
        refused(report, work, f"{label} without a terminal", done.returncode, done.stderr, head, CONFIRM,
                terminal=False)
        unchanged(report, work, f"{label} without a terminal", before, count)


def check_lock(report, binary, work, extra, label, first, statement):
    db = work / "state.db"
    other = sqlite3.connect(db, timeout=30)
    other.execute(statement)
    other.execute("SELECT count(*) FROM _log").fetchone()
    before, count = content(db), len(backups(work))
    code, shown = prompt(binary, work, extra, ["restore", first.stem], [(ASK, b"y\n")])
    refused(report, work, label, code, shown, restore_head(first), lock_error(db))
    unchanged(report, work, label, before, count)
    other.close()
    restore_ok(report, binary, work, extra, f"the restore after {label}", ["restore", first.stem], first)


def check_running(report, binary, work, extra, provider, first):
    db = work / "state.db"
    gate, entered = threading.Event(), threading.Event()

    def hook(request):
        entered.set()
        gate.wait(60)
        return dict(text="done")

    provider.hook = hook
    child = subprocess.Popen([str(binary), "run", "hello during a restore"], env=env(work, extra), cwd=work,
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                             start_new_session=True)
    try:
        running = entered.wait(60)
        before, count = content(db), len(backups(work))
        code, shown = prompt(binary, work, extra, ["restore", first.stem], [(ASK, b"y\n")])
        same = kept(before, content(db)) and len(backups(work)) == count
    finally:
        gate.set()
        status, _, _ = finish(child, 120)
        provider.hook = None
    refused(report, work, "a running command during a restore", code, shown, restore_head(first), lock_error(db))
    unchanged(report, work, "a running command during a restore", before, count, same)
    report.check("the running command ends with status 0", running and status == 0, f"running={running} {status}")
    report.check("the workspace keeps each row and passes integrity_check after the run",
                 rows(db, "PRAGMA integrity_check") == [("ok",)] and kept(before, content(db)))
    restore_ok(report, binary, work, extra, "the restore after the running command", ["restore", first.stem], first)


def check_missing(report, binary, work, extra, copy):
    db = work / "state.db"
    count = len(backups(work))
    move_aside(db)
    code, shown = prompt(binary, work, extra, ["restore", str(copy)], [(ASK, b"y\n")])
    want = [f"Restore {copy} including saved schedules and pending work.", f"Create workspace {db}? [y/N] y",
            f"Restored {db}"]
    report.check("a restore onto a missing workspace asks to create it", code == 0 and lines_of(shown) == want,
                 " | ".join(lines_of(shown))[:300])
    report.check("the created workspace holds each row of the backup and adds no backup",
                 content(db) == content(copy) and len(backups(work)) == count)


def check_old(report, binary, work, extra, supported):
    db = work / "state.db"
    old = work / "old.db"
    old.write_bytes(gzip.decompress(FIXTURE.read_bytes()))
    version = rows(old, "PRAGMA user_version")[0][0]
    code, shown = prompt(binary, work, extra, ["restore", str(old)], [(ASK, b"y\n")])
    _, fields = info(binary, work, extra)
    report.check("a restore accepts a backup of an older schema",
                 code == 0 and fields.get("Schema") == f"{version} (supported {supported})",
                 f"{code} {fields.get('Schema')}")
    done = call(binary, work, extra, "sql", "select 1")
    files = backups(work)
    report.check("the next command upgrades the restored workspace with a managed backup",
                 done.returncode == 0 and done.stderr.strip() == f"Upgraded {db} from schema {version} to {supported}"
                 f" · backup {files[-1]}" and rows(db, "PRAGMA integrity_check") == [("ok",)]
                 and rows(db, "PRAGMA user_version") == [(supported,)], f"{done.returncode} {done.stderr.strip()[:200]}")


def damaged(source, target, mode):
    shutil.copyfile(source, target)
    size = rows(target, "PRAGMA page_size")[0][0]
    with open(target, "r+b") as file:
        if mode == "page":
            root = rows(target, "SELECT rootpage FROM sqlite_schema WHERE name='pad'")[0][0]
            file.seek((root - 1) * size)
            file.write(bytes([0xA5]) * size)
        else:
            file.truncate(target.stat().st_size // 2 // size * size)
    db = readonly(target)
    try:
        return db.execute("PRAGMA quick_check").fetchall()
    finally:
        db.close()


def invalid_files(report, work, first, supported):
    empty, plain, newer = work / "empty.db", work / "plain.db", work / "newer.db"
    keeper = sqlite3.connect(empty)
    keeper.execute("CREATE TABLE x(a)")
    keeper.commit()
    keeper.close()
    plain.write_text("this file is not a database")
    shutil.copyfile(first, newer)
    keeper = sqlite3.connect(newer)
    keeper.execute(f"PRAGMA user_version={supported + 1}")
    keeper.commit()
    keeper.close()
    for mode in ("page", "truncated"):
        try:
            check = damaged(first, work / f"{mode}.db", mode)
        except sqlite3.DatabaseError as error:
            check = [f"error: {error}"]
        report.info(f"quick_check of the {mode} copy: {check}")


def check_invalid(report, binary, work, extra, first, supported):
    db = work / "state.db"
    invalid_files(report, work, first, supported)
    cases = [("not a workspace", str(work / "empty.db"), "expected a Walnut workspace"),
             ("not a database", str(work / "plain.db"), "file is not a database"),
             ("a newer workspace version", str(work / "newer.db"), "workspace requires a newer Walnut"),
             ("a backup with a damaged page", str(work / "page.db"), "backup failed SQLite checks"),
             ("a truncated backup", str(work / "truncated.db"), "database disk image is malformed"),
             ("the workspace itself", str(db), "choose a different file to restore"),
             ("the workspace by a relative path", "state.db", "choose a different file to restore"),
             ("a missing file", str(work / "missing.db"), "no workspace file at"),
             ("an unknown identifier", "20000101-000000-000000000", "no workspace file at")]
    for label, argument, text in cases:
        before, count = content(db), len(backups(work))
        done = call(binary, work, extra, "restore", argument)
        report.check(f"a restore of {label} is refused with one message and changes nothing",
                     done.returncode == 1 and text in done.stderr and done.stdout == "" and content(db) == before
                     and len(backups(work)) == count, f"{done.returncode} {done.stderr.strip()[:160]}")
    for args in (["restore"], ["backup", "copy.db", "again.db"], ["backups", "extra"], ["info", "extra"]):
        done = call(binary, work, extra, *args)
        report.check(f"walnut {' '.join(args)} prints the usage",
                     done.returncode == 1 and done.stderr.strip() == USAGE, f"{done.returncode} {done.stderr.strip()[:160]}")


def shipped():
    skills = {name: [section, body] for name, section, body in json.loads((ROOT / "sql/seeds.json").read_text())["skills"]}
    skills.update({name: ["reads", (ROOT / "sql" / path).read_text()] for name, path in CODE_SKILLS})
    return skills


def defaults(report, binary, work, extra, supported, skills, label):
    db = work / "state.db"
    _, fields = info(binary, work, extra)
    empty = [rows(db, f"SELECT count(*) FROM {table}")[0][0] for table in (
        "walnut_memory", "_log WHERE kind='user'", "outbox", "_schedules", "_artifacts",
        "fs_entries WHERE kind='file'")]
    report.check(f"{label}: no chat, memory, custom skill, file or schedule remains",
                 counts(fields) == ZERO and empty == [0] * 6, f"{counts(fields)} {empty}")
    report.check(f"{label}: the workspace is at the supported version with the shipped skills",
                 fields.get("Schema") == f"{supported} (supported {supported})"
                 and {name: [section, body] for name, section, body in rows(db, "SELECT skill,section,body FROM skills")}
                 == skills, fields.get("Schema", ""))


def check_fresh(report, binary, work, extra, supported, skills):
    db = work / "state.db"
    before, count = content(db), len(backups(work))
    code, shown = prompt(binary, work, extra, ["--fresh"], [(ASK, b"y\n"), (CHAT, b"/exit\n")])
    target = saved_target(shown, db)
    want = [FRESH, f"Save {db} as {target}", f"Replace workspace {db}? [y/N] y", f"Saved {target}"]
    report.check("fresh accepted: the command prints the notice, the saved backup and the prompt",
                 code == 0 and target is not None and lines_of(shown)[:4] == want, " | ".join(lines_of(shown))[:360])
    defaults(report, binary, work, extra, supported, skills, "fresh accepted")
    files = backups(work)
    report.check("fresh accepted: the replaced rows are saved as one new managed backup",
                 target is not None and len(files) == count + 1 and files[-1] == Path(target)
                 and content(files[-1]) == before, f"{count} -> {len(files)}")
    return files[-1] if files else None


def check_fresh_missing(report, binary, work, extra, supported, skills):
    db = work / "state.db"
    count = len(backups(work))
    move_aside(db)
    code, shown = prompt(binary, work, extra, ["--fresh"], [(ASK, b"y\n"), (CHAT, b"/exit\n")])
    report.check("fresh on a missing workspace asks to create it",
                 code == 0 and lines_of(shown)[:2] == [FRESH, f"Create workspace {db}? [y/N] y"],
                 " | ".join(lines_of(shown))[:300])
    defaults(report, binary, work, extra, supported, skills, "fresh on a missing workspace")
    report.check("fresh on a missing workspace adds no backup", len(backups(work)) == count and db.is_file())


def main():
    parser = argparse.ArgumentParser(description="Check backup, restore and a fresh start of a workspace.")
    parser.add_argument("binary")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    skills = shipped()
    report = Report()
    with tempfile.TemporaryDirectory(prefix="walnut-backup-") as tmp, serve() as provider, \
            ThreadingHTTPServer(("127.0.0.1", 0), Sink) as sink:
        threading.Thread(target=sink.serve_forever, daemon=True).start()
        sink.hits, sink.lock = [], threading.Lock()
        work = Path(tmp) / "work"
        work.mkdir()
        extra = provider.env
        try:
            supported = check_start(report, binary, work, extra)
            keeper = plant(report, binary, work, extra, sink.server_port)
            first, copy = check_backup(report, binary, work, extra, keeper)
            check_pending(report, binary, work, extra, sink, first)
            restore_ok(report, binary, work, extra, "restore by path", ["restore", str(copy)], copy)
            check_cancellation(report, binary, work, extra, first)
            check_lock(report, binary, work, extra, "a reader during a restore", first, "BEGIN")
            check_lock(report, binary, work, extra, "a writer during a restore", first, "BEGIN IMMEDIATE")
            check_running(report, binary, work, extra, provider, first)
            check_missing(report, binary, work, extra, copy)
            if supported is not None:
                if FIXTURE.is_file():
                    check_old(report, binary, work, extra, supported)
                    restore_ok(report, binary, work, extra, "restore after an old backup", ["restore", first.stem], first)
                else:
                    report.check("the schema-9 fixture is present", False, str(FIXTURE))
                check_invalid(report, binary, work, extra, first, supported)
                saved = check_fresh(report, binary, work, extra, supported, skills)
                if saved:
                    restore_ok(report, binary, work, extra, "a restore undoes the fresh start", ["restore", saved.stem], saved)
                check_fresh_missing(report, binary, work, extra, supported, skills)
        finally:
            sink.shutdown()
    sys.exit(0 if report.done() else 1)


if __name__ == "__main__":
    main()
