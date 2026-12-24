import json
import os
import signal
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
import fake_provider
from fake_provider import serve

PARENT = "agent-parent"
ERR = "model response has no answer or tool call"
SPENT = "shared token budget exhausted (110 of 10 tokens used)"
WRITE = "create table branch_note(x); insert into branch_note values('from branch')"
LOCAL = threading.local()
SEND = fake_provider.Handler.send
RESULTS = []


class Failure(Exception):
    pass


def send(self, data):
    hold = getattr(LOCAL, "hold", None)
    LOCAL.hold = None
    if hold is not None:
        hold.arrived.set()
        hold.release.wait(90)
    SEND(self, data)


def text(value):
    return {"text": value}


def sql(code):
    return {"exec": {"language": "sql", "code": code}, "id": "w"}


def tool(code):
    return {"exec": {"language": "python", "code": code}, "id": "w"}


def delegate(tasks, **options):
    params = dict(tasks=list(tasks), **options)
    return {"exec": {"language": "python", "code": f"request('delegate', {params!r})"}, "id": "d"}


def failures(task, count=3):
    return {(f"agent-team-{task}", n): text("") for n in range(1, count + 1)}


def brief(result):
    return " ".join((result.stdout + result.stderr).split())[:400]


def parsed(out):
    return json.loads(out) if out.startswith("{") else out


def answers(lab, session):
    rows = lab.rows("select body from _log where session=? and kind='end'", (session,))
    return sorted(json.loads(body)["answer"] for (body,) in rows)


def tasks(lab):
    return lab.rows("select id,state,attempts,result,error,finished is not null from _team_tasks order by id")


def outputs(lab):
    rows = lab.rows("select body from _log where session=? and kind='result' order by id", (PARENT,))
    return [json.loads(json.loads(body)["output"]) for (body,) in rows]


def notices(lab):
    return sorted(body for (body,) in lab.rows("select body from _team_messages where kind='result'"))


def charged(lab):
    calls = lab.rows("select session,count(*) from _usage where session!=? group by session order by session", (PARENT,))
    tokens = lab.one("select coalesce(sum(tok_in+tok_out),0) from _usage where session!=?", (PARENT,))
    budget = lab.one("select coalesce(sum(tokens),0) from _team_budgets")
    loose = lab.one("select count(*) from _usage u where not exists(select 1 from _usage_turns t where t.usage=u.id)")
    return calls, tokens, budget, loose


def table(lab, name):
    if not lab.one("select count(*) from sqlite_schema where name=?", (name,)):
        return None
    return lab.rows(f'select * from "{name}"')


def tables(lab):
    names = [name for (name,) in lab.rows("select name from sqlite_schema where type='table' order by name")
             if not name.startswith("_")]
    return {name: table(lab, name) for name in names}


def balanced(lab):
    calls, tokens, budget, loose = charged(lab)
    return tokens == budget and loose == 0


def tally(lab):
    return charged(lab), answers(lab, PARENT), outputs(lab), tasks(lab)


def state(lab):
    return dict(tasks=tasks(lab), parent=answers(lab, PARENT), child=answers(lab, "agent-team-1"),
                outputs=outputs(lab), notices=notices(lab), note=table(lab, "branch_note"),
                branches=lab.rows("select state,diff_summary from _wasm_branches"),
                runs=lab.rows("select session,until from _runs"))


def folder(lab):
    path = lab.home / ".walnut-branches"
    return sorted(path.iterdir()) if path.exists() else []


def files(lab):
    return [path.name for path in folder(lab)]


def sizes(lab):
    return sorted((path.name, path.stat().st_size) for path in folder(lab))


def merged(lab, answer):
    kept = lab.rows("select state from _wasm_branches where state!='discarded'")
    return (tasks(lab) == [(1, "done", 0, answer, None, 1)]
            and answers(lab, "agent-team-1") == [answer] and answers(lab, PARENT) == ["all done"]
            and outputs(lab) == [[[1, "done", answer]]] and notices(lab) == [f"Task 1 done: {answer}"]
            and kept == [("committed",)]
            and lab.rows("select branch from _team_branches")
            == [(lab.rows("select id from _wasm_branches where state='committed'")[0][0],)]
            and table(lab, "branch_note") == [("from branch",)]
            and lab.rows("select session,until from _runs") == [(PARENT, 0)])


