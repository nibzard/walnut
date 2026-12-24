import argparse
import gzip
import hashlib
import json
import os
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "smoke" / "fixtures" / "schema-9.db.gz"
CODE_SKILLS = (("context_index", "context-index.sql"), ("recover_result", "recover-result.sql"))
CHECKS = {"outbox": "CHECK (status IN", "_wasm_effects": "CHECK ((response IS NULL)"}
RETIRED = {f"_team_{name}" for name in ("reviews", "facts", "ratings", "rates", "subscriptions", "peers", "policy",
                                        "outbox", "inbox", "refusals")}
PROBLEMS = {"outbox": "have an unknown status or a partial claim",
            "_wasm_effects": "have a response without a result flag, or the reverse"}
TAIL = ". The table keeps its old definition without checks. Review these rows with walnut sql."
BAD_OUTBOX = "INSERT INTO outbox(kind,payload,key,status,attempts) VALUES('webhook','{}','bad-status','weird',-1)"
BAD_CLAIM = ("INSERT INTO outbox(kind,payload,key,status,attempts,claim,claimed_until) "
             "VALUES('webhook','{}','bad-claim','pending',0,'owner',NULL)")
BAD_EFFECT = ("INSERT INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used) "
              "VALUES(1,'call-1',1,'kind','hash','{}','{}',NULL,0)")
BAD_BOTH = {"outbox": BAD_OUTBOX, "_wasm_effects": BAD_EFFECT}
FIX_OUTBOX = [("UPDATE outbox SET status='pending',attempts=0", ())]
FIX_EFFECT = [("UPDATE _wasm_effects SET ok=0", ())]
PROBES = [
    ("CREATE TABLE notes(id INTEGER PRIMARY KEY, body TEXT)", ()),
    ("INSERT INTO notes VALUES(1,'one'),(2,'two')", ()),
    ("INSERT INTO _log(id,session,turn,kind,body,at) VALUES(777001,'check-session',777001,'user',?,0)", ['"probe question"']),
    ("INSERT INTO _log(session,turn,kind,body,at) VALUES('check-session',777001,'end',?,1)", ['{"answer":"probe answer"}']),
    ("INSERT INTO outbox(kind,payload,key,status,attempts) VALUES('webhook','{\"probe\":1}','check-key-1','pending',0)", ()),
    ("INSERT INTO walnut_memory(fact) VALUES('probe fact')", ()),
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


def quoted(names):
    return ", ".join('"' + name.replace('"', '""') + '"' for name in names)


def sha(text):
    return hashlib.sha256((text or "").encode()).hexdigest()


def call(binary, work, *args):
    for folder in ("home", "tmp"):
        (work / folder).mkdir(exist_ok=True)
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LANG": "C.UTF-8", "HOME": str(work / "home"),
           "TMPDIR": str(work / "tmp"), "WALNUT_DB": str(work / "state.db")}
    child = subprocess.Popen([str(binary), *args], env=env, cwd=work, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
    try:
        out, err = child.communicate(timeout=120)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        out, err = child.communicate()
        err += "\ntimeout after 120 seconds"
        code = -999
    else:
        code = child.returncode
    finally:
        if child.poll() is None:
            child.kill()
        child.wait()
    return subprocess.CompletedProcess(args, code, out, err)


def readonly(path):
    db = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=30)
    db.execute("PRAGMA busy_timeout=30000")
    return db


def execute(path, statements):
    db = sqlite3.connect(path, timeout=30)
    last = None
    try:
        for statement, args in statements:
            last = db.execute(statement, args)
        db.commit()
    finally:
        db.close()
    return last


def tables(db):
    out = {}
    names = [row[0] for row in db.execute(
        "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")]
    for name in names:
        cols = [row[1] for row in db.execute(f"PRAGMA table_info({quoted([name])})")]
        rows = set()
        if cols:
            try:
                rows = {frozenset(zip(cols, (str(value) for value in row))) for row in
                        db.execute(f"SELECT {quoted(cols)} FROM {quoted([name])}")}
            except sqlite3.Error as error:
                rows = {f"error: {error}"}
        out[name] = (cols, rows)
    return out


def objects(db, table):
    return [(kind, name, " ".join((sql or "").split())) for kind, name, sql in db.execute(
        "SELECT type, name, sql FROM sqlite_schema WHERE tbl_name=? ORDER BY type, name", [table])]


