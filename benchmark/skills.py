import hashlib
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "smoke"))
from fake_provider import Handler, decision

SESSION = "agent-main"
VERIFY = ("Independently verify these results against the original sources. Inspect files directly "
          "when granted. Cite sources. Report disagreements and evidence.")
RESULTS = []
BINARY = None
Done = lambda code, out, err: (code, out, err)  # noqa: E731
RUNTIME = next((path for path in [os.environ.get("WALNUT_CPYTHON_WASM"),
                                  Path.home() / ".cache/walnut/cpython-wasi"] if path), None)


class Provider(Handler):
    def do_POST(self):
        if self.path != "/decisions":
            return super().do_POST()
        server = self.server
        data = self.rfile.read(int(self.headers["Content-Length"]))
        with server.lock:
            server.requests.append(dict(path=self.path, body=json.loads(data or b"{}")))
            reply = server.decisions.pop(0) if server.decisions else dict(answers={})
        if reply.get("status"):
            self.send_error(reply["status"])
            return
        answers = reply.get("raw") or [decision(name, answer) for name, answer in reply.get("answers", {}).items()]
        self.send(dict(answers=answers, usage=dict(input_tokens=10, output_tokens=1)))


class Lab:
    def __init__(self, config=None):
        self.tmp = tempfile.TemporaryDirectory(prefix="walnut-skills-")
        self.root = Path(self.tmp.name)
        self.home, self.work = self.root / "home", self.root / "work"
        self.home.mkdir(mode=0o700)
        self.work.mkdir()
        self.db = self.root / "state.db"
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
        self.server.replies = []
        self.server.decisions = []
        self.server.final = "done"
        self.server.hook = None
        self.server.requests = []
        self.server.request_bytes = 0
        self.server.lock = threading.Lock()
        self.server.paused = threading.Event()
        self.server.release = threading.Event()
        self.env = dict(PATH=os.environ.get("PATH", "/usr/bin:/bin"), HOME=str(self.home),
                        WALNUT_DB=str(self.db), WALNUT_NO_STATUS="1", LANG="C.UTF-8",
                        OPENAI_API_KEY="offline", TMPDIR=str(self.root),
                        OPENAI_BASE_URL=f"http://127.0.0.1:{self.server.server_port}")
        if RUNTIME and Path(RUNTIME).is_dir():
            self.env["WALNUT_CPYTHON_WASM"] = str(RUNTIME)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        try:
            self.run("sql", "select 1")
            for key, value in dict(config or {}).items():
                self.run("config", key, str(value))
        except Exception:
            self.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.tmp.cleanup()

    def run(self, *args, timeout=120):
        done = subprocess.run([BINARY, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=timeout)
        return Done(done.returncode, done.stdout, done.stderr)

    def ask(self, prompt, *replies, decisions=(), session="main", status=0, timeout=120):
        self.server.replies = list(replies)
        self.server.decisions = list(decisions)
        before = len(self.server.requests)
        done = self.run("run", "--session", session, prompt, timeout=timeout)
        self.last = self.server.requests[before:]
        if status is not None and done[0] != status:
            raise AssertionError(f"exit {done[0]} for {prompt!r}: {done[1][-300:]!r} {done[2][-300:]!r}")
        return done

    def rows(self, sql, params=()):
        con = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        con.create_function("walnut_sha256", 1, lambda v: None if v is None else sha256(
            v if isinstance(v, bytes) else str(v).encode()), deterministic=True)
        try:
            return con.execute(sql, params).fetchall()
        finally:
            con.close()

    def owner(self, sql):
        done = self.run("sql", sql)
        if done[0] != 0:
            raise AssertionError(f"walnut sql {sql!r}: exit {done[0]} {done[2][-200:]!r}")
        return done[1]

    def one(self, sql, params=()):
        rows = self.rows(sql, params)
        return rows[0][0] if rows else None

    def write(self, *statements):
        con = sqlite3.connect(self.db)
        try:
            for sql in statements:
                con.executescript(sql)
            con.commit()
        finally:
            con.close()

    def change(self, sql, params=()):
        con = sqlite3.connect(self.db)
        try:
            con.execute(sql, params)
            con.commit()
        finally:
            con.close()

    def paths(self, requests=None):
        return [request["path"] for request in (self.last if requests is None else requests)]

    def model_requests(self, requests=None):
        return [request["body"] for request in (self.last if requests is None else requests)
                if request["path"] == "/responses"]

    def decision_requests(self, requests=None):
        return [request["body"] for request in (self.last if requests is None else requests)
                if request["path"] == "/decisions"]

    def output(self, call):
        rows = self.rows("SELECT body->>'output' FROM _log WHERE kind='result' AND body->>'call_id'=? ORDER BY id DESC LIMIT 1", [call])
        return rows[0][0] if rows else None

    def context(self, turn, session=SESSION):
        merged = {}
        for (body,) in self.rows("SELECT body FROM _log WHERE session=? AND turn=? AND kind='context' ORDER BY id", [session, turn]):
            merged.update(json.loads(body))
        return merged

    def route(self, turn, session=SESSION):
        rows = self.rows("SELECT body FROM _log WHERE session=? AND turn=? AND kind='route'", [session, turn])
        return json.loads(rows[0][0]) if rows else None

    def answers(self, turn):
        return [json.loads(body)["answer"] for (body,) in self.rows(
            "SELECT body FROM _log WHERE session=? AND turn=? AND kind='end'", [SESSION, turn])]

    def turn(self, session=SESSION):
        return self.one("SELECT max(turn) FROM _log WHERE session=?", [session])

    def skills(self, prefix):
        return self.rows("SELECT section,body FROM skills WHERE skill LIKE ? ORDER BY skill,section", [prefix + "%"])

    def specs(self):
        return self.rows("SELECT skill,template,source,checked_turn,checks,retired FROM _specializations ORDER BY skill")

    def inputs(self, call):
        return self.rows("SELECT turn,call_id,value FROM _skill_inputs WHERE call_id=?", [call])

    def runs(self, call):
        return self.rows("SELECT skill,language,code,version,ok,result_id IS NOT NULL,usage_id IS NOT NULL FROM _skill_runs WHERE call_id=?", [call])

    def seeds(self, skill):
        return [row for (body,) in self.rows("SELECT body FROM skills WHERE skill=? AND section IN ('reads','sql')", [skill])
                for row in self.rows(body)]


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f" :: {detail}"), flush=True)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def text(value):
    return {"text": value}