def replaced(lab):
    return lab.rows("select state,diff_summary from _wasm_branches where state!='committed'") == [
        ("discarded", "replaced by a retry")]


def one_finishes(lab, model, step, first, second):
    model.wait(step)
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline and first.poll() is None and second.poll() is None:
        time.sleep(0.05)
    model.release(step)
    ended = [lab.ended(process, (0, 4)) for process in (first, second)]
    reply = [out for code, out, _ in ended if code == 0]
    busy = [out for code, out, _ in ended if code == 4]
    return len(reply) == 1 and len(busy) == 1 and "session busy" in busy[0]["error"] and reply[0]["answer"] == "all done"


class Hold:
    def __init__(self):
        self.arrived = threading.Event()
        self.release = threading.Event()


class Model:
    def __init__(self):
        self.replies = {}
        self.holds = set()
        self.counts = {}
        self.seen = []
        self.arrived = {}
        self.stop_on = None

    def hook(self, request):
        key = request.get("prompt_cache_key", "")
        count = self.counts.get(key, 0) + 1
        self.counts[key] = count
        step = (key, count)
        self.seen.append(step)
        if step in self.holds:
            self.arrived[step] = hold = Hold()
            LOCAL.hold = hold
        if self.stop_on is not None and step == self.stop_on[:2]:
            os.kill(self.stop_on[2], signal.SIGSTOP)
        return self.replies.get(step, text(""))

    def wait(self, step, seconds=60):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            hold = self.arrived.get(step)
            if hold is not None and hold.arrived.wait(max(deadline - time.monotonic(), 0)):
                return
            time.sleep(0.02)
        raise Failure(f"request {step} did not reach the model")

    def release(self, step):
        self.arrived[step].release.set()

    def release_all(self):
        for hold in self.arrived.values():
            hold.release.set()