def state(path):
    db = readonly(path)
    try:
        present = {row[0] for row in db.execute("SELECT name FROM sqlite_schema WHERE type='table'")}
        schema = {table: objects(db, table) for table in CHECKS if table in present}
        out = dict(
            version=db.execute("PRAGMA user_version").fetchone()[0], tables=tables(db), schema=schema,
            checks={table: any(CHECKS[table] in sql for _, _, sql in rows) for table, rows in schema.items()},
            skills={name: [section, body] for name, section, body in db.execute("SELECT skill, section, body FROM skills")},
            souls=[row[0] for row in db.execute("SELECT text FROM soul")],
            users=db.execute("SELECT count(*) FROM _log WHERE kind='user'").fetchone()[0],
            integrity=db.execute("PRAGMA integrity_check").fetchone()[0],
            fk=len(db.execute("PRAGMA foreign_key_check").fetchall()),
            dump=hashlib.sha256("\n".join(db.iterdump()).encode()).hexdigest())
    finally:
        db.close()
    return SimpleNamespace(**out)


def checked(snapshot):
    return set(snapshot.checks) == set(CHECKS) and all(snapshot.checks.values())


def holds(snapshot, table, column, value):
    _, rows = snapshot.tables[table]
    return any(dict(row).get(column) == str(value) for row in rows)


def backups(work):
    folder = work / "state.db.backups"
    return sorted(folder.glob("*.db")) if folder.is_dir() else []


def lost_rows(before, after):
    lost = []
    for table, (_, rows) in before.tables.items():
        if table in ("skills", "soul"):
            continue
        later = after.tables.get(table)
        if later is None:
            unused = table in RETIRED and not rows
            if not unused and not (table == "_team_identity" and "_team_peers" not in after.tables):
                lost.append(f"{table} was removed with {len(rows)} rows")
            continue
        gone = sum(not any(row <= other for other in later[1]) for row in rows)
        if gone:
            lost.append(f"{table} lost {gone} of {len(rows)} rows")
    if not set(before.skills) <= set(after.skills):
        lost.append(f"skills were removed: {sorted(set(before.skills) - set(after.skills))}")
    return lost


def changed_tables(before, after):
    return [f"{table} {len(rows)}->{len(after.tables[table][1])}" for table, (_, rows) in before.tables.items()
            if table in after.tables and rows != after.tables[table][1]]


def version_of(binary, work):
    found = re.search(r"Schema\s+(\d+) \(supported (\d+)\)", call(binary, work, "info").stdout)
    return (int(found[1]), int(found[2])) if found else (None, None)


def shipped(seeds):
    skills = {name: [section, body] for name, section, body in seeds["skills"]}
    skills.update({name: ["reads", (ROOT / "sql" / path).read_text()] for name, path in CODE_SKILLS})
    return skills


def check_fresh(report, binary, root, seeds):
    work = root / "fresh"
    work.mkdir()
    db = work / "state.db"
    done = call(binary, work, "sql", "select 1")
    if not db.is_file():
        report.check("a fresh workspace is created", False, done.stderr.strip()[:200])
        return None
    first = state(db)
    version, supported = version_of(binary, work)
    report.check("a fresh workspace is created with one notice",
                 done.returncode == 0 and done.stderr.strip() == f"Created workspace {db}", done.stderr.strip()[:200])
    report.check("a fresh workspace is at the supported version",
                 version == supported and first.version == supported,
                 f"schema {version}, supported {supported}, file {first.version}")
    report.check("a fresh workspace passes the SQLite checks", first.integrity == "ok" and first.fk == 0,
                 f"integrity {first.integrity}, {first.fk} foreign key errors")
    report.check("a fresh workspace holds the soul of sql/seeds.json and each shipped skill",
                 first.souls == [seeds["soul"]] and first.skills == shipped(seeds),
                 f"{len(first.skills)} skills, {len(first.souls)} souls")
    report.check("outbox and _wasm_effects have their checks", checked(first), str(first.checks))
    again = call(binary, work, "sql", "select 1")
    report.check("a second open changes nothing and adds no backup",
                 again.returncode == 0 and again.stderr == "" and state(db).dump == first.dump and not backups(work),
                 again.stderr.strip()[:160])
    return dict(db=db, state=first, supported=supported)


