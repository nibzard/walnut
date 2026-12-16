import json
import os
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from collections import namedtuple
from http.server import ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "smoke"))
from fake_provider import Handler, item

LONG = ("WITH RECURSIVE a(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM a WHERE x < 250) "
        "SELECT count(*) FROM a, a b, a c, a d")
BIG = "select replace(hex(zeroblob(1200)),'0','x') as text"
EXCERPT = "[Older tool excerpt. Retrieve the recorded output from _log id {} before relying on it.]"
RESUME = "interrupted · use walnut run --session main --resume"
NEXT = ["error", "model", "end"]
SESSION = "agent-main"
Done = namedtuple("Done", "code out err seconds")
RESULTS = []
BINARY = None


class Fault(Handler):
    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        server = self.server
        with server.lock:
            server.requests.append(dict(path=self.path, body=json.loads(data or b"{}"), at=time.monotonic()))
            reply = server.hook(server.requests[-1]) if server.hook else None
            if reply is None and self.path != "/decisions":
                reply = server.replies.pop(0) if server.replies else dict(text=server.final)
        if self.path == "/decisions":
            return self.send(dict(answers=[], usage=dict(input_tokens=10, output_tokens=1)))
        if reply.get("sleep"):
            server.slept.set()
            time.sleep(reply["sleep"])
            try:
                closed = self.connection.recv(1, socket.MSG_PEEK | socket.MSG_DONTWAIT) == b""
            except BlockingIOError:
                closed = False
            server.abandoned += closed
            server.woke.set()
        try:
            if "raw" in reply:
                self.send(reply["raw"])
            elif reply.get("status"):
                self.send_error(reply["status"])
            else:
                self.send(dict(output=[item(reply)],
                               usage=dict(input_tokens=reply.get("tokens", 100), output_tokens=10)))
        except OSError:
            pass


class Lab:
    def __init__(self, replies=(), route=False):
        self.tmp = tempfile.TemporaryDirectory(prefix="walnut-faults-")
        self.root = Path(self.tmp.name)
        self.home, self.work = self.root / "home", self.root / "work"
        self.home.mkdir()
        self.work.mkdir()
        self.db = self.root / "state.db"
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Fault)
        self.server.replies = list(replies)
        self.server.requests = []
        self.server.lock = threading.Lock()
        self.server.hook = None
        self.server.slept = threading.Event()
        self.server.woke = threading.Event()
        self.server.abandoned = 0
        self.env = dict(os.environ, HOME=str(self.home), WALNUT_DB=str(self.db), WALNUT_NO_STATUS="1",
                        OPENAI_API_KEY="offline",
                        OPENAI_BASE_URL=f"http://127.0.0.1:{self.server.server_port}")
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        try:
            self.run("config", "luna_review", "0")
            if not route:
                self.run("config", "route", "0")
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

    def run(self, *args, timeout=90):
        started = time.monotonic()
        done = subprocess.run([BINARY, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=timeout)
        return Done(done.returncode, done.stdout, done.stderr, time.monotonic() - started)

    def rows(self, sql, params=()):
        con = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        try:
            return con.execute(sql, params).fetchall()
        finally:
            con.close()

    def write(self, sql, params=()):
        con = sqlite3.connect(self.db)
        try:
            con.execute(sql, params)
            con.commit()
        finally:
            con.close()

    def mail(self, body):
        self.write("INSERT INTO _team_messages(sender,recipient,body) VALUES ('agent-peer',?,?)", [SESSION, body])

    def sends(self):
        return sum(request["path"] == "/responses" for request in self.server.requests)

    def gaps(self):
        sent = [request["at"] for request in self.server.requests if request["path"] == "/responses"]
        return [later - earlier for earlier, later in zip(sent, sent[1:])]

    def inputs(self):
        return [json.dumps(request["body"].get("input")) for request in self.server.requests
                if request["path"] == "/responses"]

    def kinds(self, turn=None):
        where = "" if turn is None else f" WHERE turn={turn}"
        return [row[0] for row in self.rows(f"SELECT kind FROM _log{where} ORDER BY id")]

    def turn(self):
        return self.rows("SELECT max(turn) FROM _log WHERE session=?", [SESSION])[0][0]

    def tail(self, turn=None):
        kinds = self.kinds(turn)
        return kinds[kinds.index("route") + 1:] if "route" in kinds else kinds

    def called(self, call):
        rows = self.rows("SELECT at FROM _log WHERE kind='model' AND body->>'$[0].call_id'=?", [call])
        return rows[0][0] if rows else float("nan")

    def summary(self, turn):
        return self.rows("SELECT id, body->>'keep_from' FROM _log WHERE kind='summary' AND turn=?", [turn])

    def results(self):
        return self.rows("SELECT id, body->>'output', body->>'call_id', at FROM _log WHERE kind='result' ORDER BY id")

    def holds(self, text):
        return self.rows("SELECT count(*) FROM _log WHERE kind<>'error' AND instr(body, ?) > 0", [text])[0][0]

    def journal_mail(self, body):
        return self.rows("SELECT count(*) FROM _log WHERE kind IN ('user','mail','context','model','end') "
                         "AND instr(body, ?) > 0", [body])[0][0]

    def usage(self, kind):
        return self.rows("SELECT count(*) FROM _usage WHERE session=? AND kind=?", [SESSION, kind])[0][0]

    def leased(self):
        return any(row[0] > time.time() for row in self.rows("SELECT until FROM _runs WHERE session=?", [SESSION]))

    def stopped(self, reason):
        return self.rows("SELECT body->>'error' FROM _log WHERE kind='error'") == [(reason,)]


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f" :: {detail}"), flush=True)


