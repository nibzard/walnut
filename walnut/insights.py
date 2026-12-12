import hashlib
import json
import os
import re


SCHEMA = """
CREATE TABLE IF NOT EXISTS _team_roots (
 task INTEGER PRIMARY KEY REFERENCES _team_tasks, path TEXT, device INTEGER, inode INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS _team_evidence (
 id INTEGER PRIMARY KEY, turn INTEGER, result INTEGER REFERENCES _log, source TEXT, sha256 TEXT, excerpt TEXT,
 UNIQUE(turn,source,sha256)
) STRICT;
CREATE INDEX IF NOT EXISTS _team_sources ON _team_evidence(turn);
CREATE TABLE IF NOT EXISTS _team_ratings (
 budget INTEGER PRIMARY KEY REFERENCES _team_budgets, rating INTEGER CHECK(rating IN (-1,1)), lesson TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS _team_drafts (
 id INTEGER PRIMARY KEY, turn INTEGER, result INTEGER REFERENCES _log, query TEXT UNIQUE, promoted TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS _team_reuse (
 draft INTEGER REFERENCES _team_drafts, turn INTEGER REFERENCES _log, PRIMARY KEY(draft,turn)
) STRICT;
CREATE TABLE IF NOT EXISTS _usage_turns (
 usage INTEGER PRIMARY KEY REFERENCES _usage, turn INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS _usage_by_turn ON _usage_turns(turn);
"""

REPORTS = {
    "evidence": "SELECT id,turn,source,substr(excerpt,1,160) preview FROM _team_evidence ORDER BY id DESC",
    "drafts": """SELECT d.id,d.turn,d.query,d.promoted FROM _team_drafts d JOIN _log l ON l.turn=d.turn AND l.kind='end'
                  LEFT JOIN _team_tasks t ON t.turn=d.turn WHERE t.id IS NULL OR t.state='done' ORDER BY d.id DESC""",
    "lessons": """SELECT b.id,b.tokens,count(*) assignments,sum(t.state='done') completed,
        group_concat(t.agent) agents,r.rating,r.lesson FROM _team_budgets b JOIN _team_tasks t ON t.budget=b.id
        LEFT JOIN _team_ratings r ON r.budget=b.id GROUP BY b.id ORDER BY b.id DESC""",
}


def root():
    info = os.stat(".")
    return os.getcwd(), info.st_dev, info.st_ino


def capture(db, turn, result, excerpts):
    for source, excerpt in excerpts:
        db.execute(
            "INSERT OR IGNORE INTO _team_evidence(turn,result,source,sha256,excerpt) VALUES (?,?,?,?,?)",
            (
                turn,
                result,
                source,
                hashlib.sha256(excerpt.encode()).hexdigest(),
                excerpt,
            ),
        )


def draft(db, turn, result, query):
    sql = query.strip().removesuffix(";")
    if (
        len(sql) <= 4000
        and not any(marker in sql for marker in (";", "'", '"', "--", "/*"))
        and re.match(r"(?is)^select\b.*\bfrom\s+[a-zA-Z]", sql)
    ):
        db.execute(
            """INSERT INTO _team_drafts(turn,result,query) VALUES (?,?,?)
            ON CONFLICT(query) DO UPDATE SET result=excluded.result,turn=excluded.turn""",
            (turn, result, sql),
        )

        db.execute(
            "INSERT OR IGNORE INTO _team_reuse SELECT id,? FROM _team_drafts WHERE query=?",
            (turn, sql),
        )