CHANGES = json.dumps([{"find": "7 bolts", "replace": "7 bolts and 2 nuts"}])

def call(language, code, name="step"):
    return {"exec": {"language": language, "code": code}, "id": name}


def snapshot(body):
    items = [item for item in body["input"] if isinstance(item, dict) and item.get("role") == "user"
             and str(item.get("content", "")).startswith("Current workspace snapshot")]
    return items[-1]["content"] if items else ""


INVOICES = ("CREATE TABLE invoices(id INTEGER PRIMARY KEY, days INTEGER); "
            "INSERT INTO invoices(days) VALUES (5),(25),(35),(45),(65),(95);")
FILTER = "SELECT count(*) FROM invoices WHERE days > :value"
STALE = "error: stale learned skill, inspect the schema and run a fresh read"


def older(days):
    return call("reads", f"SELECT count(*) FROM invoices WHERE days > {days}")


def learned():
    with Lab({"route": 0, "luna_review": 0}) as lab:
        lab.write(INVOICES)
        done = lab.ask("count the invoices older than 30 days", older(30), text("4 invoices"))
        check("a first read of a filter shape is one recorded example and no skill",
              done[0] == 0 and lab.rows("SELECT template,value,source FROM _read_examples") == [(FILTER, 30, "invoices")]
              and lab.specs() == [] and lab.skills("invoices") == [],
              (done[1][-200:], lab.rows("SELECT * FROM _read_examples"), lab.specs()))
        done = lab.ask("count the invoices older than 60 days", older(60), text("2 invoices"))
        specs, rows = lab.specs(), lab.skills("invoices-filter-%")
        check("the same read with one other integer teaches a filter skill",
              done[0] == 0 and len(specs) == 1
              and (specs[0][0][:16], specs[0][1], specs[0][2], specs[0][4], specs[0][5]) == ("invoices-filter-", FILTER, "invoices", 3, None), specs)
        if not specs:
            return
        name = specs[0][0]
        check("the learned skill has one program section and one description",
              rows == [("description", f"Append one integer to the skill name for :value. {FILTER}"), ("reads", FILTER)]
              and name.startswith("invoices-filter-") and lab.one("SELECT count(*) FROM _team_drafts WHERE promoted=?", [name]) == 2, rows)
        lab.write("INSERT INTO invoices(days) VALUES (100)")
        done = lab.ask(f"Use {name} to count the invoices older than 45 days",
                       call("skill", f"{name} 45", "d"), text("3 invoices"))
        turn = lab.turn()
        ctx = lab.context(turn)
        bodies = lab.model_requests()
        run, inputs = lab.runs("d"), lab.inputs("d")
        version = sha256(f"reads\0{FILTER}".encode())
        check("a later request that names the skill offers it first in the context",
              list(ctx) == ["matching skills"] and ctx["matching skills"][0][:2] == [name, "reads"]
              and ctx["matching skills"][0][2] == f"Append one integer to the skill name for :value. {FILTER}"
              and len(ctx["matching skills"]) <= 8, ctx)
        check("without routing the model reads the list of candidates",
              len(bodies) == 2 and lab.paths() == ["/responses", "/responses"] and name in snapshot(bodies[0])
              and "Current workspace snapshot" in snapshot(bodies[0]), lab.paths())
        check("the call runs the saved code with the new integer on the current rows",
              done[0] == 0 and lab.output("d") == "[1] count(*)\n3"
              and run == [(name, "reads", FILTER, version, 1, 1, 1)] and inputs == [(turn, "d", 45)],
              (run, inputs, repr(lab.output("d"))))
        check("the run points to its result and to the model call that requested it",
              lab.rows("SELECT r.result_id=l.id AND l.body->>'call_id'='d' AND r.usage_id=u.id AND u.session=? AND u.kind='model' "
                       "FROM _skill_runs r JOIN _log l ON l.id=r.result_id JOIN _usage u ON u.id=r.usage_id WHERE r.call_id='d'", [SESSION]) == [(1,)]
              and lab.rows("SELECT skill,input,output,ok FROM _executions WHERE skill=?", [name]) == [(name, "45", "[1] count(*)\n3", 1)],
              lab.rows("SELECT * FROM _executions WHERE skill=?", [name]))
        report = lab.seeds("skill_report")
        learned_report = lab.seeds("learning_report")
        check("skill_report and learning_report show one successful run of the learned skill",
              [(r[0], r[2], r[3]) for r in report if r[0] == name] == [(name, 1, 1.0)]
              and [(r[0], r[2], r[4], r[5]) for r in learned_report if r[0] == name] == [(name, 3, 1, 1)],
              (report, learned_report))
        done = lab.ask(f"Use {name} with a negative number", call("skill", f"{name} -5", "e"), text("7 invoices"))
        check("a read skill accepts one signed integer", lab.output("e") == "[1] count(*)\n7" and lab.inputs("e")[0][2] == -5,
              (repr(lab.output("e")), lab.inputs("e")))
        lab.write("INSERT INTO skills VALUES ('two_code','sql','SELECT 1 AS one'),('two_code','python','2'),"
                  "('two_code','description','Two code sections.')")
        done = lab.ask("run three skills that cannot run", call("skill", "nosuch", "f"), call("skill", "local_files", "g"),
                       call("skill", "two_code", "h"), text("nothing ran"))
        check("an unknown skill and a skill without one program section name the repair",
              done[0] == 0 and [lab.output(c) for c in "fgh"] == [
                  "error: no skill named nosuch. List names with SELECT DISTINCT skill FROM skills",
                  "error: skill local_files has no single executable section. Read it with SELECT section,body FROM skills WHERE skill='local_files'",
                  "error: skill two_code has no single executable section. Read it with SELECT section,body FROM skills WHERE skill='two_code'"]
              and lab.runs("f") == [] and lab.runs("h") == [], [repr(lab.output(c)) for c in "fgh"])
        lab.change("UPDATE skills SET body=replace(body,'>','>=') WHERE skill=? AND section='reads'", [name])
        done = lab.ask(f"Use {name} after an edit of its code", call("skill", f"{name} 45", "i"), text("nothing ran"))
        check("an edited learned skill is stale and leaves discovery",
              lab.output("i") == STALE and all(c[0] != name for c in lab.context(lab.turn()).get("matching skills", []))
              and lab.runs("i") == [], (repr(lab.output("i")), lab.context(lab.turn())))
        lab.change("UPDATE skills SET body=? WHERE skill=? AND section='reads'", [FILTER, name])
        lab.write("ALTER TABLE invoices ADD COLUMN note TEXT")
        done = lab.ask(f"Use {name} after a change of its table", call("skill", f"{name} 45", "j"), text("nothing ran"))
        check("a changed table makes the learned skill stale and removes it from discovery",
              lab.output("j") == STALE and all(c[0] != name for c in lab.context(lab.turn()).get("matching skills", [])),
              (repr(lab.output("j")), lab.context(lab.turn())))
        lab.ask("count the invoices older than 20 days", older(20), text("5 invoices"))
        check("one new example after the change teaches nothing", [s[0] for s in lab.specs()] == [name], lab.specs())
        lab.ask("count the invoices older than 70 days", older(70), text("1 invoice"))
        specs = lab.specs()
        check("two new examples after the change teach a replacement and keep the original for inspection",
              len(specs) == 2 and (specs[0][0], specs[0][1], specs[0][5]) == (name, FILTER, "schema changed")
              and specs[1][0].startswith("invoices-filter-") and specs[1][0] != name
              and (specs[1][1], specs[1][5]) == (FILTER, None)
              and lab.skills(name) == [("description", f"Append one integer to the skill name for :value. {FILTER}"), ("reads", FILTER)]
              and len(lab.skills(specs[1][0])) == 2, specs)
        lab.run("config", "auto_skills", "0")
        lab.ask("count the invoices younger than 10 days", call("reads", "SELECT count(*) FROM invoices WHERE days < 10", "l"), text("1 invoice"))
        lab.ask("count the invoices younger than 15 days", call("reads", "SELECT count(*) FROM invoices WHERE days < 15", "m"), text("1 invoice"))
        check("auto_skills 0 stops learning and keeps the saved skills",
              len(lab.specs()) == 2 and lab.one("SELECT count(*) FROM _read_examples WHERE value IN (10,15)") == 0
              and len(lab.skills("invoices-filter-%")) == 4, (lab.specs(), lab.skills("invoices-filter-%")))
        lab.run("config", "auto_skills", "2")
        lab.ask("count the invoices younger than 11 days", call("reads", "SELECT count(*) FROM invoices WHERE days < 11", "n"), text("1 invoice"))
        lab.ask("count the invoices younger than 16 days", call("reads", "SELECT count(*) FROM invoices WHERE days < 16", "o"), text("1 invoice"))
        check("auto_skills 2 stops the learner for simple reads",
              len(lab.specs()) == 2 and lab.one("SELECT count(*) FROM _read_examples WHERE value IN (11,16)") == 0, lab.specs())
        lab.run("config", "auto_skills", "1")
        lab.ask("count the invoices younger than 12 days", call("reads", "SELECT count(*) FROM invoices WHERE days < 12", "p"), text("1 invoice"))
        lab.ask("count the invoices younger than 18 days", call("reads", "SELECT count(*) FROM invoices WHERE days < 18", "q"), text("1 invoice"))
        check("auto_skills 1 starts the learner again",
              len(lab.specs()) == 3 and lab.specs()[2][1] == "SELECT count(*) FROM invoices WHERE days < :value", lab.specs())
        listing = "SELECT id,days FROM invoices ORDER BY id"
        lab.write("UPDATE skills SET body=json_set(body,'$.reuses',3) WHERE skill='learning_policy' AND section='policy'")
        lab.ask("list the invoice days", call("reads", listing, "r"), text("listed"))
        lab.ask("list the invoice days again", call("reads", listing, "s"), text("listed again"))
        query_name = f"invoices-query-{sha256(listing.encode())[:12]}"
        check("a raised reuse limit holds an identical read for three completed turns",
              lab.skills(query_name) == [] and lab.one("SELECT count(*) FROM _team_reuse u JOIN _team_drafts d ON d.id=u.draft WHERE d.query=? AND d.promoted IS NULL", [listing]) == 2,
              lab.skills("invoices-query-%"))
        lab.ask("list the invoice days a third time", call("reads", listing, "t"), text("listed a third time"))
        done = lab.ask(f"Use {query_name}", call("skill", query_name, "u"), text("listed by skill"))
        check("the third completed turn saves the identical read as a skill and the skill runs it",
              lab.skills(query_name) == [("reads", listing)]
              and lab.output("u") == lab.output("t") and lab.runs("u")[:1] == [(query_name, "reads", listing, sha256(f"reads\0{listing}".encode()), 1, 1, 1)]
              and lab.inputs("u") == [], (lab.skills(query_name), repr(lab.output("u")), lab.runs("u")))