def hinted(text, session="main"):
    return f"{text} · use walnut run --session {session} --resume"


def field(out, name):
    try:
        return json.loads(out).get(name)
    except ValueError:
        return None


def state(done, lab):
    kinds = lab.kinds()
    shown = kinds if len(kinds) <= 16 else kinds[-16:]
    return (f"exit {done.code} after {done.seconds:.1f} s, out {done.out.strip()[:170]!r}, "
            f"err {done.err.strip()[:120]!r}, journal {shown}")


def sql(code, call="step"):
    return dict(exec=dict(language="sql", code=code), id=call)


def incomplete():
    raw = dict(id="r", status="incomplete", incomplete_details=dict(reason="max_output_tokens"),
               output=[dict(type="message", role="assistant",
                            content=[dict(type="output_text", text="partial an")])],
               usage=dict(input_tokens=100, output_tokens=10))
    reason = "model response incomplete: max_output_tokens"
    with Lab([dict(raw=raw), dict(text="second answer"), dict(raw=raw)]) as lab:
        done = lab.run("run", "--session", "main", "first question")
        reply = json.loads(done.out) if done.out.strip().startswith("{") else {}
        check("an incomplete response is reported",
              done.code == 1 and reply.get("status") == "error" and reply.get("answer") is None
              and reply.get("error") == hinted(reason) and lab.tail() == ["error"] and lab.stopped(reason)
              and lab.holds("partial an") == 0
              and lab.usage("model") == 1 and not lab.leased(), state(done, lab))
        busy = lab.run("run", "--session", "main", "another question")
        check("a new prompt is refused while the failed turn stays open",
              busy.code == 4 and lab.tail() == ["error"], state(busy, lab))
        again = lab.run("run", "--session", "main", "--resume")
        check("the session resumes after an incomplete response",
              again.code == 0 and field(again.out, "answer") == "second answer"
              and lab.tail() == NEXT, state(again, lab))
        plain = lab.run("run", "--text", "--session", "other", "first question")
        check("text mode reports the error on standard error",
              plain.code == 1 and plain.out.strip() == "" and plain.err.strip() == hinted(reason, "other"),
              f"exit {plain.code}, out {plain.out.strip()[:170]!r}, err {plain.err.strip()[:170]!r}")