class Lab:
    def __init__(self, binary, provider, home, model, names):
        self.binary = binary
        self.model = model
        self.pending = list(names)
        self.home = home
        self.db = home / "state.db"
        self.work = home / "work"
        self.work.mkdir()
        self.env = dict(PATH=os.environ.get("PATH", os.defpath), HOME=str(home), WALNUT_DB=str(self.db),
                        WALNUT_NO_STATUS="1", **provider.env)
        self.children = []

    def run(self, *args, status=0):
        result = subprocess.run([self.binary, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                                capture_output=True, text=True, timeout=60)
        if result.returncode != status:
            raise Failure(f"{args} exited {result.returncode}, expected {status}: {brief(result)}")
        return parsed(result.stdout)

    def start(self, *args):
        child = subprocess.Popen([self.binary, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                                 stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.children.append(child)
        return child

    def finish(self, child, status=0):
        return self.ended(child, (status,))[1]

    def ended(self, child, codes):
        out, err = child.communicate(timeout=60)
        self.children.remove(child)
        if child.returncode not in codes:
            raise Failure(f"{child.args[1:]} exited {child.returncode}, expected {codes}: "
                          f"{brief(subprocess.CompletedProcess(child.args, child.returncode, out, err))}")
        return child.returncode, parsed(out), err

    def signal(self, child, sig):
        if child.poll() is None:
            child.send_signal(sig)

    def kill(self, child):
        self.signal(child, signal.SIGKILL)
        self.finish(child, status=-signal.SIGKILL)

    def close(self):
        for child in self.children:
            self.signal(child, signal.SIGCONT)
            self.signal(child, signal.SIGKILL)
        for child in self.children:
            try:
                child.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                pass
        self.children = []

    def rows(self, statement, params=()):
        con = sqlite3.connect(self.db.as_uri() + "?mode=ro", uri=True, timeout=10)
        try:
            return con.execute(statement, params).fetchall()
        finally:
            con.close()

    def one(self, statement, params=()):
        return self.rows(statement, params)[0][0]

    def until(self, statement, params=(), seconds=90):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if self.rows(statement, params)[0][0]:
                return True
            time.sleep(0.02)
        return False

    def expired(self, session, seconds=40):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            rows = self.rows("select until from _runs where session=?", (session,))
            if not rows or rows[0][0] <= time.time():
                return True
            time.sleep(0.02)
        return False

    def setup(self, workers=1, lease=None, statements=()):
        self.run("sql", "select 1")
        for key, value in (("route", "0"), ("luna_review", "0"), ("team_workers", str(workers))):
            self.run("config", key, value)
        if lease:
            self.run("config", "lease", str(lease))
        for statement in statements:
            self.run("sql", statement)

    def check(self, name, ok, detail=""):
        self.pending.remove(name)
        RESULTS.append(ok)
        print(f"PASS {name}" if ok else f"FAIL {name} :: {detail} requests={self.model.seen}", flush=True)


def fail(lab, model):
    lab.setup()
    model.replies = {(PARENT, 1): delegate(["first", "second"]), (PARENT, 2): text("all done"), **failures(1), **failures(2)}
    reply = lab.run("run", "--session", "parent", "do tasks")
    rows = tasks(lab)
    lab.check("fail-records", rows == [(1, "failed", 3, ERR, ERR, 1), (2, "failed", 3, ERR, ERR, 1)]
              and answers(lab, "agent-team-1") == [ERR] and answers(lab, "agent-team-2") == [ERR]
              and notices(lab) == [f"Task 1 failed: {ERR}", f"Task 2 failed: {ERR}"], state(lab))
    lab.check("fail-parent", answers(lab, PARENT) == ["all done"] and reply["answer"] == "all done"
              and outputs(lab) == [[[1, "failed", ERR], [2, "failed", ERR]]]
              and lab.one("select count(*) from _team_waits") == 0, state(lab))
    lab.check("fail-usage", charged(lab) == ([("agent-team-1", 3), ("agent-team-2", 3)], 660, 660, 0)
              and reply["usage"]["tokens"] == 880, (charged(lab), reply["usage"]))
    before = tally(lab)
    lab.run("run", "--session", "parent", "--resume", status=2)
    lab.check("fail-idle", len(model.seen) == 8 and tally(lab) == before, (before, tally(lab)))


def cancel(lab, model):
    lab.setup(workers=2)
    model.replies = {(PARENT, 1): delegate(["first", "second"]), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): text("first answer"), ("agent-team-2", 1): text("second answer")}
    model.holds = {("agent-team-1", 1), ("agent-team-2", 1)}
    child = lab.start("run", "--session", "parent", "do tasks")
    for step in sorted(model.holds):
        model.wait(step)
    lab.run("team", "cancel", "1")
    lab.run("team", "cancel", "2")
    for step in sorted(model.holds):
        model.release(step)
    lab.finish(child)
    lab.check("cancel-records", tasks(lab) == [(1, "cancelled", 0, "cancelled by owner", None, 1),
                                               (2, "cancelled", 0, "cancelled by owner", None, 1)]
              and answers(lab, "agent-team-1") == ["cancelled by owner"]
              and answers(lab, "agent-team-2") == ["cancelled by owner"]
              and sorted(model.counts.items()) == [(PARENT, 2), ("agent-team-1", 1), ("agent-team-2", 1)],
              (state(lab), model.counts, answers(lab, "agent-team-2")))
    lab.check("cancel-parent", answers(lab, PARENT) == ["all done"]
              and outputs(lab) == [[[1, "cancelled", "cancelled by owner"], [2, "cancelled", "cancelled by owner"]]]
              and notices(lab) == ["Task 1 cancelled: cancelled by owner", "Task 2 cancelled: cancelled by owner"]
              and lab.one("select count(*) from _team_waits") == 0 and balanced(lab), (state(lab), charged(lab)))


def cancel_partial(lab, model):
    lab.setup(workers=2)
    model.replies = {(PARENT, 1): delegate(["first", "second"]), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): text("first answer"), ("agent-team-2", 1): text("second answer")}
    model.holds = {("agent-team-1", 1)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-1", 1))
    done = lab.until("select state='done' from _team_tasks where id=2")
    lab.run("team", "cancel", "1")
    model.release(("agent-team-1", 1))
    lab.finish(child)
    lab.check("cancel-partial", done and answers(lab, PARENT) == ["all done"]
              and outputs(lab) == [[[1, "cancelled", "cancelled by owner"], [2, "done", "second answer"]]]
              and tasks(lab) == [(1, "cancelled", 0, "cancelled by owner", None, 1),
                                 (2, "done", 0, "second answer", None, 1)]
              and answers(lab, "agent-team-1") == ["cancelled by owner"]
              and answers(lab, "agent-team-2") == ["second answer"]
              and sorted(model.counts.items()) == [(PARENT, 2), ("agent-team-1", 1), ("agent-team-2", 1)]
              and balanced(lab), (state(lab), answers(lab, "agent-team-2"), model.counts, charged(lab)))


def budget(lab, model):
    lab.setup()
    model.replies = {(PARENT, 1): delegate(["first", "second"], budget={"max_tokens": 10}),
                     (PARENT, 2): text("all done"), ("agent-team-1", 1): tool("1")}
    reply = lab.run("run", "--session", "parent", "do tasks")
    lab.check("budget-records", tasks(lab) == [(1, "failed", 1, SPENT, SPENT, 1),
                                               (2, "cancelled", 0, "token budget exhausted", None, 1)]
              and answers(lab, "agent-team-1") == [SPENT]
              and lab.one("select count(*) from _log where session='agent-team-2'") == 0, state(lab))
    lab.check("budget-parent", answers(lab, PARENT) == ["all done"] and reply["answer"] == "all done"
              and outputs(lab) == [[[1, "failed", SPENT], [2, "cancelled", "token budget exhausted"]]]
              and len(model.seen) == 3 and charged(lab) == ([("agent-team-1", 1)], 110, 110, 0),
              (state(lab), charged(lab)))


def budget_parallel(lab, model):
    lab.setup(workers=4)
    model.replies = {(PARENT, 1): delegate(["first", "second"], budget={"max_tokens": 10}),
                     (PARENT, 2): text("all done"), ("agent-team-1", 1): tool("1"), ("agent-team-2", 1): tool("1")}
    reply = lab.run("run", "--session", "parent", "do tasks")
    calls = charged(lab)
    lab.check("budget-parallel", len(tasks(lab)) == 2 and all(row[1] in ("failed", "cancelled") and row[3] and row[5]
                                                             for row in tasks(lab))
              and answers(lab, PARENT) == ["all done"] and reply["answer"] == "all done" and len(outputs(lab)) == 1
              and calls[1:] == (110 * (len(model.seen) - 2),) * 2 + (0,), (state(lab), calls))


def mixed(lab, model):
    lab.setup()
    model.replies = {(PARENT, 1): delegate(["first", "second"]), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): text("first answer"), **failures(2)}
    lab.run("run", "--session", "parent", "do tasks")
    lab.check("mixed-result", tasks(lab) == [(1, "done", 0, "first answer", None, 1), (2, "failed", 3, ERR, ERR, 1)]
              and answers(lab, "agent-team-1") == ["first answer"] and answers(lab, "agent-team-2") == [ERR]
              and answers(lab, PARENT) == ["all done"]
              and outputs(lab) == [[[1, "done", "first answer"], [2, "failed", ERR]]], state(lab))


def sibling(lab, model):
    lab.setup(workers=2)
    model.replies = {(PARENT, 1): delegate(["first", "second"]), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): text("first answer"), ("agent-team-2", 1): text("second answer")}
    model.holds = {("agent-team-2", 1)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-2", 1))
    first = lab.until("select state='done' from _team_tasks where id=1")
    lab.check("sibling-waits", first and child.poll() is None and answers(lab, PARENT) == [] and outputs(lab) == []
              and model.counts[PARENT] == 1, state(lab))
    model.release(("agent-team-2", 1))
    lab.finish(child)
    lab.check("sibling-ends", answers(lab, PARENT) == ["all done"]
              and outputs(lab) == [[[1, "done", "first answer"], [2, "done", "second answer"]]]
              and tasks(lab) == [(1, "done", 0, "first answer", None, 1), (2, "done", 0, "second answer", None, 1)],
              state(lab))


def restart(lab, model):
    lab.setup()
    model.replies = {(PARENT, 1): delegate(["first", "second"]), (PARENT, 2): text("all done"),
                     (PARENT, 3): text("all done"), **failures(1), **failures(2)}
    model.holds = {(PARENT, 2)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait((PARENT, 2))
    between = (tasks(lab) == [(1, "failed", 3, ERR, ERR, 1), (2, "failed", 3, ERR, ERR, 1)]
               and answers(lab, PARENT) == [] and len(outputs(lab)) == 1)
    lab.kill(child)
    reply = lab.run("run", "--session", "parent", "--resume")
    lab.check("restart-one-end", between and answers(lab, PARENT) == ["all done"] and reply["answer"] == "all done"
              and len(outputs(lab)) == 1 and answers(lab, "agent-team-1") == [ERR]
              and answers(lab, "agent-team-2") == [ERR] and len(notices(lab)) == 2, state(lab))
    lab.check("restart-usage", charged(lab) == ([("agent-team-1", 3), ("agent-team-2", 3)], 660, 660, 0)
              and reply["usage"]["tokens"] == 880
              and lab.one("select count(*) from _usage where session=?", (PARENT,)) == 2, (charged(lab), reply["usage"]))
    before = tally(lab)
    lab.run("run", "--session", "parent", "--resume", status=2)
    lab.check("restart-idle", len(model.seen) == 9 and tally(lab) == before, (before, tally(lab)))


def lease_hold(lab, model):
    lab.setup(lease=20)
    model.replies = {(PARENT, 1): delegate(["first"], isolate=True), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): sql(WRITE), ("agent-team-1", 2): text("child answer")}
    model.holds = {("agent-team-1", 1), (PARENT, 2)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-1", 1))
    before = lab.rows("select owner from _runs where session='agent-team-1'")
    again = lab.start("run", "--session", "parent", "--resume")
    time.sleep(3)
    during = lab.rows("select owner from _runs where session='agent-team-1'"), dict(model.counts)
    waiting = child.poll() is None and again.poll() is None
    model.release(("agent-team-1", 1))
    lab.check("lease-one-owner", len(before) == 1 and waiting and during == (before, {PARENT: 1, "agent-team-1": 1}),
              (before, during, waiting))
    finished = one_finishes(lab, model, (PARENT, 2), child, again)
    lab.check("lease-result", merged(lab, "child answer") and finished
              and len(model.seen) == 4 and charged(lab) == ([("agent-team-1", 2)], 220, 220, 0), (state(lab), charged(lab)))


def lease_retry(lab, model):
    lab.setup(lease=10)
    model.replies = {(PARENT, 1): delegate(["first"], isolate=True), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): sql(WRITE), ("agent-team-1", 2): sql(WRITE),
                     ("agent-team-1", 3): text("child answer")}
    model.holds = {("agent-team-1", 1), ("agent-team-1", 2), (PARENT, 2)}
    first = lab.start("run", "--session", "parent", "do tasks")
    model.stop_on = ("agent-team-1", 1, first.pid)
    model.wait(("agent-team-1", 1))
    old = lab.rows("select owner from _runs where session='agent-team-1'")
    expired = lab.expired("agent-team-1")
    second = lab.start("run", "--session", "parent", "--resume")
    model.wait(("agent-team-1", 2))
    stale_copy_lease_ends()
    new = lab.rows("select owner,until from _runs where session='agent-team-1'")
    lab.signal(first, signal.SIGCONT)
    model.release(("agent-team-1", 1))
    late_reply_handled()
    late = lab.rows("select owner,until from _runs where session='agent-team-1'")
    model.release(("agent-team-1", 2))
    live = len(late) == 1 and late[0][1] > time.time()
    lab.check("retry-owner", expired and len(old) == 1 and len(new) == 1 and len(late) == 1
              and new[0][0] != old[0][0] and new[0][1] > time.time() and live and late[0][0] == new[0][0],
              (expired, old, new, late))
    finished = one_finishes(lab, model, (PARENT, 2), first, second)
    lab.check("retry-result", merged(lab, "child answer") and replaced(lab) and finished
              and len(model.seen) == 5 and charged(lab) == ([("agent-team-1", 2)], 220, 220, 0), (state(lab), charged(lab), files(lab)))


def crash(lab, model):
    lab.setup(lease=10)
    model.replies = {(PARENT, 1): delegate(["first"], isolate=True), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): sql(WRITE), ("agent-team-1", 2): sql(WRITE),
                     ("agent-team-1", 3): text("child answer")}
    model.holds = {("agent-team-1", 1)}
    first = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-1", 1))
    lab.kill(first)
    expired = lab.expired("agent-team-1")
    lab.run("run", "--session", "parent", "--resume")
    lab.check("crash-retry", expired and merged(lab, "child answer") and replaced(lab) and files(lab) == []
              and charged(lab) == ([("agent-team-1", 2)], 220, 220, 0), (expired, state(lab), files(lab), charged(lab)))