STOCK = "CREATE TABLE stock(item TEXT, units INTEGER); INSERT INTO stock VALUES ('bolt', 7);"
COUNT = "select item, units from stock"
SOLO = {"delegation": {"choice": "solo", "probability": 0.9}}


def effort(level, **more):
    return {"answers": {"effort": {"choice": level, "probability": 0.8}, **SOLO, **more}}


def questions(request):
    return [question["name"] for question in request["questions"]]


def revisions(lab, session):
    return [json.loads(body) for (body,) in lab.rows(
        "SELECT body FROM _log WHERE session=? AND kind='revision' ORDER BY id", ["agent-" + session])]


def kinds(lab, session):
    return [kind for (kind,) in lab.rows(
        "SELECT kind FROM _log WHERE session=? AND kind NOT IN ('system','user','context','route') ORDER BY id",
        ["agent-" + session])]


def routing():
    with Lab({"luna_review": 0}) as lab:
        lab.write(STOCK)
        done = lab.ask("How many bolts are in the stock?", call("sql", COUNT, "c"), text("The stock holds 7 bolts."),
                       decisions=[effort("high", delegation={"choice": "verify", "probability": 0.6})])
        route, sent = lab.route(lab.turn()), lab.model_requests()
        check("routing asks Luna before the model which effort, who should act and which swarm profile",
              done[0] == 0 and lab.paths() == ["/decisions", "/responses", "/responses"]
              and questions(lab.decision_requests()[0]) == ["effort", "delegation", "swarm"],
              (lab.paths(), [questions(request) for request in lab.decision_requests()]))
        check("the answers of Luna set the effort and the delegation suggestion of the route",
              route["effort"] == "high" and route["confidence"] == 0.8
              and route["context"]["Luna delegation suggestion"] == "verify"
              and sent[0]["reasoning"]["effort"] == "high" and "Luna delegation suggestion" in json.dumps(sent[0]), route)
        lab.run("config", "effort_mode", "fixed")
        done = lab.ask("How many nuts are in the stock?", call("sql", COUNT, "d"), text("No nuts."), decisions=[{"answers": SOLO}])
        check("a fixed effort mode removes the effort question", questions(lab.decision_requests()[0]) == ["delegation", "swarm"],
              questions(lab.decision_requests()[0]))
        lab.run("config", "effort_mode", "auto")
        lab.run("config", "route", "0")
        done = lab.ask("How many bolts are in the stock?", call("sql", COUNT, "e"), text("The stock holds 7 bolts."), decisions=[effort("high")])
        check("route 0 sends no decision request and keeps the default effort",
              lab.paths() == ["/responses", "/responses"] and lab.route(lab.turn())["effort"] == "medium"
              and lab.model_requests()[0]["reasoning"]["effort"] == "medium", (lab.paths(), lab.route(lab.turn())))
    with Lab({"luna_review": 0}) as lab:
        lab.write(INVOICES)
        lab.ask("count the invoices older than 30 days", older(30), text("4 invoices"), decisions=[effort("low")])
        done = lab.ask("count the invoices older than 60 days", older(60), text("2 invoices"), decisions=[effort("low")])
        name = lab.specs()[0][0]
        done = lab.ask(f"Use {name} to count the invoices older than 45 days", call("skill", f"{name} 45", "d"), text("3 invoices"),
                       decisions=[effort("low", skill={"choice": "0", "probability": 0.9})])
        route = lab.route(lab.turn())
        check("a learned skill adds a skill question and a selection makes it the executable skill",
              "skill" in questions(lab.decision_requests()[0]) and "matching skills" not in route["context"]
              and route["context"]["executable skill"] == {"language": "skill", "code": name, "description": route["context"]["executable skill"]["description"]}
              and lab.runs("d")[0][0] == name, route["context"])
        done = lab.ask(f"Use {name} to count the invoices older than 35 days", call("reads", "SELECT count(*) FROM invoices WHERE days > 35", "e"), text("4 invoices"),
                       decisions=[effort("low", skill={"choice": "none", "probability": 0.9})])
        route = lab.route(lab.turn())
        check("the choice none removes the learned skills from the context",
              "matching skills" not in route["context"] and "executable skill" not in route["context"]
              and name in json.dumps(lab.decision_requests()[0])
              and name not in snapshot(lab.model_requests()[0]), (route["context"], snapshot(lab.model_requests()[0])[:300]))


