import contextlib
import hashlib
import json
import os
import sqlite3 as sq
import tempfile
import time

from . import insights, recall, team
from .skills import PREVIOUS, SKILLS

NOW = "((julianday('now') - 2440587.5) * 86400.0)"

CHAT_USER = "kind='user' AND session NOT GLOB 'scheduled-*' AND session NOT GLOB 'agent-*'"
OPEN_TURNS = """
SELECT session, max(turn) AS open_turn FROM _log WHERE turn > 0 GROUP BY session
HAVING max(CASE WHEN kind = 'end' THEN turn END) IS NOT max(turn)
"""

WORLD = f"""
CREATE TABLE IF NOT EXISTS walnut_memory (id INTEGER PRIMARY KEY AUTOINCREMENT, fact TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE IF NOT EXISTS soul (text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS skills (skill TEXT NOT NULL, section TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (skill, section));
CREATE TABLE IF NOT EXISTS outbox (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, payload JSON NOT NULL, key TEXT UNIQUE,
  status TEXT NOT NULL DEFAULT 'pending', attempts INT NOT NULL DEFAULT 0, error TEXT, at REAL DEFAULT {NOW});
"""

HARNESS = """
CREATE TABLE IF NOT EXISTS _skill_runs (
  turn INTEGER, call_id TEXT, skill TEXT, language TEXT, code TEXT, version TEXT, usage_id INTEGER,
  result_id INTEGER, ok INTEGER, seconds REAL, PRIMARY KEY(turn, call_id)
) STRICT;
CREATE TABLE IF NOT EXISTS _decisions (
  turn INTEGER, call_id TEXT, item ANY, model TEXT, question TEXT, input TEXT, answer TEXT,
  PRIMARY KEY(turn, call_id, item)
) STRICT;
CREATE INDEX IF NOT EXISTS _decision_cache ON _decisions(model, question, input) WHERE answer IS NOT NULL;
CREATE TABLE IF NOT EXISTS _skill_seeds (skill TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS _log (id INTEGER PRIMARY KEY, session TEXT NOT NULL, turn INT NOT NULL, kind TEXT NOT NULL, body JSON, at REAL);
CREATE INDEX IF NOT EXISTS _log_session ON _log (session, id);
CREATE INDEX IF NOT EXISTS _log_session_turn ON _log (session, turn);
CREATE INDEX IF NOT EXISTS _log_summary ON _log (session) WHERE kind = 'summary';
CREATE TABLE IF NOT EXISTS _wakeups (
    turn_id INTEGER PRIMARY KEY REFERENCES _log(id),
    due_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS _wakeups_due ON _wakeups(due_at,turn_id);
CREATE TABLE IF NOT EXISTS _usage (id INTEGER PRIMARY KEY, session TEXT, kind TEXT, model TEXT, tok_in INT, cached INT, tok_out INT, secs REAL, at REAL);
CREATE TABLE IF NOT EXISTS _undo (id INTEGER PRIMARY KEY, turn INT NOT NULL, sql TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _runs (session TEXT PRIMARY KEY, owner TEXT, until REAL);
CREATE TABLE IF NOT EXISTS _config (k TEXT PRIMARY KEY, v);
CREATE TABLE IF NOT EXISTS _secrets (name TEXT PRIMARY KEY, value TEXT NOT NULL, hosts TEXT NOT NULL);
"""

SOUL = "You are Walnut, a small and careful agent. You answer briefly and plainly."

DEFAULTS = {
    "auto_skills": 1,
    "team_workers": 4,
    **{"team_" + k: v for k, v in team.LIMITS.items()},
    "recall": 1,
    "model": "gpt-6.2-sol",
    "luna": "gpt-6-luna",
    "route": 1,
    "luna_review": 1,
    "luna_workers": 12,
    "effort": "medium",
    "effort_mode": "auto",
    "compact_at": 0,
    "context_window": 0,
    "team_cents_per_million": 0,
    "max_rows": 50,
    "max_chars": 8000,
    "sql_timeout": 10.0,
    "lease": 120,
}

