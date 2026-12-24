import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from collections import namedtuple
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve

ANSWER = {"text": "The answer is 33."}
KEYS = {"status", "session", "turn", "answer", "artifacts", "error", "usage"}
SLEEP = {"exec": {"language": "python", "code": 'request("sleep_until", {"after": 6})'}}
Done = namedtuple("Done", "code out err")
RESULTS = []
BINARY = None


class Lab:
    def __init__(self, replies=()):
        self.tmp = tempfile.mkdtemp(prefix="walnut-input-")
        self.home = Path(self.tmp) / "home"
        self.work = self.home / "work"
        self.work.mkdir(parents=True)
        self.db = Path(self.tmp) / "state.db"
        self.provider = serve(list(replies))
        self.server = self.provider.__enter__()
        self.run("config", "route", "0")
        self.run("config", "luna_review", "0")
        self.server.requests.clear()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.provider.__exit__(None, None, None)
        shutil.rmtree(self.tmp, ignore_errors=True)

    def env(self):
        env = dict(os.environ, HOME=str(self.home), WALNUT_DB=str(self.db), WALNUT_NO_STATUS="1", **self.server.env)
        for name in ("WALNUT_CPYTHON_WASM", "WALNUT_CPYTHON_SOCK"):
            env.pop(name, None)
        return env

    def run(self, *args, stdin=None, timeout=90):
        if isinstance(stdin, (str, bytes)):
            feed = dict(input=stdin)
        else:
            feed = dict(stdin=subprocess.DEVNULL if stdin is None else stdin)
        try:
            done = subprocess.run([BINARY, *args], env=self.env(), cwd=str(self.work), capture_output=True,
                                  text=not isinstance(stdin, bytes), timeout=timeout, **feed)
        except subprocess.TimeoutExpired:
            return Done(-999, "", f"timeout after {timeout} seconds")
        text = isinstance(done.stdout, str)
        return Done(done.returncode, done.stdout if text else done.stdout.decode("utf-8", "replace"),
                    done.stderr if text else done.stderr.decode("utf-8", "replace"))

    def reply(self, *args, **options):
        done = self.run(*args, **options)
        try:
            return done, json.loads(done.out), done.out.count("\n")
        except ValueError:
            return done, None, done.out.count("\n")

    def rows(self, sql, db=None):
        con = sqlite3.connect(f"file:{db or self.db}?mode=ro", uri=True)
        try:
            return con.execute(sql).fetchall()
        finally:
            con.close()

    def users(self, session=None):
        where = "" if session is None else f" AND session='{session}'"
        return [row[0] for row in self.rows(f"SELECT json_extract(body,'$') FROM _log WHERE kind='user'{where} ORDER BY id")]

    def kinds(self, turn):
        return [row[0] for row in self.rows(f"SELECT kind FROM _log WHERE turn={turn} ORDER BY id")]

    def requests(self):
        return sum(request["path"] == "/responses" for request in self.server.requests)

    def nested(self, session, prefix):
        outputs = [row[0] for row in self.rows(
            f"SELECT body->>'output' FROM _log WHERE session='{session}' AND kind='result'")]
        for output in outputs:
            at = output.find(prefix)
            if at >= 0:
                line = next((part for part in output[at + len(prefix):].split("\n") if part.startswith("{")), "")
                return json.loads(line) if line else None
        return None


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f" :: {detail}"), flush=True)


def nested_call(argv):
    return {"exec": {"language": "python",
                     "code": f'request("command", {{"argv": {json.dumps([BINARY, *argv])}}})'}}