def verification():
    with Lab({"route": 0, "luna_review": 0, "team_workers": 1}) as lab:
        lab.write(STOCK)
        ask = call("python", "request('delegate', {'tasks': ['Count the bolts in the stock'], 'verify': True})", "d")
        done = lab.ask("Count the bolts and check the count.", ask, {"for": "agent-team-1", "text": "7 bolts"},
                       {"for": "agent-team-2", "text": "The count of 7 bolts is correct."}, text("all done"), session="parent")
        rows = lab.rows("SELECT t.id,t.state,t.result,(SELECT needs FROM _team_dependencies WHERE task=t.id) FROM _team_tasks t ORDER BY id")
        check("delegate with verify adds a verification task that waits for the first task",
              done[0] == 0 and rows == [(1, "done", "7 bolts", None), (2, "done", "The count of 7 bolts is correct.", 1)]
              and [r[-1] for r in lab.rows("SELECT substr(json_extract(body,'$'),1,60) FROM _log WHERE session='agent-team-2' AND kind='user'")] == [VERIFY[:60]]
              and [r[-1] for r in lab.rows("SELECT substr(json_extract(body,'$'),1,60) FROM _log WHERE session='agent-team-1' AND kind='user'")] == ["Count the bolts in the stock"],
              (rows, lab.rows("SELECT session,turn FROM _team_tasks")))
        outputs = [json.loads(json.loads(body)["output"]) for (body,) in lab.rows(
            "SELECT body FROM _log WHERE session='agent-parent' AND kind='result' ORDER BY id")]
        check("the parent receives the result of the task and of the verification once",
              outputs == [[[1, "done", "7 bolts"], [2, "done", "The count of 7 bolts is correct."]]]
              and [kind for (kind,) in lab.rows("SELECT kind FROM _log WHERE session='agent-parent' ORDER BY id")] == ["system", "user", "context", "route", "model", "waiting", "result", "model", "end"]
              and lab.one("SELECT count(*) FROM _usage WHERE session='agent-team-2'") == 1, (outputs,))