NAME_ARGS = {
    sq.SQLITE_INSERT: (0,),
    sq.SQLITE_UPDATE: (0,),
    sq.SQLITE_DELETE: (0,),
    sq.SQLITE_CREATE_TABLE: (0,),
    sq.SQLITE_DROP_TABLE: (0,),
    sq.SQLITE_CREATE_VIEW: (0,),
    sq.SQLITE_DROP_VIEW: (0,),
    sq.SQLITE_CREATE_INDEX: (0, 1),
    sq.SQLITE_DROP_INDEX: (0, 1),
    sq.SQLITE_CREATE_TRIGGER: (0, 1),
    sq.SQLITE_DROP_TRIGGER: (0, 1),
    sq.SQLITE_ALTER_TABLE: (1,),
    sq.SQLITE_CREATE_VTABLE: (0,),
    sq.SQLITE_DROP_VTABLE: (0,),
    sq.SQLITE_REINDEX: (0,),
    sq.SQLITE_ANALYZE: (0,),
}
DENIED = {
    sq.SQLITE_ATTACH,
    sq.SQLITE_DETACH,
    sq.SQLITE_TRANSACTION,
    sq.SQLITE_SAVEPOINT,
    sq.SQLITE_CREATE_TEMP_TABLE,
    sq.SQLITE_CREATE_TEMP_INDEX,
    sq.SQLITE_CREATE_TEMP_TRIGGER,
    sq.SQLITE_CREATE_TEMP_VIEW,
    sq.SQLITE_DROP_TEMP_TABLE,
    sq.SQLITE_DROP_TEMP_INDEX,
    sq.SQLITE_DROP_TEMP_TRIGGER,
    sq.SQLITE_DROP_TEMP_VIEW,
}
READ_PRAGMAS = {
    "table_info",
    "table_xinfo",
    "table_list",
    "index_list",
    "index_info",
    "index_xinfo",
    "foreign_key_list",
    "data_version",
}
READABLE = {"_log", "_usage", "_config", "_inputs", "_decisions", "_helpers", "_skill_runs"}
APPEND_ONLY = {"outbox"}
DESTRUCTIVE = {
    sq.SQLITE_DELETE,
    sq.SQLITE_UPDATE,
    sq.SQLITE_DROP_TABLE,
    sq.SQLITE_DROP_VIEW,
    sq.SQLITE_DROP_INDEX,
    sq.SQLITE_DROP_TRIGGER,
    sq.SQLITE_DROP_VTABLE,
    sq.SQLITE_ALTER_TABLE,
}
UNDO_DDL = {
    sq.SQLITE_CREATE_TABLE: "TABLE",
    sq.SQLITE_CREATE_VTABLE: "TABLE",
    sq.SQLITE_CREATE_VIEW: "VIEW",
    sq.SQLITE_CREATE_INDEX: "INDEX",
    sq.SQLITE_CREATE_TRIGGER: "TRIGGER",
}
SCHEMA_CHANGE = {sq.SQLITE_CREATE_TABLE, sq.SQLITE_DROP_TABLE, sq.SQLITE_ALTER_TABLE}


def ident(name):
    return '"' + name.replace('"', '""') + '"'


def literal(text):
    return "'" + text.replace("'", "''") + "'"


