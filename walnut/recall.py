import json
import re

from .clock import recall_window

STOP = {
    "the",
    "and",
    "that",
    "with",
    "for",
    "this",
    "from",
    "what",
    "how",
    "can",
    "you",
    "are",
    "was",
    "were",
    "did",
    "about",
    "have",
    "had",
    "our",
    "last",
    "previous",
    "tell",
    "please",
    "would",
    "could",
    "should",
    "remember",
}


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
    recent = re.search(
        r"\b(last time|where (did we leave|were we)|catch me up|previous (chat|session)|recent work)\b", text, re.I
    )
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
        hits = db.execute(
            f"""SELECT u.session,u.turn,datetime(u.at,'unixepoch','localtime'),
            substr(question,1,200),substr(answer,1,450)
            FROM _recall JOIN _log u ON u.id=_recall.rowid
            WHERE {condition} ORDER BY {order} LIMIT 3""",
            params,
        ).fetchall()
        if hits or window:
            results["past chats (session, turn, local time, question, answer; up to 3)"] = hits
    matches = db.execute(
        """SELECT skill,section FROM skills JOIN json_each(?) AS term
        ON instr(' ' || replace(replace(lower(skill),'-',' '),'_',' '),' ' || term.value)>0
        OR instr(' ' || lower(section),' ' || term.value)>0
        GROUP BY skill,section ORDER BY max(lower(skill)=term.value) DESC,count(*) DESC,skill LIMIT 5""",
        (json.dumps(terms),),
    ).fetchall()
    if matches:
        results["matching skills"] = matches
    imports = db.execute("SELECT table_name,substr(headings,1,500) FROM _inputs ORDER BY rowid DESC LIMIT 4").fetchall()
    if imports:
        results["imports"] = imports
    return results


def select_context(db, candidates, choices):
    context = dict(candidates)
    for k in candidates:
        if k.startswith("past chats") and choices.get("memory", {}).get("probability", 1) < 0.25:
            del context[k]
    imports = context.pop("imports", None)
    if imports and choices.get("schema", {}).get("probability", 1) >= 0.4:
        context["import tables and headings (c1,c2,... in order)"] = imports
    skills = context.get("matching skills", [])
    chosen = choices.get("skill", {}).get("choice", "")
    if chosen == "none":
        context.pop("matching skills", None)
    elif chosen in map(str, range(len(skills))):
        skill, section = skills[int(chosen)]
        row = db.execute(
            "SELECT substr(body,1,1201) FROM skills WHERE skill=? AND section=?", (skill, section)
        ).fetchone()
        if row:
            context.pop("matching skills")
            context["skill" if len(row[0]) <= 1200 else "skill excerpt"] = [skill, section, row[0][:1200]]
    return context