def fresh():
    with Lab([ANSWER] * 20) as lab:
        done, reply, lines = lab.reply("run", "What is 16 + 17?")
        check("a prompt argument gives exit 0 and one line of JSON", done.code == 0 and lines == 1 and reply is not None,
              f"exit {done.code}, {lines} lines, stderr {done.err[-200:]!r}")
        check("the JSON has the status, the session, the turn, the answer, the artifacts, the error and the usage",
              bool(reply) and set(reply) == KEYS and reply["status"] == "ok"
              and re.fullmatch("[0-9a-f]{32}", reply["session"] or "") and reply["turn"] == 2
              and reply["answer"] == "The answer is 33." and reply["artifacts"] == [] and reply["error"] is None
              and reply["usage"]["calls"] == 1 and reply["usage"]["tokens"] == 110, f"{reply!r}")
        check("the journal has the question, one model row and one end row",
              lab.users() == ["What is 16 + 17?"] and lab.requests() == 1
              and lab.kinds(2)[-3:] == ["route", "model", "end"], f"{lab.users()!r}, {lab.requests()} requests")
        done, reply, _ = lab.reply("run", stdin="Piped question\n")
        check("piped input without a prompt argument is the prompt",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and lab.users()[-1] == "Piped question\n",
              f"exit {done.code}, last question {lab.users()[-1]!r}")
        done, reply, _ = lab.reply("run", "-", stdin="Question after a hyphen\n")
        check("a hyphen reads standard input",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and lab.users()[-1] == "Question after a hyphen\n",
              f"exit {done.code}, last question {lab.users()[-1]!r}")
        done, reply, _ = lab.reply("run", "The argument wins", stdin="The piped text loses\n")
        check("a prompt argument takes precedence over piped input",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and lab.users()[-1] == "The argument wins",
              f"exit {done.code}, last question {lab.users()[-1]!r}")
        source = lab.work / "prompt.txt"
        source.write_bytes(b"  spaced\r\n prompt  \n")
        with open(source, "rb") as handle:
            done, reply, _ = lab.reply("run", stdin=handle)
        check("input from a file keeps its bytes",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and lab.users()[-1] == "  spaced\r\n prompt  \n",
              f"exit {done.code}, last question {lab.users()[-1]!r}")
        done = lab.run("run", "--text", "What is 16 + 17?")
        check("--text prints only the answer",
              done.code == 0 and done.out == "The answer is 33.\n" and not done.err,
              f"exit {done.code}, stdout {done.out!r}, stderr {done.err[-200:]!r}")
        done, reply, lines = lab.reply("--json", "Alias question")
        check("--json at the top level is an alias for run",
              done.code == 0 and lines == 1 and bool(reply) and reply["status"] == "ok"
              and lab.users()[-1] == "Alias question", f"exit {done.code}, {reply!r}")
        done, reply, lines = lab.reply("--non-interactive", "Second alias question")
        check("--non-interactive at the top level is an alias for run",
              done.code == 0 and lines == 1 and bool(reply) and reply["status"] == "ok"
              and lab.users()[-1] == "Second alias question", f"exit {done.code}, {reply!r}")
        done = lab.run("--non-interactive", "--text", "-", stdin="Alias with piped input\n")
        check("an alias reads piped input with --text",
              done.code == 0 and done.out == "The answer is 33.\n" and lab.users()[-1] == "Alias with piped input\n",
              f"exit {done.code}, stdout {done.out!r}")
        done, reply, lines = lab.reply("run", "--json", "Flag question")
        check("--json after run gives JSON", done.code == 0 and lines == 1 and bool(reply) and reply["status"] == "ok",
              f"exit {done.code}, {reply!r}")
        lab.server.replies.insert(0, {"text": "line one\nline two\n"})
        done, reply, lines = lab.reply("run", "A long answer")
        check("an answer with line breaks stays on one output line",
              done.code == 0 and lines == 1 and bool(reply) and reply["answer"] == "line one\nline two\n",
              f"exit {done.code}, {lines} lines, {reply!r}")
        done, reply, _ = lab.reply("run", "--", "--help")
        check("two hyphens pass a word that starts with hyphens as the prompt",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and lab.users()[-1] == "--help",
              f"exit {done.code}, last question {lab.users()[-1]!r}")
        before = lab.requests()
        done = lab.run("run", "--help")
        check("run --help prints the usage and starts no turn",
              done.code == 0 and done.out.startswith("walnut run [--db PATH] [--session ID]") and lab.requests() == before,
              f"exit {done.code}, stdout {done.out[:120]!r}")