class Store:
    def __init__(self, path):
        self.path = str(path)
        self.db = sq.connect(self.path, isolation_level=None, check_same_thread=False, timeout=30)
        for pragma in ("journal_mode = WAL", "synchronous = FULL", "foreign_keys = ON", "recursive_triggers = ON"):
            self.db.execute(f"PRAGMA {pragma}")
        with self.tx():
            for stmt in filter(str.strip, (WORLD + HARNESS + team.SCHEMA + insights.SCHEMA).split(";\n")):
                self.db.execute(stmt)
            recall.install(self.db)
            if self.db.execute("INSERT OR IGNORE INTO _skill_seeds VALUES ('_general_skills_v2')").rowcount:
                for key, digest in PREVIOUS.items():
                    row = self.db.execute("SELECT body FROM skills WHERE skill=? AND section=?", key).fetchone()
                    if row and hashlib.sha256(row[0].encode()).hexdigest() == digest:
                        self.db.execute("DELETE FROM skills WHERE skill=? AND section=?", key)
                        self.db.execute("DELETE FROM _skill_seeds WHERE skill=?", key[:1])
            if self.db.execute("INSERT OR IGNORE INTO _skill_seeds VALUES ('_team_defaults_v3')").rowcount:
                skill, section, body = next(item for item in SKILLS if item[0] == "team")
                old = self.db.execute(
                    "SELECT body FROM skills WHERE skill=? AND section=?", (skill, section)
                ).fetchone()
                if old and hashlib.sha256(old[0].encode()).hexdigest() in {
                    "a6d06cdf863757298aed96cbda707515f0ee6a4b744afd8613fbc8f6dda65ee2",
                    "9112c70342abba84a46cf0b2d1f6f6732a869bef90427fbbb8786649c70a5ea7",
                }:
                    self.db.execute("UPDATE skills SET body=? WHERE skill=? AND section=?", (body, skill, section))
            update_luna = self.db.execute("INSERT OR IGNORE INTO _skill_seeds VALUES ('_luna_defaults_v2')").rowcount
            for skill, section, body in SKILLS:
                if update_luna and skill == "luna":
                    old = self.db.execute(
                        "SELECT body FROM skills WHERE skill=? AND section=?", (skill, section)
                    ).fetchone()
                    if (
                        old
                        and hashlib.sha256(old[0].encode()).hexdigest()
                        == "92ed6e5c7eabc5d0ec3bd52ee772e07809b253e0e025b8aa7814d89075e9426b"
                    ):
                        self.db.execute("UPDATE skills SET body=? WHERE skill=? AND section=?", (body, skill, section))
                if self.db.execute("INSERT OR IGNORE INTO _skill_seeds VALUES (?)", (skill,)).rowcount:
                    self.db.execute("INSERT OR IGNORE INTO skills VALUES (?, ?, ?)", (skill, section, body))
            if not self.db.execute("SELECT 1 FROM soul").fetchone():
                self.db.execute("INSERT INTO soul VALUES (?)", (SOUL,))
        self.db.execute("CREATE TEMP TABLE IF NOT EXISTS _turn (n, destructive INTEGER NOT NULL)")
        self.db.execute("INSERT INTO temp._turn SELECT NULL, 0 WHERE NOT EXISTS (SELECT 1 FROM temp._turn)")
        self.install_undo()

    def backup(self, path):
        with tempfile.NamedTemporaryFile(dir=path.parent) as snapshot:
            with contextlib.closing(sq.connect(snapshot.name)) as destination:
                self.db.backup(destination)
            os.link(snapshot.name, path)

    @contextlib.contextmanager
    def tx(self):
        if self.db.in_transaction:
            yield
            return
        self.db.execute("BEGIN IMMEDIATE")
        try:
            yield
            self.db.execute("COMMIT")
        except BaseException:
            if self.db.in_transaction:
                self.db.execute("ROLLBACK")
            raise

    @contextlib.contextmanager
    def sandbox(self, timeout, *, read_only=False, delivery=False):
        seen, end = [], time.monotonic() + timeout

        def authorize(action, a, b, schema, origin):
            if read_only and action not in {
                sq.SQLITE_SELECT,
                sq.SQLITE_READ,
                sq.SQLITE_FUNCTION,
                sq.SQLITE_RECURSIVE,
                sq.SQLITE_PRAGMA,
            }:
                return sq.SQLITE_DENY
            harness_trigger = (origin or "").startswith("_")
            if harness_trigger:
                return sq.SQLITE_OK
            if action in DENIED or schema == "temp":
                return sq.SQLITE_DENY
            if action == sq.SQLITE_PRAGMA:
                return sq.SQLITE_OK if a in READ_PRAGMAS else sq.SQLITE_DENY
            if action == sq.SQLITE_FUNCTION:
                return sq.SQLITE_DENY if b == "load_extension" else sq.SQLITE_OK
            if action == sq.SQLITE_READ:
                return (
                    sq.SQLITE_DENY
                    if a.startswith("_") and a not in READABLE and a not in team.READABLE
                    else sq.SQLITE_OK
                )
            if action in NAME_ARGS:
                names = [(a, b)[i] for i in NAME_ARGS[action] if (a, b)[i]]
                if any(n.lower().startswith("_") for n in names):
                    return sq.SQLITE_DENY
                if any(n.lower() in APPEND_ONLY for n in names) and (action != sq.SQLITE_INSERT or not delivery):
                    return sq.SQLITE_DENY
                seen.append((action, names[0]))
            return sq.SQLITE_OK

        self.db.set_authorizer(authorize)
        self.db.set_progress_handler(lambda: time.monotonic() > end, 10_000)
        try:
            yield seen
        finally:
            self.db.set_authorizer(None)
            self.db.set_progress_handler(None, 0)

    def install_undo(self):
        for (name,) in self.db.execute(
            "SELECT name FROM sqlite_temp_master WHERE type = 'trigger' AND name LIKE '\\_undo\\_%' ESCAPE '\\'"
        ).fetchall():
            self.db.execute(f"DROP TRIGGER temp.{ident(name)}")
        tables = self.db.execute(
            "SELECT name, wr FROM pragma_table_list WHERE schema = 'main' AND type = 'table' "
            "AND name NOT LIKE '\\_%' ESCAPE '\\' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'"
        ).fetchall()
        for i, (table, without_rowid) in enumerate(tables):
            table_name = ident(table)
            self.db.execute(
                f"CREATE TEMP TRIGGER _undo_guard_{i} BEFORE DELETE ON main.{table_name} "
                "WHEN EXISTS (SELECT 1 FROM temp._turn WHERE n IS NOT NULL AND destructive = 0) "
                "BEGIN SELECT RAISE(ABORT, 'this turn needs --allow-destructive permission'); END"
            )
            if without_rowid:
                continue
            cols = [r[0] for r in self.db.execute("SELECT name FROM pragma_table_info(?)", (table,))]
            t = ident(table)
            names = ", ".join(map(ident, cols))
            values = " || ',' || ".join(f"quote(OLD.{ident(c)})" for c in cols)
            sets = " || ', ' || ".join(f"{literal(ident(c) + ' = ')} || quote(OLD.{ident(c)})" for c in cols)
            inverse = {
                "INSERT": f"{literal(f'DELETE FROM {t} WHERE rowid = ')} || NEW.rowid",
                "DELETE": f"{literal(f'INSERT INTO {t} (rowid, {names}) VALUES (')} || OLD.rowid || ',' || {values} || ')'",
                "UPDATE": f"{literal(f'UPDATE {t} SET ')} || {sets} || ', rowid = ' || OLD.rowid || ' WHERE rowid = ' || NEW.rowid",
            }
            for op, expr in inverse.items():
                self.db.execute(
                    f"CREATE TEMP TRIGGER _undo_{i}_{op.lower()} AFTER {op} ON main.{t} BEGIN "
                    f"INSERT INTO _undo (turn, sql) SELECT n, {expr} FROM temp._turn WHERE n IS NOT NULL; END"
                )

    def set_turn(self, turn, destructive=False):
        self.db.execute("UPDATE temp._turn SET n = ?, destructive = ?", (turn, destructive))

    def after(self, turn, seen):
        for action, name in seen:
            if action in UNDO_DDL:
                self.db.execute(
                    "INSERT INTO _undo (turn, sql) VALUES (?, ?)",
                    (turn, f"DROP {UNDO_DDL[action]} IF EXISTS {ident(name)}"),
                )
        if any(a in SCHEMA_CHANGE for a, _ in seen):
            self.install_undo()
        lost = sorted({n for a, n in seen if a in (sq.SQLITE_DROP_TABLE, sq.SQLITE_ALTER_TABLE, sq.SQLITE_DROP_VTABLE)})
        return f"\n(not undoable: {', '.join(lost)})" if lost else ""

    def undo(self, turn=None):
        with self.tx():
            turn = turn or self.db.execute("SELECT max(turn) FROM _undo").fetchone()[0]
            rows = self.db.execute("SELECT sql FROM _undo WHERE turn = ? ORDER BY id DESC", (turn,)).fetchall()
            self.set_turn(None)
            for (stmt,) in rows:
                self.db.execute(stmt)
            self.db.execute("DELETE FROM _undo WHERE turn = ?", (turn,))
            self.install_undo()
        return turn, len(rows)

    def log(self, session, turn, kind, body=None):
        if kind == "end" and not session.startswith(("agent-", "scheduled-")):
            self.db.execute(
                "INSERT INTO _recall(rowid,question,answer) SELECT id,json_extract(body,'$'),? FROM _log WHERE id=? AND kind='user'",
                (body["answer"], turn),
            )
        return self.db.execute(
            "INSERT INTO _log (session, turn, kind, body, at) VALUES (?, ?, ?, ?, ?)",
            (session, turn, kind, json.dumps(body), time.time()),
        ).lastrowid

    def rows(self, session, turn=None, since=0):
        q = (
            "SELECT id, turn, kind, body FROM _log WHERE session = ? AND id >= ?"
            + (" AND turn = ?" if turn else "")
            + " ORDER BY id"
        )
        return [
            (i, t, k, json.loads(b))
            for i, t, k, b in self.db.execute(q, (session, since, turn) if turn else (session, since))
        ]

    def usage(self, session, kind, model, u, secs):
        self.db.execute(
            "INSERT INTO _usage (session, kind, model, tok_in, cached, tok_out, secs, at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            (
                session,
                kind,
                model,
                u.get("input_tokens", 0),
                (u.get("input_tokens_details") or {}).get("cached_tokens", 0),
                u.get("output_tokens", 0),
                round(secs, 2),
                time.time(),
            ),
        )

        self.db.execute(
            "INSERT INTO _usage_turns SELECT last_insert_rowid(),turn FROM _log WHERE session=? AND kind='user' ORDER BY id DESC LIMIT 1",
            (session,),
        )
        if session.startswith(team.PREFIX):
            self.db.execute(
                "UPDATE _team_budgets SET tokens=tokens+? WHERE id=(SELECT budget FROM _team_tasks WHERE session=?)",
                (u.get("input_tokens", 0) + u.get("output_tokens", 0), session),
            )

    def open_turns(self):
        return self.db.execute(OPEN_TURNS).fetchall()

    def open_turn(self, session):
        row = self.db.execute(f"SELECT open_turn FROM ({OPEN_TURNS}) WHERE session = ?", (session,)).fetchone()
        return row[0] if row else None

    def claim(self, session, owner, secs):
        with self.tx():
            row = self.db.execute("SELECT owner, until FROM _runs WHERE session = ?", (session,)).fetchone()
            if row and row[0] != owner and row[1] > time.time():
                return False
            self.db.execute(
                "INSERT INTO _runs VALUES (?, ?, ?) ON CONFLICT (session) DO UPDATE SET owner = excluded.owner, "
                "until = excluded.until",
                (session, owner, time.time() + secs),
            )
        return True

    def renew(self, session, owner, secs):
        with self.tx():
            return bool(
                self.db.execute(
                    "UPDATE _runs SET until = ? WHERE session = ? AND owner = ?",
                    (time.time() + secs, session, owner),
                ).rowcount
            )

    def release(self, session, owner):
        with self.tx():
            self.db.execute("UPDATE _runs SET until = 0 WHERE session = ? AND owner = ?", (session, owner))

    def config(self):
        cfg = dict(DEFAULTS)
        for k, v in self.db.execute("SELECT k, v FROM _config"):
            if k not in ("reflect", "learn_after"):
                cfg[k] = type(DEFAULTS[k])(v) if k in DEFAULTS else v
        return cfg
