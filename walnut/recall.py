import re

from .clock import recall_window


STOP = set("the and that with for this from what how can you are was were did about have had our last previous tell please would could should remember".split())


def install(db):
    if db.execute("SELECT 1 FROM sqlite_schema WHERE name='_recall'").fetchone():
        return
    db.execute("CREATE VIRTUAL TABLE _recall USING fts5(question, answer, tokenize='porter unicode61')")
    db.execute("""INSERT INTO _recall(rowid,question,answer)
        SELECT u.id,json_extract(u.body,'$'),json_extract(e.body,'$.answer')
        FROM _log e JOIN _log u ON u.id=e.turn
        WHERE e.kind='end' AND u.kind='user' AND u.session NOT GLOB 'agent-*' AND u.session NOT GLOB 'scheduled-*'""")


def recall(db, session, text, requested):
    if session.startswith(("agent-", "scheduled-")):
        return {}
    terms = list(dict.fromkeys(t for t in re.findall(r"[^\W_]{3,48}", text.casefold()) if t not in STOP))[:12]
    window = recall_window(text, requested)
    recent = re.search(r"\b(last time|where (did we leave|were we)|catch me up|previous (chat|session)|recent work)\b", text, re.I)
    results = {}
    prefs = db.execute("SELECT substr(fact,1,300) FROM walnut_memory ORDER BY id DESC LIMIT 10").fetchall()
    if prefs:
        results["saved"] = [p[0] for p in prefs]
    if terms or recent or window:
        condition = "u.session<>?"
        order = "u.id DESC"
        params = (session,)
        if window:
            condition = "u.at>=? AND u.at<?"
            params = window
        elif not recent:
            condition += " AND _recall MATCH ?"
            order = "rank,u.id DESC"
            params += (" OR ".join(f'"{term}"' for term in terms),)
        hits = db.execute(f"""SELECT u.session,u.turn,datetime(u.at,'unixepoch','localtime'),
            substr(question,1,200),substr(answer,1,450)
            FROM _recall JOIN _log u ON u.id=_recall.rowid
            WHERE {condition} ORDER BY {order} LIMIT 3""", params).fetchall()
        if hits or window:
            results["past chats (session, turn, local time, question, answer; up to 3)"] = hits
    skills = db.execute("SELECT skill,section FROM skills WHERE skill NOT IN (SELECT skill FROM _skill_seeds) ORDER BY rowid DESC LIMIT 30")
    matches = [(s[:80], k[:100]) for s, k in skills if any(t in f"{s} {k}".casefold() for t in terms)]
    if matches:
        results["matching skills"] = matches[:5]
    return results