def refused():
    id_error = "use 1–56 letters, digits, dots, underscores or hyphens for the session ID"
    cases = [("empty standard input", ["run"], dict(stdin=""), 2, "the prompt is empty"),
             ("blank standard input", ["run"], dict(stdin=" \n\t\n"), 2, "the prompt is empty"),
             ("invalid UTF-8 on standard input", ["run", "-"], dict(stdin=b"\xff\xfe bad\n"), 2,
              "stream did not contain valid UTF-8"),
             ("--text with --json", ["run", "--text", "--json", "Question"], {}, 2,
              "argument --json: not allowed with argument --text"),
             ("two prompt arguments", ["run", "one", "two"], {}, 2, "provide a single quoted prompt"),
             ("an unknown flag", ["run", "--bogus", "Question"], {}, 2, "unrecognized arguments: --bogus"),
             ("a reserved session ID", ["run", "--session", "team-1", "Question"], {}, 2,
              "this session ID is reserved for delegated tasks"),
             ("an empty session ID", ["run", "--session", "", "Question"], {}, 2, id_error),
             ("a session ID with a space", ["run", "--session", "a b", "Question"], {}, 2, id_error),
             ("a session ID of 57 characters", ["run", "--session", "x" * 57, "Question"], {}, 2, id_error),
             ("--db without a path", ["run", "--db"], {}, 2, "argument --db: expected one argument"),
             ("--db in a folder that does not exist", ["run", "--db", "missing/eq.db", "Question"], {}, 1,
              'cannot open workspace "missing/eq.db": unable to open database file: missing/eq.db')]
    with Lab() as lab:
        for name, args, options, code, error in cases:
            done, reply, lines = lab.reply(*args, **options)
            check(f"{name} gives a structured error",
                  done.code == code and lines == 1 and bool(reply) and reply["status"] == "error"
                  and reply["error"] == error and reply["answer"] is None, f"exit {done.code}, {reply!r}")
        check("a refused call adds no question and makes no model request", lab.users() == [] and lab.requests() == 0,
              f"{lab.users()!r}, {lab.requests()} requests")
        check("--db in a folder that does not exist creates no folder", not (lab.work / "missing").exists())
        done = lab.run("run", "--text", "one", "two")
        check("--text sends an argument error to standard error",
              done.code == 2 and not done.out and done.err == "provide a single quoted prompt\n",
              f"exit {done.code}, stdout {done.out!r}, stderr {done.err!r}")
        done = lab.run("--text", "What is 16 + 17?")
        check("a top-level --text is not a command and names the help",
              done.code == 1 and not done.out and done.err == 'Walnut · unknown option "--text". Run walnut --help-all\n',
              f"exit {done.code}, {done.err!r}")


def continued():
    with Lab([ANSWER] * 6) as lab:
        first, reply, _ = lab.reply("run", "--session", "review", "Find the three largest expenses.")
        second, reply2, _ = lab.reply("run", "--session", "review", "Which are recurring?")
        check("the same session ID continues the conversation",
              first.code == second.code == 0 and bool(reply) and bool(reply2)
              and reply["session"] == reply2["session"] == "review" and reply["turn"] < reply2["turn"]
              and lab.users("agent-review") == ["Find the three largest expenses.", "Which are recurring?"],
              f"{reply!r} {reply2!r}")
        done = lab.run("log", "agent-review")
        check("walnut log shows the questions and the answers of the session",
              done.code == 0 and "Find the three largest expenses." in done.out and "Which are recurring?" in done.out
              and done.out.count("The answer is 33.") == 2, f"exit {done.code}, stdout {done.out[-300:]!r}")
        _, one, _ = lab.reply("run", "First fresh question")
        _, two, _ = lab.reply("run", "Second fresh question")
        sessions = lab.rows("SELECT count(DISTINCT session) FROM _log WHERE kind='user'")
        check("two calls without a session ID start two conversations",
              bool(one) and bool(two) and one["session"] != two["session"] and sessions == [(3,)],
              f"{one and one['session']!r} {two and two['session']!r} {sessions!r}")
        (lab.work / "sub").mkdir()
        done = lab.run("run", "--db", "sub/other.db", "--text", "Question in another workspace")
        other = lab.rows("SELECT json_extract(body,'$') FROM _log WHERE kind='user'", db=lab.work / "sub" / "other.db")
        check("--db selects another workspace and names it on standard error",
              done.code == 0 and done.out == "The answer is 33.\n" and done.err == "Created workspace sub/other.db\n"
              and [row[0] for row in other] == ["Question in another workspace"]
              and "Question in another workspace" not in lab.users(), f"exit {done.code}, {done.out!r}, {done.err!r}, {other!r}")