def refusal():
    raw = dict(id="r", status="completed", usage=dict(input_tokens=100, output_tokens=10),
               output=[dict(type="message", role="assistant",
                            content=[dict(type="refusal", refusal="I cannot help with that.")])])
    with Lab([dict(raw=raw), dict(text="later answer")]) as lab:
        done = lab.run("run", "--session", "main", "first question")
        check("a refusal is reported",
              done.code == 1 and field(done.out, "status") == "error" and field(done.out, "answer") is None
              and field(done.out, "error") == hinted("model refused: I cannot help with that.")
              and lab.tail() == ["error"] and lab.stopped("model refused: I cannot help with that.")
              and lab.holds("I cannot help") == 0 and lab.usage("model") == 1
              and not lab.leased(), state(done, lab))


EMPTY = [
    ("output without items", [], "missing model output"),
    ("output with reasoning only", [dict(type="reasoning", summary=[])],
     "model response has no answer or tool call"),
    ("output with spaces only", [dict(type="message", role="assistant",
                                      content=[dict(type="output_text", text="   ")])],
     "model response has no answer or tool call"),
    ("output with a newline only", [dict(type="message", role="assistant",
                                         content=[dict(type="output_text", text=" \n ")])],
     "model response has no answer or tool call"),
]


def empty():
    for name, output, wanted in EMPTY:
        raw = dict(id="r", status="completed", usage=dict(input_tokens=100, output_tokens=10), output=output)
        with Lab([dict(raw=raw), dict(text="later answer")]) as lab:
            done = lab.run("run", "--session", "main", "first question", timeout=60)
            check(f"{name} is reported",
                  done.code == 1 and field(done.out, "error") == hinted(wanted) and lab.tail() == ["error"]
                  and lab.stopped(wanted)
                  and not lab.leased() and done.seconds < 20, state(done, lab))


def retry():
    with Lab([dict(status=503), dict(text="ok after one retry")]) as lab:
        done = lab.run("run", "--session", "main", "first question")
        gaps = [round(gap, 1) for gap in lab.gaps()]
        check("one failed reply is retried",
              done.code == 0 and field(done.out, "answer") == "ok after one retry" and lab.sends() == 2
              and lab.tail() == ["model", "end"] and lab.usage("model") == 1 and 0.8 < gaps[0] < 4,
              f"{state(done, lab)}, {lab.sends()} requests at gaps {gaps} s")