def check_future(report, binary, root, base, supported):
    work = root / "future"
    work.mkdir()
    shutil.copyfile(base, work / "state.db")
    execute(work / "state.db", [(f"PRAGMA user_version={supported + 1}", ())])
    before = state(work / "state.db")
    done = call(binary, work, "sql", "select 1")
    after = state(work / "state.db")
    report.check("a newer workspace is refused without a change",
                 done.returncode == 1 and f"workspace version {supported + 1} requires a newer Walnut" in done.stderr
                 and f"supported version {supported}" in done.stderr and after.dump == before.dump and not backups(work),
                 f"{done.returncode}, {done.stderr.strip()[:200]}")


def history(repo):
    def git(*args):
        return subprocess.run(["git", "-C", str(repo), *args], stdin=subprocess.DEVNULL, capture_output=True,
                              text=True, timeout=60)
    if git("rev-parse", "--git-dir").returncode != 0:
        return None
    out = []
    for rev in git("log", "--all", "--format=%H", "--", "sql/seeds.json").stdout.split():
        try:
            data = json.loads(git("show", f"{rev}:sql/seeds.json").stdout)
            out.append((rev[:7], data["soul"], [tuple(skill) for skill in data["skills"]]))
        except (ValueError, KeyError, TypeError):
            continue
    return out


def check_seeds(report, repo, commits, current, soul):
    if commits is None:
        report.check("the history of sql/seeds.json is available", False, f"no git repository at {repo}")
        return
    prior = json.loads((repo / "sql/previous-defaults.json").read_text())
    souls = {digest for name, _, digest in prior if not name}
    bodies = {(name, section, digest) for name, section, digest in prior if name}
    unlisted = []
    for rev, old_soul, skills in commits:
        if old_soul != soul and sha(old_soul) not in souls:
            unlisted.append(f"{rev} soul")
        unlisted += [f"{rev} {name}" for name, section, body in skills
                     if name in current and [section, body] != current[name]
                     and (name, section, sha(body)) not in bodies]
    report.check("each old shipped body and soul has a prior hash", not unlisted, ", ".join(unlisted)[:400])
    report.info(f"{len(commits)} commits of sql/seeds.json, {len(prior)} entries in sql/previous-defaults.json")


def check_history(report, binary, root, base, supported, commits, current, soul):
    if commits is None:
        return
    retired = set()
    for rev, old_soul, skills in commits:
        work = root / "history"
        work.mkdir()
        shutil.copyfile(base, work / "state.db")
        db = sqlite3.connect(work / "state.db")
        db.executescript(f"DELETE FROM skills; DELETE FROM _skill_seeds; DELETE FROM soul; "
                         f"PRAGMA user_version={supported - 1}")
        db.executemany("INSERT INTO skills VALUES(?,?,?)", skills)
        db.executemany("INSERT INTO _skill_seeds VALUES (?)", [(name,) for name, _, _ in skills])
        db.execute("INSERT INTO soul VALUES (?)", [old_soul])
        db.commit()
        db.close()
        done = call(binary, work, "sql", "select 1")
        after = state(work / "state.db")
        names = {name for name, _, _ in skills}
        retired |= names - set(current)
        stale = sorted(name for name in names & set(current) if after.skills.get(name) != current[name])
        report.check(f"commit {rev}: an upgrade replaces its shipped soul and bodies",
                     done.returncode == 0 and after.version == supported and not stale and after.souls == [soul],
                     f"{done.stderr.strip()[:120]} stale={stale} souls={len(after.souls)}")
        shutil.rmtree(work)
    report.info(f"skills of earlier commits that no longer ship: {sorted(retired)}")


def from_old(old, edits, custom_soul):
    def prepare(work, db):
        done = call(old, work, "sql", "select 1")
        if done.returncode != 0 or not db.is_file():
            return done
        statements = list(PROBES)
        statements += [("UPDATE skills SET body=body||' -- edited' WHERE skill=?", [name]) for name in sorted(edits)]
        statements.append(("INSERT INTO skills VALUES('custom_one','reads','SELECT 1')", ()))
        if custom_soul:
            statements.append(("UPDATE soul SET text='You are a custom soul.'", ()))
        execute(db, statements)
        return done
    return prepare


def from_real(source):
    def prepare(work, db):
        shutil.copyfile(source, db)
        for suffix in ("-wal", "-shm"):
            side = Path(str(source) + suffix)
            if side.is_file() and side.stat().st_size:
                shutil.copyfile(side, str(db) + suffix)
        return None
    return prepare