def paused():
    with Lab([SLEEP, ANSWER]) as lab:
        done, reply, _ = lab.reply("run", "--session", "wait", "Wait for the morning")
        wake = lab.rows("SELECT count(*) FROM _wakeups")
        check("a turn that sleeps exits with 3 and the status paused",
              done.code == 3 and bool(reply) and reply["status"] == "paused" and reply["answer"] is None
              and reply["error"] is None and reply["turn"] == 2 and wake == [(1,)], f"exit {done.code}, {reply!r}, wake rows {wake!r}")
        check("a paused turn has no end row", lab.kinds(2)[-1] == "result", f"{lab.kinds(2)!r}")
        done, reply, _ = lab.reply("run", "--session", "wait", "--resume")
        check("--resume before the wake time pauses again with exit 3",
              done.code == 3 and bool(reply) and reply["status"] == "paused" and lab.requests() == 1,
              f"exit {done.code}, {reply!r}, {lab.requests()} requests")
        time.sleep(6.5)
        done, reply, _ = lab.reply("run", "--session", "wait", "--resume")
        check("--resume after the wake time completes the turn with exit 0",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and reply["answer"] == "The answer is 33."
              and reply["turn"] == 2 and lab.requests() == 2 and lab.rows("SELECT count(*) FROM _wakeups") == [(0,)]
              and lab.kinds(2)[-2:] == ["model", "end"], f"exit {done.code}, {reply!r}, {lab.requests()} requests")
    short = {"exec": {"language": "python", "code": 'request("sleep_until", {"after": 5})'}}
    with Lab([short, ANSWER]) as lab:
        done = lab.run("run", "--session", "later", "--text", "-", stdin="Piped note\n")
        check("piped input with --text gives exit 3 and names the paused session on standard error",
              done.code == 3 and not done.out and done.err == "Paused session later\n"
              and lab.users("agent-later") == ["Piped note\n"], f"exit {done.code}, stdout {done.out!r}, stderr {done.err!r}")
        for label, extra, options in [("a prompt argument", ["A new message"], {}),
                                      ("piped input", [], dict(stdin="Piped while paused\n"))]:
            done, reply, _ = lab.reply("run", "--session", "later", *extra, **options)
            check(f"a new message with {label} in a paused session exits with 4",
                  done.code == 4 and bool(reply) and reply["status"] == "error" and reply["error"] == "session busy",
                  f"exit {done.code}, {reply!r}")
        done = lab.run("run", "--session", "later", "--text", "A new message")
        check("--text sends the busy error to standard error",
              done.code == 4 and not done.out and done.err == "session busy\n",
              f"exit {done.code}, stdout {done.out!r}, stderr {done.err!r}")
        check("a refused new message leaves no row in the paused turn",
              lab.users("agent-later") == ["Piped note\n"] and lab.requests() == 1, f"{lab.users('agent-later')!r}")
        time.sleep(5.5)
        done = lab.run("run", "--session", "later", "--text", "--resume")
        check("--text with --resume prints the answer after the wake time",
              done.code == 0 and done.out == "The answer is 33.\n" and not done.err,
              f"exit {done.code}, stdout {done.out!r}, stderr {done.err!r}")


def busy():
    with Lab([ANSWER, {"pause": 40}]) as lab:
        lab.run("run", "--session", "held", "First question")
        child = subprocess.Popen([BINARY, "run", "--session", "held", "Second question"], env=lab.env(),
                                 cwd=str(lab.work), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                 stderr=subprocess.DEVNULL)
        held = lab.server.paused.wait(30)
        try:
            if not held:
                check("another process holds the session", False, "the model request of the other process did not arrive")
            for label, extra, options in [("a prompt argument", ["Third question"], {}),
                                          ("piped input", [], dict(stdin="Piped while busy\n"))]:
                done, reply, _ = lab.reply("run", "--session", "held", *extra, **options)
                check(f"a new prompt with {label} in a busy session exits with 4",
                      done.code == 4 and bool(reply) and reply["status"] == "error" and reply["error"] == "session busy"
                      and lab.requests() == 2, f"exit {done.code}, {reply!r}, {lab.requests()} requests")
            done = lab.run("run", "--session", "held", "--text", "Third question")
            check("--text sends the busy error to standard error",
                  done.code == 4 and not done.out and done.err == "session busy\n",
                  f"exit {done.code}, stdout {done.out!r}, stderr {done.err!r}")
            done, reply, _ = lab.reply("run", "--session", "held", "--resume")
            check("--resume in a busy session exits with 4 and names the lease",
                  done.code == 4 and bool(reply) and re.fullmatch(r"session busy · lease ends in \d+ seconds", reply["error"] or ""),
                  f"exit {done.code}, {reply!r}")
            check("a refused prompt leaves no row in the session", lab.users("agent-held") == ["First question", "Second question"],
                  f"{lab.users('agent-held')!r}")
        finally:
            lab.server.release.set()
            child.wait(60)