def crash_child(lab, model):
    lab.setup(lease=10)
    model.replies = {(PARENT, 1): delegate(["first"]), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): sql("create table note(x); insert into note values('made')"),
                     ("agent-team-1", 2): text("child answer"), ("agent-team-1", 3): text("child answer")}
    model.holds = {("agent-team-1", 2)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-1", 2))
    lab.kill(child)
    expired = lab.expired("agent-team-1")
    lab.run("run", "--session", "parent", "--resume")
    lab.check("crash-child", expired and answers(lab, "agent-team-1") == ["child answer"]
              and answers(lab, PARENT) == ["all done"] and outputs(lab) == [[[1, "done", "child answer"]]]
              and table(lab, "note") == [("made",)] and len(model.seen) == 5
              and charged(lab) == ([("agent-team-1", 2)], 220, 220, 0),
              (expired, state(lab), table(lab, "note"), charged(lab)))


def attempts(lab, model):
    lab.setup()
    model.replies = {(PARENT, 1): delegate(["first"], isolate=True), (PARENT, 2): text("all done"), **failures(1)}
    lab.run("run", "--session", "parent", "do tasks")
    lab.check("attempts-count", tasks(lab) == [(1, "failed", 3, ERR, ERR, 1)]
              and model.counts["agent-team-1"] == 3, state(lab))
    lab.check("attempts-records", answers(lab, "agent-team-1") == [ERR] and answers(lab, PARENT) == ["all done"]
              and outputs(lab) == [[[1, "failed", ERR]]] and notices(lab) == [f"Task 1 failed: {ERR}"]
              and lab.one("select count(*) from _wasm_branches where state!='discarded'") == 0
              and files(lab) == [] and charged(lab) == ([("agent-team-1", 3)], 330, 330, 0), (state(lab), charged(lab)))
    before = tally(lab)
    lab.run("run", "--session", "parent", "--resume", status=2)
    lab.check("attempts-idle", len(model.seen) == 5 and tally(lab) == before, (before, tally(lab)))


def merge_cancel(lab, model):
    lab.setup(statements=["create table sample(x)", "insert into sample values('base')"])
    model.replies = {(PARENT, 1): delegate(["first"], isolate=True), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): sql(f"{WRITE}; insert into sample values('from branch')"),
                     ("agent-team-1", 2): text("child answer")}
    model.holds = {("agent-team-1", 2)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-1", 2))
    branch = Path(lab.one("select path from _wasm_branches where state='active'"))
    con = sqlite3.connect(branch.as_uri() + "?mode=ro", uri=True, timeout=10)
    try:
        held = con.execute("select * from sample").fetchall() == [("base",), ("from branch",)]
    finally:
        con.close()
    before = tables(lab)
    lab.run("team", "cancel", "1")
    model.release(("agent-team-1", 2))
    lab.finish(child)
    after = tables(lab)
    lab.check("merge-cancel-write", held and after == before and table(lab, "branch_note") is None
              and lab.one("select count(*) from _wasm_branches where state='committed'") == 0,
              (held, [name for name in before if after.get(name) != before[name]]))
    lab.check("merge-cancel-delivery", lab.one("select count(*) from outbox") == 0
              and lab.one("select count(*) from _team_outbox") == 0
              and notices(lab) == ["Task 1 cancelled: cancelled by owner"], notices(lab))
    lab.check("merge-cancel-records", tasks(lab) == [(1, "cancelled", 0, "cancelled by owner", None, 1)]
              and answers(lab, "agent-team-1") == ["cancelled by owner"] and answers(lab, PARENT) == ["all done"]
              and outputs(lab) == [[[1, "cancelled", "cancelled by owner"]]], state(lab))
    lab.check("merge-cancel-usage", charged(lab) == ([("agent-team-1", 2)], 220, 220, 0), charged(lab))
    model.replies.update({(PARENT, 3): delegate(["second"], isolate=True), (PARENT, 4): text("all done"),
                          ("agent-team-2", 1): sql(WRITE), ("agent-team-2", 2): text("child answer")})
    lab.run("run", "--session", "parent", "more tasks")
    open_rows = lab.rows("select label,state from _wasm_branches where state='active'")
    lab.check("merge-cancel-branch", open_rows == [] and files(lab) == [], (open_rows, sizes(lab)))


def stale_copy_lease_ends():
    time.sleep(1.2)


def late_reply_handled():
    time.sleep(1.2)


def merge_conflict(lab, model):
    lab.setup(statements=["create table sample(id integer primary key, x text)"])
    model.replies = {(PARENT, 1): delegate(["first"], isolate=True), (PARENT, 2): text("all done"),
                     ("agent-team-1", 1): sql("insert into sample(id,x) values (1,'from branch')"),
                     ("agent-team-1", 2): text("child answer")}
    model.holds = {("agent-team-1", 2)}
    child = lab.start("run", "--session", "parent", "do tasks")
    model.wait(("agent-team-1", 2))
    lab.run("sql", "insert into sample(id,x) values (1,'from main')")
    model.release(("agent-team-1", 2))
    lab.finish(child)
    lab.check("merge-conflict-main", table(lab, "sample") == [(1, "from main")] and charged(lab)[0] == [("agent-team-1", 2)]
              and balanced(lab), (table(lab, "sample"), charged(lab)))
    lab.check("merge-conflict-branch", lab.rows("select state,diff_summary from _wasm_branches") == [("discarded", "merge failed: branch merge conflict on table sample pk 1")]
              and files(lab) == [] and table(lab, "branch_note") is None, (lab.rows("select state,diff_summary from _wasm_branches"), files(lab)))


SCENARIOS = [
    (fail, ["fail-records", "fail-parent", "fail-usage", "fail-idle"]),
    (cancel, ["cancel-records", "cancel-parent"]),
    (cancel_partial, ["cancel-partial"]),
    (budget, ["budget-records", "budget-parent"]),
    (budget_parallel, ["budget-parallel"]),
    (mixed, ["mixed-result"]),
    (sibling, ["sibling-waits", "sibling-ends"]),
    (restart, ["restart-one-end", "restart-usage", "restart-idle"]),
    (lease_hold, ["lease-one-owner", "lease-result"]),
    (lease_retry, ["retry-owner", "retry-result"]),
    (crash, ["crash-retry"]),
    (crash_child, ["crash-child"]),
    (attempts, ["attempts-count", "attempts-records", "attempts-idle"]),
    (merge_cancel, ["merge-cancel-write", "merge-cancel-delivery", "merge-cancel-records", "merge-cancel-usage",
                   "merge-cancel-branch"]),
    (merge_conflict, ["merge-conflict-main", "merge-conflict-branch"]),
]


def exercise(binary, provider, scenario, names):
    model = Model()
    provider.hook = model.hook
    with tempfile.TemporaryDirectory() as tmp:
        lab = Lab(binary, provider, Path(tmp), model, names)
        try:
            scenario(lab, model)
        except Exception as error:
            if lab.pending:
                lab.check(lab.pending[0], False, f"stopped: {error!r}"[:500])
        finally:
            lab.close()
            model.release_all()
    for name in list(lab.pending):
        lab.check(name, False, "not run")


def main():
    if len(sys.argv) != 2:
        print("usage: python3 benchmark/team.py PATH")
        return 2
    binary = str(Path(sys.argv[1]).resolve())
    if not os.access(binary, os.X_OK):
        print(f"FAIL binary :: {binary} is not executable")
        return 1
    fake_provider.Handler.send = send
    with serve(hook=lambda request: text("")) as provider:
        for scenario, names in SCENARIOS:
            exercise(binary, provider, scenario, names)
    print(f"{sum(RESULTS)}/{len(RESULTS)} checks passed")
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