def stop(lab, ready, delay):
    child = subprocess.Popen([BINARY, "run", "--session", "main", "first question"], env=lab.env, cwd=lab.work,
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        end = time.monotonic() + 30
        while not ready() and child.poll() is None and time.monotonic() < end:
            time.sleep(0.05)
        time.sleep(delay)
        started = time.monotonic()
        child.send_signal(signal.SIGINT)
        out, err = child.communicate(timeout=30)
        return Done(child.returncode, out, err, time.monotonic() - started)
    finally:
        if child.poll() is None:
            child.kill()
            child.communicate()


def resumed(lab, wanted, sends, name):
    again = lab.run("run", "--session", "main", "--resume")
    check(name, again.code == 0 and field(again.out, "answer") == wanted
          and lab.tail() == NEXT and lab.sends() == sends, state(again, lab))


def interrupt_backoff():
    with Lab([dict(status=503), dict(status=503), dict(text="answer after the interrupt")]) as lab:
        done = stop(lab, lambda: lab.sends() >= 2, 0.5)
        time.sleep(2.5)
        check("an interrupt stops a retry",
              done.code == 130 and done.seconds < 3 and field(done.out, "error") == RESUME
              and lab.sends() == 2 and lab.tail() == ["error"] and lab.stopped("interrupted")
              and not lab.leased() and lab.usage("model") == 0,
              f"{state(done, lab)}, {lab.sends()} requests")
        resumed(lab, "answer after the interrupt", 3, "the session resumes after an interrupt")


def interrupt_wait():
    with Lab([dict(status=503), dict(sleep=3, status=503), dict(text="answer after the interrupt")]) as lab:
        done = stop(lab, lab.server.slept.is_set, 0.3)
        lab.server.woke.wait(15)
        time.sleep(2.5)
        check("an interrupt closes the open request",
              done.code == 130 and done.seconds < 3 and field(done.out, "error") == RESUME
              and lab.server.abandoned == 1 and lab.sends() == 2 and lab.tail() == ["error"]
              and lab.stopped("interrupted") and not lab.leased(),
              f"{state(done, lab)}, {lab.sends()} requests, {lab.server.abandoned} closed by the client")
        resumed(lab, "answer after the interrupt", 3, "the session resumes after a closed request")


def exhausted():
    with Lab([dict(status=503)] * 6 + [dict(text="answer after six failures")]) as lab:
        done = lab.run("run", "--session", "main", "first question", timeout=150)
        text = field(done.out, "error") or ""
        gaps = [round(gap, 1) for gap in lab.gaps()]
        spaced = all(-0.1 < gap - wait < 5 for gap, wait in zip(gaps, [1, 2, 4, 8, 16]))
        check("six failed replies stop the call",
              done.code == 1 and text.startswith("503 ") and "Error code: 503" in text and lab.sends() == 6
              and lab.tail() == ["error"] and text.endswith(RESUME[len("interrupted"):]) and not lab.leased() and spaced,
              f"{state(done, lab)}, {lab.sends()} requests at gaps {gaps} s")
        resumed(lab, "answer after six failures", 7, "the session resumes after six failed replies")


def timeout():
    NEXT = ["model", "result", "model", "result", "model", "end"]
    with Lab([sql(LONG, "slow"), sql("select 'next query works' as note", "next"), dict(text="finished")]) as lab:
        done = lab.run("run", "--session", "main", "run the long query", timeout=120)
        rows = {row[2]: row for row in lab.results()}
        started = lab.called("slow")
        slow, following = rows.get("slow"), rows.get("next")
        output, limit, gap = outputs(slow, following, started)
        check("a query timeout names the limit",
              done.code == 0 and output == "error: batch rolled back: SQL timeout", f"{state(done, lab)}, {output!r}")
        check("a query stops at sql_timeout",
              9 <= limit <= 14 and output.startswith("error: batch rolled back:"),
              f"{limit:.1f} s against the limit of 10 s, {output!r}")
        check("the next query runs after a timeout",
              following is not None and following[1] == "note\nnext query works" and gap < 3
              and lab.tail() == NEXT, state(done, lab))


def rollback():
    code = "insert into note values('written before the timeout'); " + LONG
    NEXT = ["model", "result", "model", "result", "model", "end"]
    replies = [sql(code, "write"), sql("select count(*) as rows_left from note", "count"), dict(text="finished")]
    with Lab(replies) as lab:
        lab.write("CREATE TABLE note(k TEXT)")
        lab.run("config", "sql_timeout", "1")
        done = lab.run("run", "--session", "main", "write, then run the long query", timeout=120)
        rows = {row[2]: row for row in lab.results()}
        write, count = rows.get("write"), rows.get("count")
        output, limit, gap = outputs(write, count, lab.called("write"))
        left = count[1] if count else ""
        check("a timed out batch is rolled back",
              done.code == 0 and 0.5 <= limit <= 3 and output.startswith("error: batch rolled back:")
              and left == "rows_left\n0" and lab.rows("SELECT count(*) FROM note") == [(0,)],
              f"{state(done, lab)}, {output!r}, {left!r}, {limit:.1f} s against the limit of 1 s")
        check("the next query runs after a rollback",
              count is not None and gap < 3 and lab.tail() == NEXT, state(done, lab))


def outputs(first, second, started):
    if first is None:
        return "", float("nan"), float("nan")
    return first[1], first[3] - started, second[3] - first[3] if second else float("nan")


def smoke_cases():
    done = subprocess.run([sys.executable, str(ROOT / "smoke" / "run.py"), "compact-mid-turn", "compact-next-turn",
                           "--bin", BINARY], cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                          timeout=240)
    check("smoke cases compact-mid-turn and compact-next-turn pass",
          done.returncode == 0 and done.stdout.strip().endswith("2/2 cases passed"),
          f"exit {done.returncode}, out {done.stdout.strip()[-300:]!r}, err {done.stderr.strip()[-300:]!r}")


EARLIER = [dict(text="first answer"), dict(text="Summary: the first question was answered.")]


def mail_at_start():
    with Lab(EARLIER + [dict(text="second answer")]) as lab:
        lab.run("config", "compact_at", "100")
        lab.run("run", "--session", "main", "FIRSTQUESTION")
        lab.mail("MAILBODY-START")
        done = lab.run("run", "--session", "main", "SECONDQUESTION")
        turn = lab.turn()
        inputs = lab.inputs()
        summary = lab.summary(turn)
        check("compaction leaves unread mail out of the summary",
              done.code == 0 and len(inputs) == 3
              and lab.tail(turn) == ["summary", "model", "end"]
              and "FIRSTQUESTION" in inputs[1] and "MAILBODY-START" not in inputs[1]
              and "SECONDQUESTION" not in inputs[1], f"{state(done, lab)}, {len(inputs)} requests")
        seen = lab.rows("SELECT seen IS NOT NULL FROM _team_messages WHERE body='MAILBODY-START'")
        check("compaction delivers unread mail once",
              len(summary) == 1 and summary[0][1] == summary[0][0] and inputs[2].count("MAILBODY-START") == 1
              and lab.journal_mail("MAILBODY-START") == 1 and seen == [(1,)],
              f"summary {summary!r}, mail {inputs[2].count('MAILBODY-START')} times in the next request, "
              f"{lab.journal_mail('MAILBODY-START')} journal rows, seen {seen!r}")
        check("compaction keeps the new prompt and drops the old turn",
              inputs[2].count("SECONDQUESTION") == 1
              and inputs[2].count("Summary: the first question was answered.") == 1
              and "FIRSTQUESTION" not in inputs[2], f"{inputs[2][:300]!r}")


def mail_before_first_reply():
    with Lab(EARLIER + [dict(text="second answer")], route=True) as lab:
        lab.run("config", "compact_at", "100")
        lab.run("run", "--session", "main", "FIRSTQUESTION")
        lab.server.hook = lambda request: lab.mail("MAILBODY-ROUTE") if request["path"] == "/decisions" else None
        done = lab.run("run", "--session", "main", "SECONDQUESTION")
        turn = lab.turn()
        inputs = lab.inputs()
        summary = lab.summary(turn)
        mail = lab.rows("SELECT id FROM _log WHERE kind='mail' AND turn=?", [turn])
        check("mail before the first reply stays out of the summary",
              done.code == 0 and len(inputs) == 3
              and lab.tail(turn) == ["mail", "summary", "model", "end"]
              and "FIRSTQUESTION" in inputs[1] and "MAILBODY-ROUTE" not in inputs[1]
              and "SECONDQUESTION" not in inputs[1], f"{state(done, lab)}, {len(inputs)} requests")
        check("compaction delivers mail from before the first reply once",
              len(summary) == 1 and len(mail) == 1 and summary[0][1] == mail[0][0]
              and inputs[2].count("MAILBODY-ROUTE") == 1 and inputs[2].count("SECONDQUESTION") == 1
              and "FIRSTQUESTION" not in inputs[2],
              f"summary {summary!r}, mail row {mail!r}, "
              f"mail {inputs[2].count('MAILBODY-ROUTE')} times in the next request")


def mail_inside_turn():
    replies = [sql("insert into note values('one')", "one"), dict(text="mid answer")]
    with Lab(replies) as lab:
        lab.write("CREATE TABLE note(k TEXT)")
        lab.server.hook = lambda request: lab.mail("MAILBODY-PLAIN") if lab.sends() == 1 else None
        lab.run("run", "--session", "main", "MIDQUESTION")
        inputs = lab.inputs()
        check("unread mail inside a turn is delivered without a compaction",
              len(inputs) == 2 and inputs[1].count("MAILBODY-PLAIN") == 1, f"{len(inputs)} requests")


def mail_inside_compaction():
    replies = [sql("insert into note values('one')", "one"), dict(text="Summary: one note was saved."),
               dict(text="mid answer")]
    with Lab(replies) as lab:
        lab.write("CREATE TABLE note(k TEXT)")
        lab.run("config", "compact_at", "100")
        lab.server.hook = lambda request: lab.mail("MAILBODY-INSIDE") if lab.sends() == 1 else None
        done = lab.run("run", "--session", "main", "MIDQUESTION")
        inputs = lab.inputs()
        summary = lab.summary(lab.turn())
        mail = lab.rows("SELECT id FROM _log WHERE kind='mail'")
        before = inputs[1].count("MAILBODY-INSIDE") if len(inputs) > 1 else None
        after = inputs[2].count("MAILBODY-INSIDE") if len(inputs) > 2 else None
        check("compaction inside a turn keeps unread mail",
              done.code == 0 and before == 0 and after == 1 and len(summary) == 1 and len(mail) == 1
              and summary[0][1] == mail[0][0]
              and lab.tail() == ["model", "result", "mail", "summary", "model", "end"],
              f"summary request has the mail {before} times, the next request {after} times; "
              f"summary {summary!r}, mail row {mail!r}")


def cut(text, log_id):
    return text[:450] + "\n" + EXCERPT.format(log_id) + "\n" + text[-150:]


def history_limits():
    replies = [dict(sql(BIG, "b"), tokens=20), dict(text="first answer", tokens=110),
               dict(text="Summary: the first question was answered.", tokens=20)]
    replies += [dict(sql(BIG, f"c{i}"), tokens=20) for i in range(8)]
    replies.append(dict(text="second answer", tokens=20))
    with Lab(replies) as lab:
        lab.run("config", "compact_at", "100")
        lab.run("run", "--session", "main", "FIRSTQUESTION")
        done = lab.run("run", "--session", "main", "SECONDQUESTION")
        inputs = lab.inputs()
        last = json.loads(inputs[-1]) if inputs else []
        actual = {entry.get("call_id"): entry.get("output") for entry in last
                  if entry.get("type") == "function_call_output"}
        results = lab.results()
        wanted = {call: cut(output, log_id) if call in ("c0", "c1") else output
                  for log_id, output, call, _ in results if call != "b"}
        check("history after a compaction keeps only the new turn",
              done.code == 0 and len(inputs) == 12 and "FIRSTQUESTION" in inputs[2]
              and all("FIRSTQUESTION" not in text for text in inputs[3:])
              and inputs[-1].count("SECONDQUESTION") == 1
              and inputs[-1].count("Summary: the first question was answered.") == 1
              and "b" not in actual and len(actual) == 8, f"{len(inputs)} requests, calls {sorted(actual)!r}")
        wrong = sorted(call for call, output in wanted.items() if actual.get(call) != output)
        check("history after a compaction cuts old results", not wrong,
              f"wrong output for {wrong!r}: " + ", ".join(f"{call} {len(actual.get(call) or '')} against "
              f"{len(wanted[call])} characters" for call in wrong))


SCENARIOS = [incomplete, refusal, empty, retry, interrupt_backoff, interrupt_wait, exhausted, timeout, rollback,
             smoke_cases, mail_at_start, mail_before_first_reply, mail_inside_turn, mail_inside_compaction,
             history_limits]

if __name__ == "__main__":
    BINARY = str(Path(sys.argv[1]).resolve())
    for scenario in SCENARIOS:
        try:
            scenario()
        except Exception as error:
            check(scenario.__name__, False, f"{type(error).__name__}: {error}"[:700])
    print(f"{sum(RESULTS)}/{len(RESULTS)} checks passed")
    sys.exit(0 if all(RESULTS) else 1)