def learn(db, turn):
    drafts = db.execute(
        """SELECT d.id,d.query FROM _team_drafts d JOIN _team_reuse u ON d.id=u.draft
         JOIN _log l ON l.turn=u.turn AND l.kind='end' LEFT JOIN _team_tasks t ON t.turn=u.turn
         WHERE d.promoted IS NULL AND (t.id IS NULL OR t.state='done')
         AND d.id IN (SELECT draft FROM _team_reuse WHERE turn=?)
         GROUP BY d.id HAVING count(DISTINCT u.turn)>=2""",
        (turn,),
    ).fetchall()
    for number, query in drafts:
        table = re.search(r"(?i)\bfrom\s+([a-z][a-z0-9_]*)", query)[1].lower()
        name = table[:30] + "-query-" + hashlib.sha256(query.encode()).hexdigest()[:12]
        if not db.execute("SELECT 1 FROM skills WHERE skill=?", (name,)).fetchone():
            db.execute("INSERT INTO skills VALUES (?,'reads',?)", (name, query))
            db.execute("UPDATE _team_drafts SET promoted=? WHERE id=?", (name, number))


def promote(store, number, name):
    if not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]{0,63}", name):
        raise ValueError("use a short skill name")
    with store.tx():
        db = store.db
        row = db.execute(
            "SELECT query FROM ("
            + REPORTS["drafts"]
            + ") WHERE id=? AND promoted IS NULL",
            (number,),
        ).fetchone()
        if (
            not row
            or db.execute("SELECT 1 FROM skills WHERE skill=?", (name,)).fetchone()
        ):
            raise ValueError("choose a completed draft and a new skill name")
        with store.sandbox(store.config()["sql_timeout"], read_only=True):
            db.execute("EXPLAIN " + row[0]).fetchall()
        db.execute("INSERT INTO skills VALUES (?,'reads',?)", (name, row[0]))
        db.execute("UPDATE _team_drafts SET promoted=? WHERE id=?", (name, number))
    return "Saved skill " + name


def experience(db, prompt):
    terms = list(dict.fromkeys(re.findall(r"[a-z0-9_]{5,}", prompt.lower())))[:12]
    if not terms:
        return []
    return db.execute(
        """SELECT b.id,substr(t.task,1,140),t.agent,t.state,b.tokens,r.rating,substr(r.lesson,1,220)
        FROM _team_tasks t JOIN _team_budgets b ON t.budget=b.id
        LEFT JOIN _team_ratings r ON r.budget=b.id JOIN json_each(?) w ON instr(lower(t.task),w.value)
        WHERE t.finished IS NOT NULL GROUP BY t.id ORDER BY count(*) DESC,r.rating IS NOT NULL DESC,t.id DESC LIMIT 3""",
        (json.dumps(terms),),
    ).fetchall()


def stats(db, turn):
    tasks = db.execute(
        """SELECT t.id,t.agent,t.state,t.task,t.turn FROM _team_tasks t
        JOIN _team_budgets b ON b.id=t.budget WHERE b.scope=? ORDER BY t.id""",
        (f"turn:{turn}",),
    ).fetchall()
    turns = [turn, *(t[4] for t in tasks if t[4])]
    calls, tokens, cached, output, parent, luna = db.execute(
        """
        SELECT count(*),coalesce(sum(tok_in+tok_out),0),coalesce(sum(cached),0),coalesce(sum(tok_out),0),
        coalesce(sum(CASE WHEN m.turn=? THEN tok_in+tok_out ELSE 0 END),0),coalesce(sum(kind LIKE 'luna:%'),0)
        FROM _usage_turns m JOIN _usage u ON u.id=m.usage WHERE m.turn IN (SELECT value FROM json_each(?))""",
        (turn, json.dumps(turns)),
    ).fetchone()
    artifacts = db.execute(
        "SELECT count(*) FROM _artifacts WHERE turn_id IN (SELECT value FROM json_each(?))",
        (json.dumps(turns),),
    ).fetchone()[0]
    return dict(
        calls=calls,
        tokens=tokens,
        cached=cached,
        output=output,
        parent_tokens=parent,
        luna_calls=luna,
        agents=len(tasks),
        completed=sum(t[2] == "done" for t in tasks),
        artifacts=artifacts,
    ), tasks