def matrix(report, binary, label, prepare, edits, soul_rule, supported, current, soul, known, probes):
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        db = work / "state.db"
        made = prepare(work, db)
        if not db.is_file():
            report.check(f"{label}: the old build makes a workspace", False,
                         (made.stderr if made else "").strip()[:200])
            return
        before = state(db)
        first = call(binary, work, "sql", "select 1")
        after = state(db)
        files = backups(work)
        same = before.version == supported
        report.check(f"{label}: first open succeeds", first.returncode == 0, first.stderr.strip()[:200])
        if same:
            report.check(f"{label}: a workspace at the supported version opens without a notice, a change or a backup",
                         first.stderr == "" and not files and after.dump == before.dump, first.stderr.strip()[:240])
        else:
            report.check(f"{label}: the upgrade prints one notice with both versions",
                         len(files) == 1 and first.stderr.strip() == f"Upgraded {db} from schema {before.version} to "
                         f"{supported} · backup {files[0]}", first.stderr.strip()[:240])
            report.check(f"{label}: workspace is at the supported version", after.version == supported,
                         f"{before.version} -> {after.version}")
        report.check(f"{label}: integrity_check and foreign keys pass", after.integrity == "ok" and after.fk == 0,
                     f"integrity {after.integrity}, {after.fk} foreign key errors")
        lost = lost_rows(before, after)
        report.check(f"{label}: no row of an old table is lost", not lost, "; ".join(lost)[:300])
        report.info(f"{label}: tables with changed or added rows: "
                    + (", ".join(changed_tables(before, after)) or "none"))
        report.check(f"{label}: user rows are kept", after.users == before.users, f"{before.users} -> {after.users}")
        if probes:
            kept = [holds(after, "outbox", "key", "check-key-1"), holds(after, "walnut_memory", "fact", "probe fact"),
                    holds(after, "notes", "id", 1), holds(after, "notes", "id", 2),
                    holds(after, "_log", "body", '{"answer":"probe answer"}')]
            report.check(f"{label}: rows of user tables are kept", all(kept))
        if same:
            report.check(f"{label}: a reopen adds no managed backup", not files, str([file.name for file in files]))
        else:
            saved = state(files[0]) if len(files) == 1 else None
            report.check(f"{label}: one managed backup holds the old version and its rows",
                         saved is not None and saved.version == before.version and saved.tables == before.tables,
                         f"{len(files)} file(s), version {saved.version if saved else None}")
        kept = {name: value for name, value in before.skills.items() if name not in current or name in edits}
        wrong = sorted(name for name, value in kept.items() if after.skills.get(name) != value)
        report.check(f"{label}: custom and edited skills are kept ({len(kept)})", not wrong, ", ".join(wrong))
        due = sorted((set(before.skills) & set(current)) - edits)
        stale = sorted(name for name in due if after.skills.get(name) != current[name])
        report.check(f"{label}: each unedited shipped skill takes the current body ({len(due)})", not stale,
                     ", ".join(stale))
        added = sorted(set(current) - set(before.skills))
        report.check(f"{label}: each new shipped skill is present ({len(added)})",
                     all(after.skills.get(name) == current[name] for name in added), ", ".join(added))
        default = before.souls == [soul] or (soul_rule != "custom" and len(before.souls) == 1
                                             and before.souls[0] in known)
        if soul_rule == "default" or default:
            report.check(f"{label}: the default soul takes the current soul", after.souls == [soul])
        else:
            report.check(f"{label}: a custom soul is kept", after.souls == before.souls)
        again = call(binary, work, "sql", "select 1")
        report.check(f"{label}: second open changes nothing and adds no backup",
                     again.returncode == 0 and again.stderr == "" and state(db).dump == after.dump
                     and len(backups(work)) == (0 if same else 1), again.stderr.strip()[:160])