def review_thresholds():
    with Lab({"luna_review": 1}) as lab:
        lab.write(STOCK)

        def attempt(name, *decisions, replies=()):
            return lab.ask(f"How many bolts are in the stock? ({name})", call("sql", COUNT, "c"),
                           text(f"The stock holds 7 bolts. ({name})"), *replies, decisions=list(decisions), session=name)

        def review(change):
            return {"answers": {"unsupported": {"choice": "consistent", "probability": 0.9}, "continue": 0.1} | change}

        def recheck(value):
            return {"answers": {"incomplete": value}}

        attempt("low", effort("low"))
        check("one read with effort low needs no review",
              revisions(lab, "low") == [] and kinds(lab, "low") == ["decision", "model", "result", "model", "end"], kinds(lab, "low"))
        attempt("below", effort("medium"), review({"continue": 0.79, "unsupported": {"choice": "contradicted", "probability": 0.69}}))
        check("effort medium starts the review and 0.69 contradicted and 0.79 continue stay below the thresholds",
              kinds(lab, "below") == ["decision", "model", "result", "model", "decision", "end"] and revisions(lab, "below") == []
              and questions(lab.decision_requests()[-1]) == ["unsupported", "continue"], kinds(lab, "below"))
        attempt("edge", effort("medium"), review({"unsupported": {"choice": "contradicted", "probability": 0.7}}), recheck(0.1), replies=[text(CHANGES)])
        check("0.7 contradicted is the threshold of unsupported and makes one revision",
              revisions(lab, "edge") == [["unsupported"]]
              and kinds(lab, "edge") == ["decision", "model", "result", "model", "decision", "revision", "model", "edits", "decision", "end"]
              and (lab.one("SELECT body FROM _log WHERE session='agent-edge' AND kind='edits'") or "").count("7 bolts and 2 nuts") == 1
              and "7 bolts and 2 nuts" in json.dumps(lab.decision_requests()[-1]),
              (revisions(lab, "edge"), kinds(lab, "edge")))
        attempt("missing", effort("medium"), review({"continue": 0.8}), recheck(0.1), replies=[text(CHANGES)])
        check("0.8 on continue is the threshold for a missing item",
              revisions(lab, "missing") == [["continue"]]
              and kinds(lab, "missing") == ["decision", "model", "result", "model", "decision", "revision", "model", "edits", "decision", "end"],
              (revisions(lab, "missing"), kinds(lab, "missing")))
        attempt("twice", effort("medium"), review({"continue": 0.9}), recheck(0.9), recheck(0.1), replies=[text(CHANGES)])
        check("a turn stops after two revisions",
              revisions(lab, "twice") == [["continue"], ["incomplete"]]
              and kinds(lab, "twice") == ["decision", "model", "result", "model", "decision", "revision", "model", "edits", "decision", "revision", "model", "end"],
              (revisions(lab, "twice"), kinds(lab, "twice")))
        ask = call("python", "request('delegate', {'tasks': ['Count the bolts in the stock']})", "d")
        lab.ask("Count the bolts.", ask, {"for": "agent-team-1", "text": "7 bolts"}, text("The stock holds 7 bolts."), text(CHANGES),
                decisions=[effort("low"), effort("low"), review({"conflict": 0.9}), recheck(0.1)], session="team")
        sent = lab.model_requests()
        check("a waited task adds the conflict question; a conflict makes a revision and a high effort",
              "conflict" in questions(lab.decision_requests()[-2]) and revisions(lab, "team") == [["conflict"]]
              and [body["reasoning"]["effort"] for body in sent] == ["low", "low", "low", "high"],
              (revisions(lab, "team"), [b["reasoning"] for b in sent]))
        check("the recheck after a revision asks only whether the replacement is complete",
              questions(lab.decision_requests()[-1]) == ["incomplete"] and len(lab.decision_requests()) == 4
              and [questions(req) for req in lab.decision_requests()][-2:] == [["unsupported", "continue", "conflict"], ["incomplete"]],
              [questions(req) for req in lab.decision_requests()])


if __name__ == "__main__":
    BINARY = str(Path(sys.argv[1]).resolve())
    for scenario in [learned, routing, verification, review_thresholds]:
        try:
            scenario()
        except Exception as error:
            import traceback
            traceback.print_exc()
            check(scenario.__name__, False, f"{type(error).__name__}: {error}"[:700])
    print(f"{sum(RESULTS)}/{len(RESULTS)} checks passed")
    sys.exit(0 if all(RESULTS) else 1)