def nested():
    hello = {"text": "nested says hello"}
    with Lab([nested_call(["run", "nested prompt"]), hello, ANSWER]) as lab:
        done, reply, _ = lab.reply("run", "--session", "outer", "--yolo", "Start the nested call")
        inner = lab.nested("agent-outer", "Exit 0\n")
        ends = sorted(row[0] for row in lab.rows("SELECT session FROM _log WHERE kind='end'"))
        check("a nested call without --db writes its turn into the same workspace",
              done.code == 0 and bool(reply) and reply["answer"] == "The answer is 33." and bool(inner)
              and inner["status"] == "ok" and inner["answer"] == "nested says hello" and bool(inner["session"])
              and ends == sorted(["agent-outer", "agent-" + inner["session"]]) and lab.requests() == 3,
              f"exit {done.code}, {reply!r}, nested {inner!r}, turns with an end {ends!r}")
    with Lab([nested_call(["run", "nested prompt"]), hello, ANSWER]) as lab:
        (Path(lab.tmp) / "separate").mkdir()
        target = Path(lab.tmp) / "separate" / "other.db"
        lab.server.replies[0] = nested_call(["--db", str(target), "run", "nested prompt"])
        done = lab.run("run", "--session", "outer", "--yolo", "Start the nested call")
        inner = lab.nested("agent-outer", "Exit 0\n") if done.code == 0 else None
        tables = lab.rows("SELECT session, kind FROM _log ORDER BY id", db=target) if target.exists() else []
        check("a nested call with --db writes only into the other workspace",
              done.code == 0 and target.exists() and bool(inner) and inner["status"] == "ok" and bool(tables)
              and sorted(set(row[0] for row in tables)) == ["agent-" + inner["session"]]
              and tables[-1][1] == "end" and lab.rows("SELECT DISTINCT session FROM _log") == [("agent-outer",)],
              f"exit {done.code}, exists {target.exists()}, nested {inner!r}, inner rows {tables!r}")
    with Lab([nested_call(["run", "-"]), ANSWER]) as lab:
        done, reply, _ = lab.reply("run", "--session", "outer", "--yolo", "Start the nested call without input")
        inner = lab.nested("agent-outer", "Exit 2\n")
        check("a nested call without input gets the empty prompt error and the outer turn ends",
              done.code == 0 and bool(reply) and reply["status"] == "ok" and bool(inner)
              and inner["error"] == "the prompt is empty" and lab.requests() == 2,
              f"exit {done.code}, nested {inner!r}, {lab.requests()} requests")
    with Lab([nested_call(["--db", "sub/rel.db", "run", "nested prompt"]), hello, ANSWER]) as lab:
        (lab.work / "sub").mkdir()
        done = lab.run("run", "--session", "outer", "--yolo", "Start the nested call with a relative workspace")
        other = lab.work / "sub" / "rel.db"
        check("a relative --db in a nested call resolves against the folder of the outer call",
              done.code == 0 and other.is_file()
              and lab.rows("SELECT count(*) FROM _log WHERE kind='user'", db=other) == [(1,)]
              and lab.rows("SELECT count(*) FROM _log WHERE kind='user'") == [(1,)], f"exit {done.code}, file {other.is_file()}")


def model_error():
    failed = re.compile(r"\(HTTP 400\) · use walnut run --session [0-9a-f]+ --resume$")
    with Lab([{"status": 400}, {"status": 400}]) as lab:
        done = lab.run("run", "--text", "This fails")
        check("a model error with --text gives exit 1 and the error on standard error",
              done.code == 1 and not done.out and done.err.count("\n") == 1 and failed.search(done.err.rstrip("\n")),
              f"exit {done.code}, stdout {done.out!r}, stderr {done.err[:120]!r}")
        done, reply, lines = lab.reply("run", "This fails again")
        check("a model error gives exit 1 and a JSON line with the error",
              done.code == 1 and lines == 1 and bool(reply) and reply["status"] == "error"
              and reply["answer"] is None and failed.search(reply["error"] or ""),
              f"exit {done.code}, {lines} lines, {str(reply)[:200]!r}")


SCENARIOS = [fresh, refused, continued, paused, busy, nested, model_error]

if __name__ == "__main__":
    BINARY = str(Path(sys.argv[1]).resolve(strict=True))
    for scenario in SCENARIOS:
        try:
            scenario()
        except Exception as error:
            check(scenario.__name__, False, f"{type(error).__name__}: {error}"[:700])
    print(f"{sum(RESULTS)}/{len(RESULTS)} checks passed")
    sys.exit(0 if RESULTS and all(RESULTS) else 1)