def unconstrained(report, binary, supported, label, bad, repair):
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        db = work / "state.db"
        db.write_bytes(gzip.decompress(FIXTURE.read_bytes()))
        rows = {}
        for table, statement in bad.items():
            cursor = execute(db, [(statement, ())])
            rows[table] = str(cursor.lastrowid) if table == "outbox" else "1/call-1/1"
        before = state(db)
        done = call(binary, work, "sql", "select 1")
        after = state(db)
        lines = done.stderr.strip().splitlines()
        upgrade = [f"Upgraded {db} from schema {before.version} to {supported} · backup {path}"
                   for path in backups(work)]
        notices = [f"{table} rows {rows[table]} {PROBLEMS[table]}{TAIL}" for table in CHECKS if table in bad]
        report.check(f"{label}: the upgrade succeeds", done.returncode == 0 and after.version == supported,
                     f"{done.returncode}, {done.stderr.strip()[:200]}")
        report.check(f"{label}: each bad table gives one notice", lines == notices + upgrade, done.stderr.strip()[:400])
        report.check(f"{label}: the other table gets its check",
                     all(after.checks.get(table) for table in CHECKS if table not in bad), str(after.checks))
        if bad:
            report.check(f"{label}: no bad row changes",
                         all(before.tables[table] == after.tables[table] for table in bad))
            report.check(f"{label}: a table with a bad row keeps its definition",
                         all(before.schema[table] == after.schema[table] for table in bad))
        execute(db, repair + [(f"PRAGMA user_version={supported - 1}", ())])
        middle = state(db)
        done = call(binary, work, "sql", "select 1")
        after = state(db)
        report.check(f"{label}: each table gets its check at the next upgrade",
                     done.returncode == 0 and after.version == supported and checked(after)
                     and "keeps its old definition" not in done.stderr, done.stderr.strip()[:200])
        report.check(f"{label}: the rebuild keeps each row, column and index",
                     all(middle.tables[table] == after.tables[table] and {name for _, name, _ in middle.schema[table]}
                         == {name for _, name, _ in after.schema[table]} for table in CHECKS))
        try:
            execute(db, [(statement, ()) for statement in BAD_BOTH.values()])
            rejected = False
        except sqlite3.IntegrityError:
            rejected = True
        report.check(f"{label}: each check rejects a bad row", rejected)


def main():
    parser = argparse.ArgumentParser(description="Check workspace upgrades, prior seeds and invalid old data.")
    parser.add_argument("binary")
    parser.add_argument("old", nargs="*", help="LABEL=PATH of an older build; the script makes a workspace with it")
    parser.add_argument("--real", help="a copy of a real workspace")
    parser.add_argument("--history", help="a git checkout with the history of sql/seeds.json (default: the repository)")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    seeds = json.loads((ROOT / "sql/seeds.json").read_text())
    report = Report()
    with tempfile.TemporaryDirectory(prefix="walnut-upgrade-") as tmp:
        root = Path(tmp)
        fresh = check_fresh(report, binary, root, seeds)
        if fresh and fresh["supported"] is not None:
            supported, current, soul = fresh["supported"], fresh["state"].skills, seeds["soul"]
            check_future(report, binary, root, fresh["db"], supported)
            repo = Path(args.history) if args.history else ROOT
            commits = history(repo)
            check_seeds(report, repo, commits, current, soul)
            check_history(report, binary, root, fresh["db"], supported, commits, current, soul)
            known = {old_soul for _, old_soul, _ in commits or []}
            for item in args.old:
                label, _, path = item.partition("=")
                if not path:
                    report.check(f"{label}: the argument has the form LABEL=PATH", False)
                    continue
                old = str(Path(path).resolve(strict=True))
                for case, edits, custom in (("plain", set(), False), ("edited", {"artifacts", "local_files"}, True)):
                    matrix(report, binary, f"{label} {case}", from_old(old, edits, custom), edits,
                           "custom" if custom else "default", supported, current, soul, known, True)
            if args.real:
                matrix(report, binary, "real copy", from_real(Path(args.real).resolve(strict=True)), set(), "auto",
                       supported, current, soul, known, False)
            if FIXTURE.is_file():
                unconstrained(report, binary, supported, "a clean old workspace", {}, [])
                unconstrained(report, binary, supported, "a bad outbox status", {"outbox": BAD_OUTBOX}, FIX_OUTBOX)
                unconstrained(report, binary, supported, "a partial outbox claim", {"outbox": BAD_CLAIM},
                              [("UPDATE outbox SET claim=NULL", ())])
                unconstrained(report, binary, supported, "a bad _wasm_effects row", {"_wasm_effects": BAD_EFFECT},
                              FIX_EFFECT)
                unconstrained(report, binary, supported, "two bad tables", BAD_BOTH, FIX_OUTBOX + FIX_EFFECT)
            else:
                report.check("the schema-9 fixture is present", False, str(FIXTURE))
    sys.exit(0 if report.done() else 1)


if __name__ == "__main__":
    main()
