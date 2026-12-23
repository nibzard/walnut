import fcntl
import hashlib
import json
import os
import pty
import re
import select
import shutil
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

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve

RESULTS = []
BINARY = None
RUNTIME = Path(os.environ.get("WALNUT_CPYTHON_WASM") or Path.home() / ".cache/walnut/cpython-wasi")
QUESTION = r"Approve\? \[Y/n/r(/g)?/yolo\] >"
READ_ONLY = "error: Local files are read only. Use read_local and search_local. Do not retry commands or edits."
PATH_REASON = "use a relative path without hidden names or parent traversal"
NO_ACCESS = "error: start chat with walnut --allow-local"
NO_GIT = "error: Git access unavailable. Use read_local and search_local for visible files."
NO_DELIVERY = "cannot queue delivery. Start a new turn with --allow-delivery"
NO_RESEARCHERS = "error: directory reads unavailable or declined; no researchers started"
GIT_CHOICE = "g  Read only with Git status, history and diffs, including hidden tracked files"
READ = "request('read_local', {'path': 'notes.txt'})"
COMMAND = "request('command', {'argv': ['echo', 'hello-perm']})"
EDIT = "request('edit_local', {'path': 'notes.txt', 'old': 'alpha', 'new': 'beta'})"


def call(code, name, language="python"):
    return {"exec": {"language": language, "code": code}, "id": name}


def text(answer):
    return {"text": answer}


def steps(key, *replies):
    return {(key, number): reply for number, reply in enumerate(replies, 1)}


def delegate(tasks, **options):
    return call(f"request('delegate', {dict(tasks=list(tasks), **{'local': True, **options})!r})", "delegate")


def view(name, **options):
    return call(f"request('repository', {dict(view=name, **options)!r})", f"git-{name}" + ("-" + options["path"] if "path" in options else ""))


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(f"PASS {name}" if ok else f"FAIL {name} :: {detail}", flush=True)


def skip(name, why):
    print(f"SKIP {name} :: {why}", flush=True)


class Model:
    def __init__(self, plan, parent=None):
        self.plan, self.parent, self.counts, self.keys = plan, parent, {}, []

    def hook(self, request):
        key = request.get("prompt_cache_key", "")
        if not self.keys:
            self.keys.append(key)
        number = self.counts.get(key, 0) + 1
        self.counts[key] = number
        step = ("parent", number) if key == (self.parent or self.keys[0]) else (key, number)
        return self.plan.get(step)


class Lab:
    def __init__(self, python=False):
        self.tmp = Path(tempfile.mkdtemp(prefix="walnut-permissions-"))
        self.home = self.tmp / "home"
        self.work = self.home / "work"
        self.work.mkdir(parents=True)
        self.db = self.tmp / "state.db"
        self.chats = []
        self.provider = serve()
        self.server = self.provider.__enter__()
        self.server.hook = Model({}).hook
        self.python = python and RUNTIME.is_dir()
        self.run("sql", "select 1")
        self.run("config", "route", "0")
        self.run("config", "luna_review", "0")
        self.server.requests.clear()

    def model(self, plan, parent=None):
        model = Model(plan, parent)
        self.server.hook = model.hook
        return model

    def env(self, **extra):
        env = dict(PATH=os.environ.get("PATH", os.defpath), LANG="C.UTF-8", HOME=str(self.home), WALNUT_DB=str(self.db),
                   WALNUT_NO_STATUS="1", **self.server.env)
        if self.python:
            env.update(WALNUT_CPYTHON_WASM=str(RUNTIME), WALNUT_CPYTHON_SOCK=str(self.tmp / "python.sock"), WALNUT_CPYTHON_DAEMON="0")
        env.update(extra)
        return env

    def run(self, *args, cwd=None, timeout=120):
        try:
            done = subprocess.run([str(BINARY), *args], env=self.env(), cwd=str(cwd or self.work), stdin=subprocess.DEVNULL,
                                  capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return -999, "", f"timeout after {timeout} seconds"
        return done.returncode, done.stdout, done.stderr

    def turn(self, *flags, cwd=None):
        code, out, err = self.run("run", *flags, "--session", "parent", "work", cwd=cwd)
        for _ in range(4):
            if code != 3:
                break
            code, out, err = self.run("run", "--session", "parent", "--resume", cwd=cwd)
        return code, out, err

    def rows(self, statement):
        con = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        try:
            return con.execute(statement).fetchall()
        finally:
            con.close()

    def outputs(self):
        return [row[0] for row in self.rows("select body->>'output' from _log where kind='result' order by id")]

    def results(self):
        return self.rows("select session,body->>'call_id',body->>'output' from _log where kind='result' order by id")

    def journal(self):
        return [row[0] for row in self.rows("select body from _log order by id")]

    def close(self):
        for chat in self.chats:
            chat.close()
        self.chats = []
        self.provider.__exit__(None, None, None)
        shutil.rmtree(self.tmp, ignore_errors=True)


def clean(data):
    data = re.sub(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)", "", data)
    data = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", data)
    data = re.sub(r"\x1b[()][0-9A-B]", "", data)
    return re.sub(r"\x1b[=>]", "", data).replace("\r", "")


class Chat:
    def __init__(self, lab, cwd=None, *flags):
        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
        self.proc = subprocess.Popen([str(BINARY), *flags], env=lab.env(TERM="xterm-256color", COLUMNS="120", LINES="40"),
                                     cwd=str(cwd or lab.work), stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        self.text = self.seen = ""
        lab.chats.append(self)

    def wait(self, pattern, timeout=30, quiet=1.2):
        start = last = time.monotonic()
        while time.monotonic() - start < timeout:
            if select.select([self.master], [], [], 0.1)[0]:
                try:
                    data = os.read(self.master, 65536)
                except OSError:
                    break
                if not data:
                    break
                chunk = clean(data.decode("utf-8", "replace"))
                self.text += chunk
                self.seen += chunk
                last = time.monotonic()
            elif re.search(pattern, self.text):
                if time.monotonic() - last > quiet:
                    return True
            elif time.monotonic() - last > 8:
                return False
        return bool(re.search(pattern, self.text))

    def take(self):
        out, self.text = self.text, ""
        return out

    def send(self, line):
        for char in line:
            os.write(self.master, char.encode())
            time.sleep(0.03)
        time.sleep(0.5)
        os.write(self.master, b"\r")
        time.sleep(0.3)

    def close(self):
        try:
            os.write(self.master, b"\x04")
            self.proc.communicate(timeout=30)
        except (OSError, subprocess.TimeoutExpired):
            self.proc.kill()
            self.proc.communicate()
        finally:
            os.close(self.master)


def start(lab, cwd=None, prompt="Read, then act."):
    chat = Chat(lab, cwd)
    chat.wait(r"›", 20)
    chat.take()
    chat.send(prompt)
    chat.wait(QUESTION, 30)
    return chat, chat.take()


def delivery():
    received = []

    class Hook(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            received.append((self.command, self.path, self.headers.get("Idempotency-Key"),
                             self.rfile.read(int(self.headers.get("Content-Length", 0)))))
            self.send_response(200)
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"{}")

    receiver = ThreadingHTTPServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=receiver.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{receiver.server_address[1]}/hook"
    message = {"url": url, "body": "Ready"}
    payload = json.dumps(message, separators=(",", ":"))
    insert = f"insert into outbox(kind,payload,key) values('webhook','{payload}','report-42')"
    queued = [("webhook", "report-42", "pending", message)]
    cases = [
        ("an outbox insert in SQL is refused under --yolo", ["--yolo"], call(insert, "sql", "sql"), f"error: batch rolled back: {NO_DELIVERY}", False),
        ("host('sql') with an outbox insert is refused under --yolo", ["--yolo"], call(f"host('sql', {{'code': {insert!r}}})", "sql"), json.dumps(f"error: {NO_DELIVERY}"), True),
        ("a webhook through walnut.outbox is refused under --yolo", ["--yolo"], call(f"import walnut; walnut.outbox({{'url': {url!r}, 'body': 'Ready'}}, 'report-42')", "outbox"), "RuntimeError: outbox emit requires --allow-delivery", True),
        ("a message to a peer is refused under --yolo", ["--yolo"], call("request('send', {'recipient': 'other:agent-x', 'body': 'Ready'})", "send"), "error: cross-workspace sends require --allow-delivery", False),
        ("an outbox insert in SQL is refused without a flag", [], call(insert, "sql", "sql"), f"error: batch rolled back: {NO_DELIVERY}", False),
    ]
    try:
        for name, flags, reply, expected, python in cases:
            if python and not RUNTIME.is_dir():
                skip(f"{name} and names --allow-delivery", "the CPython runtime is not installed")
                skip(f"{name} and leaves no delivery", "the CPython runtime is not installed")
                continue
            lab = Lab(python)
            try:
                lab.server.replies = [reply]
                code, out, err = lab.run("run", *flags, "queue a delivery")
                rows = lab.rows("select status from outbox")
                sent = lab.run("deliver")
                hits = list(received)
                del received[:]
                outputs = lab.outputs()
                check(f"{name} and names --allow-delivery", code == 0 and len(outputs) == 1 and outputs[0].endswith(expected),
                      f"exit {code} results {outputs} {err.strip()}")
                check(f"{name} and leaves no delivery", rows == [] and sent[:2] == (0, "sent 0\n") and hits == [], f"{rows} {sent} {hits}")
            finally:
                lab.close()
        for flags, name in ((["--yolo", "--allow-delivery"], "--yolo with --allow-delivery queues the delivery in SQL"),
                            (["--allow-delivery"], "--allow-delivery without --yolo queues the delivery in SQL")):
            lab = Lab()
            try:
                lab.server.replies = [call(insert, "sql", "sql")]
                code, out, err = lab.run("run", *flags, "queue a delivery")
                rows = [(kind, key, status, json.loads(body)) for kind, body, key, status in
                        lab.rows("select kind,payload,key,status from outbox")]
                check(name, code == 0 and rows == queued, f"exit {code} rows {rows} {out.strip()}")
            finally:
                lab.close()
        lab = Lab()
        try:
            lab.server.replies = [call(insert, "sql", "sql")]
            lab.run("run", "--yolo", "--allow-delivery", "queue a delivery")
            sent = lab.run("deliver")
            check("walnut deliver refuses a private address by default and keeps the delivery pending",
                  sent[0] == 0 and sent[1].strip() == "sent 0" and "outbox 1: webhook host has no public address; set webhook_private 1 to allow private hosts" in sent[2]
                  and lab.rows("select status,attempts,error from outbox") == [("pending", 1, "webhook host has no public address; set webhook_private 1 to allow private hosts")]
                  and received == [], f"{sent} {received}")
            lab.run("config", "webhook_private", "1")
            sent = lab.run("deliver")
            check("walnut deliver sends the delivery to a private address with webhook_private 1",
                  sent[0] == 0 and sent[1].strip() == "sent 1" and received == [("POST", "/hook", "report-42", b"Ready")]
                  and lab.rows("select status,attempts,error from outbox") == [("sent", 2, None)], f"{sent} {received}")
            again = lab.run("deliver")
            check("a second walnut deliver sends nothing again", again[0] == 0 and again[1].strip() == "sent 0" and len(received) == 1, f"{again} {received}")
        finally:
            lab.close()
        if not RUNTIME.is_dir():
            skip("--yolo with --allow-delivery queues the webhook from walnut.outbox", "the CPython runtime is not installed")
            return
        lab = Lab(True)
        try:
            lab.server.replies = [call(f"import walnut; walnut.outbox({{'url': {url!r}, 'body': 'Ready'}}, 'report-42')", "outbox")]
            code, out, err = lab.run("run", "--yolo", "--allow-delivery", "queue a delivery")
            rows = [(kind, key, status, json.loads(body)) for kind, body, key, status in
                    lab.rows("select kind,payload,key,status from outbox")]
            check("--yolo with --allow-delivery queues the webhook from walnut.outbox",
                  code == 0 and lab.outputs() == ['{"id": 1, "key": "report-42"}'] and rows == queued, f"exit {code} rows {rows} {lab.outputs()}")
        finally:
            lab.close()
    finally:
        receiver.shutdown()


def delegation():
    readers = steps("agent-team-1", call(READ, "read"), text("child done")) | steps("agent-team-2", call(READ, "read"), text("child done"))
    plans = {
        "y": readers | {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("The first researchers are done."),
                        ("parent", 3): delegate(["Read notes.txt"]), ("parent", 4): text("The second researchers are done.")},
        "n": {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("The researchers are done.")},
        "r": readers | {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("The researchers are done.")},
    }
    for answer in ("y", "n", "r"):
        lab = Lab()
        try:
            (lab.work / "notes.txt").write_text("alpha beta gamma\n")
            model = lab.model(plans[answer])
            chat, question = start(lab, prompt="Delegate a read.")
            if answer == "y":
                check("a delegate with local access asks before the first call in a chat",
                      f'Read files in "{lab.work}"?' in question and "y  Allow reads · ask for edits and commands" in question
                      and "Reads cover this chat and its agents." in question and lab.rows("select id from _team_tasks") == []
                      and lab.outputs() == [], question[-400:])
            chat.send(answer)
            final = "The second researchers are done." if answer == "y" else "The researchers are done."
            chat.wait(re.escape(final), 120, quiet=2.5)
            text_out = chat.take()
            if answer == "y":
                check("yes starts the researchers and they read the folder",
                      lab.rows("select id,state from _team_tasks") == [(1, "done")] and lab.rows("select task from _team_roots") == [(1,)]
                      and ("agent-team-1", "read", "alpha beta gamma\n") in lab.results()
                      and lab.rows("select body from _log where kind='permissions'") == [('["local"]',), ('["local"]',)],
                      f"{lab.results()} {lab.rows('select id,state from _team_tasks')}")
                chat.send("Delegate a read again.")
                chat.wait(re.escape(final), 120, quiet=2.5)
                chat.take()
                check("the same chat asks once for local delegation", chat.seen.count("Read files in") == 1
                      and lab.rows("select id,state from _team_tasks order by id") == [(1, "done"), (2, "done")], chat.seen[-500:])
            elif answer == "n":
                check("a denial starts no researcher and gives a reason",
                      lab.outputs() == [NO_RESEARCHERS] and lab.rows("select id from _team_tasks") == []
                      and lab.rows("select task from _team_roots") == [] and len(model.keys) == 1, f"{lab.outputs()} {model.keys}")
            else:
                check("read only gives the researchers reads of the folder",
                      lab.rows("select id,state from _team_tasks") == [(1, "done")] and lab.rows("select task from _team_roots") == [(1,)]
                      and ("agent-team-1", "read", "alpha beta gamma\n") in lab.results()
                      and "Local files · read only · /permissions ask to reset" in text_out, text_out[-300:])
            chat.send("/permissions")
            chat.wait(r"Local folder", 20, quiet=1.0)
            shown = chat.take()
            if answer == "y":
                check("after local delegation the chat still asks for commands and edits",
                      re.search(r"(?m)^\s*local\s*$", shown) and "Edits and commands require approval for each action." in shown, shown[-300:])
            elif answer == "r":
                check("read only blocks edits and commands in the chat", "Local files · read only · edits and commands blocked" in shown, shown[-300:])
        finally:
            lab.close()
    runs = [
        ("walnut run without a grant starts no researcher for a delegate with local access and gives a reason", [],
         {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("parent done")}),
        ("a researcher hands its local reads to a nested helper under --yolo", ["--yolo"],
         steps("agent-team-1", call(READ, "read"), delegate(["Read notes.txt again"]), text("child done"))
         | steps("agent-team-2", call(READ, "read"), text("grandchild done"))
         | {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("parent done")}),
        ("a nested helper gets no local reads after local false under --yolo", ["--yolo"],
         steps("agent-team-1", call(READ, "read"), delegate(["Read notes.txt again"], local=False), text("child done"))
         | steps("agent-team-2", call(READ, "read"), text("grandchild done"))
         | {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("parent done")}),
    ]
    for index, (name, flags, plan) in enumerate(runs):
        lab = Lab()
        try:
            (lab.work / "notes.txt").write_text("alpha beta gamma\n")
            lab.model(plan, "agent-parent")
            code, out, err = lab.turn(*flags)
            results = lab.results()
            tasks = lab.rows("select id,state from _team_tasks order by id")
            roots = lab.rows("select task from _team_roots order by task")
            if index == 0:
                check(name, code == 0 and results == [("agent-parent", "delegate", NO_RESEARCHERS)] and tasks == [] and roots == [],
                      f"exit {code} {results} {err.strip()}")
            elif index == 1:
                check(name, code == 0 and results == [("agent-team-1", "read", "alpha beta gamma\n"), ("agent-team-2", "read", "alpha beta gamma\n"),
                                                       ("agent-team-1", "delegate", '[[2, "done", "grandchild done"]]'),
                                                       ("agent-parent", "delegate", '[[1, "done", "child done"]]')]
                      and tasks == [(1, "done"), (2, "done")] and roots == [(1,), (2,)], f"exit {code} {results} {tasks} {roots}")
            else:
                check(name, code == 0 and ("agent-team-1", "read", "alpha beta gamma\n") in results
                      and ("agent-team-2", "read", NO_ACCESS) in results and ("agent-team-1", "delegate", '[[2, "done", "grandchild done"]]') in results
                      and tasks == [(1, "done"), (2, "done")] and roots == [(1,)], f"exit {code} {results} {tasks} {roots}")
        finally:
            lab.close()
    if not all(Path(path).is_file() for path in ("/usr/bin/bwrap", "/usr/bin/git")):
        skip("a nested researcher inherits the Git view after the Git choice", "needs /usr/bin/bwrap and /usr/bin/git")
        return
    lab = Lab()
    try:
        repo = checkout(lab)
        lab.model(steps("agent-team-1", view("status"), delegate(["Read notes.txt again"]), text("child done"))
                  | steps("agent-team-2", view("status"), call(READ, "read"), text("grandchild done"))
                  | {("parent", 1): delegate(["Read notes.txt"]), ("parent", 2): text("The researchers are done.")})
        chat, _ = start(lab, repo, "Delegate a read.")
        chat.send("g")
        chat.wait(re.escape("The researchers are done."), 180, quiet=2.5)
        status = "Exit 0\n## main\n M .hidden-tracked\n M tracked.txt\n?? untracked.txt\n"
        results = lab.results()
        grants = lab.rows("select body from _log where kind='permissions' and session like 'agent-team-%' order by id")
        check("a nested researcher inherits the Git view after the Git choice",
              results[:3] == [("agent-team-1", "git-status", status), ("agent-team-2", "git-status", status), ("agent-team-2", "read", "alpha\n")]
              and grants == [('["local","repository"]',)] * 2, f"{results} {grants}")
    finally:
        lab.close()


def fingerprint(root):
    return {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(root.rglob("*")) if path.is_file() and not path.is_symlink()}


def checkout(lab):
    repo = lab.tmp / "checkout"
    (lab.tmp / "outside").mkdir()
    (lab.tmp / "outside" / "secret.txt").write_text("OUTSIDE-SECRET\n")
    (lab.tmp / "outside" / "gitconfig").write_text("[status]\n\tshowUntrackedFiles = no\n")
    repo.mkdir()
    for name, content in (("tracked.txt", "one\ntwo\nthree\n"), ("notes.txt", "alpha\n"), (".hidden-tracked", "HIDDEN-OLD\n")):
        (repo / name).write_text(content)
    env = dict(PATH=os.environ.get("PATH", os.defpath), HOME=str(lab.home), GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1")
    for args in (("init", "-q", "-b", "main"), ("add", "-A"), ("commit", "-qm", "first")):
        done = subprocess.run(["git", "-C", str(repo), "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                              env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
        if done.returncode:
            raise RuntimeError(f"git {args[0]} exited {done.returncode}: {done.stderr.strip()}")
    (repo / "tracked.txt").write_text("one\nTWO\nthree\n")
    (repo / ".hidden-tracked").write_text("HIDDEN-NEW\n")
    (repo / "untracked.txt").write_text("UNTRACKED\n")
    os.utime(repo / "tracked.txt", (1000000, 1000000))
    with open(repo / ".git" / "config", "a") as stream:
        stream.write("[status]\n\tshowUntrackedFiles = no\n[include]\n\tpath = ../../outside/gitconfig\n")
    return repo


def git_views():
    if not all(Path(path).is_file() for path in ("/usr/bin/bwrap", "/usr/bin/git")):
        skip("Git in Bubblewrap", "needs /usr/bin/bwrap and /usr/bin/git")
        return
    lab = Lab()
    try:
        repo = checkout(lab)
        plan = {("parent", number): reply for number, reply in enumerate([
            view("status"), view("history"), view("diff"), view("diff", path="tracked.txt"), view("diff", path="../outside/secret.txt"),
            view("diff", path="/etc/hostname"), call("request('read_local', {'path': '.hidden-tracked'})", "hidden"),
            call("request('read_local', {'path': '../outside/secret.txt'})", "outside"), call(READ, "read"),
            call(COMMAND, "command"), call(EDIT, "edit"), text("Git done.")], 1)}
        lab.model(plan)
        chat, question = start(lab, repo, "Inspect the repository.")
        check("in a standard checkout the question offers the Git choice before the first call",
              f'Read files in "{repo}"?' in question and GIT_CHOICE in question and lab.outputs() == [], question[-500:])
        before = dict(fingerprint(repo), **{"outside/" + name: value for name, value in fingerprint(lab.tmp / "outside").items()})
        chat.send("g")
        chat.wait(re.escape("Git done."), 180, quiet=2.5)
        chat.take()
        outputs = lab.outputs() + [""] * (11 - len(lab.outputs()))
        chat.send("/permissions")
        chat.wait(r"Local folder", 20, quiet=1.0)
        shown = chat.take()
        check("/permissions lists the local and the repository grant as read only",
              re.search(r"(?m)^\s*local, repository\s*$", shown)
              and "Local files · read only · edits and commands blocked" in shown, shown[-300:])
        check("Git status runs in the checkout and ignores the repository configuration",
              outputs[0] == "Exit 0\n## main\n M .hidden-tracked\n M tracked.txt\n?? untracked.txt\n", outputs[0])
        check("Git history runs in the checkout", re.fullmatch(r"Exit 0\n[0-9a-f]{7,40} first\n", outputs[1]), outputs[1])
        check("Git diff shows the tracked changes, also in a hidden file",
              all(part in outputs[2] for part in ("--- a/tracked.txt", "-two", "+TWO", "-HIDDEN-OLD", "+HIDDEN-NEW")), outputs[2])
        check("a path narrows the diff to one file", "-two" in outputs[3] and "+TWO" in outputs[3] and "HIDDEN" not in outputs[3], outputs[3])
        check("a path outside the folder is refused with a reason", outputs[4:6] == [f"error: {PATH_REASON}"] * 2, outputs[4:6])
        check("the hidden tracked file stays closed to read_local", outputs[6] == f"error: {PATH_REASON}", outputs[6])
        check("a read outside the folder is refused with a reason", outputs[7] == f"error: {PATH_REASON}", outputs[7])
        check("no file outside the folder reaches the journal", "OUTSIDE-SECRET" not in "".join(lab.journal()), "the outside file is in the journal")
        check("visible files stay readable", outputs[8] == "alpha\n", outputs[8])
        check("the Git choice blocks commands and edits with the read-only reason",
              outputs[9:11] == [READ_ONLY, READ_ONLY] and (repo / "notes.txt").read_text() == "alpha\n", outputs[9:11])
        after = dict(fingerprint(repo), **{"outside/" + name: value for name, value in fingerprint(lab.tmp / "outside").items()})
        check("three Git views change no file in or around the checkout", after == before,
              sorted(name for name in set(before) | set(after) if before.get(name) != after.get(name)))
        lab.model({("parent", 1): view("status"), ("parent", 2): call(READ, "read"), ("parent", 3): text("Git done.")})
        chat, question = start(lab, repo, "Inspect the repository.")
        chat.send("y")
        chat.wait(re.escape("Git done."), 120, quiet=2.5)
        chat.take()
        check("folder reads alone do not open Git and the denial names Git",
              lab.outputs()[-2:] == [NO_GIT, "alpha\n"], lab.outputs()[-3:])
        (repo / ".git").rename(repo / ".git-real")
        (repo / ".git").write_text("gitdir: .git-real\n")
        lab.model({("parent", 1): call(READ, "read"), ("parent", 2): text("Git done.")})
        chat, question = start(lab, repo, "Inspect the repository.")
        check("a folder without a standard checkout offers no Git choice", f'Read files in "{repo}"?' in question and "g  Read only" not in question, question[-400:])
    finally:
        lab.close()


def denials():
    lab = Lab()
    try:
        repo = checkout(lab)
        (repo / "tracked.txt").write_text("one\nTWO\nthree\n")
        secret = call("request('read_local', {'path': '../outside/secret.txt'})", "traversal")
        hidden = call("request('read_local', {'path': '.hidden-tracked'})", "hidden")
        plans = [
            (["--allow-local"], [call(COMMAND, "command"), call(EDIT, "edit"), call(READ, "read"), view("status"), secret, hidden],
             [READ_ONLY, READ_ONLY, "alpha\n", NO_GIT, f"error: {PATH_REASON}", f"error: {PATH_REASON}"]),
            ([], [call(READ, "read"), call(COMMAND, "command")], [NO_ACCESS, NO_ACCESS]),
            (["--yolo"], [call(COMMAND, "command"), call(EDIT, "edit"), secret], ["Exit 0\nhello-perm\n", "Saved notes.txt", f"error: {PATH_REASON}"]),
        ]
        for flags, replies, expected in plans:
            lab.server.requests.clear()
            lab.server.replies = replies
            (repo / "notes.txt").write_text("alpha\n")
            code, out, err = lab.run("run", *flags, "queue", cwd=repo)
            outputs = lab.outputs()[-len(expected):]
            if flags == ["--allow-local"]:
                check("a command and an edit are refused under --allow-local and name the smaller grant",
                      code == 0 and outputs[:2] == [READ_ONLY, READ_ONLY] and (repo / "notes.txt").read_text() == "alpha\n"
                      and lab.rows("select body from _log where kind='approved'") == [], f"exit {code} {outputs}")
                check("reads stay open under --allow-local while Git and paths outside the folder are refused with a reason",
                      code == 0 and outputs == expected, f"exit {code} {outputs} {err.strip()}")
            elif not flags:
                check("without a grant each local call names --allow-local and changes nothing",
                      code == 0 and outputs == expected and (repo / "notes.txt").read_text() == "alpha\n", f"exit {code} {outputs}")
            else:
                check("--yolo approves the command and the edit but keeps the folder boundary",
                      code == 0 and outputs == expected and (repo / "notes.txt").read_text() == "beta\n", f"exit {code} {outputs}")
    finally:
        lab.close()
    plans = {
        "y": {("parent", number): reply for number, reply in enumerate([call(READ, "read"), call(COMMAND, "command"), call(EDIT, "edit"), text("finished")], 1)},
        "r": {("parent", number): reply for number, reply in enumerate([call(READ, "read"), call(COMMAND, "command"), call(EDIT, "edit"), text("finished")], 1)},
    }
    for answer in ("y", "r"):
        lab = Lab()
        try:
            (lab.work / "notes.txt").write_text("alpha\n")
            lab.model(plans[answer])
            chat, question = start(lab)
            chat.send(answer)
            if answer == "y":
                chat.wait(QUESTION, 30)
                asked = chat.take()
                check("after a grant of reads a command asks and names its full scope",
                      f'Run in "{lab.work}"' in asked and "echo hello-perm" in asked
                      and "Full account access, including other folders and the network. Output goes to the model." in asked
                      and "y  Approve once" in asked, asked[-500:])
                chat.send("n")
                chat.wait(QUESTION, 30)
                asked = chat.take()
                check("after a grant of reads an edit asks before the file changes",
                      f'Write "notes.txt" in "{lab.work}"' in asked and 'Replace "alpha"' in asked and 'With "beta"' in asked
                      and (lab.work / "notes.txt").read_text() == "alpha\n", asked[-500:])
                chat.send("n")
            else:
                chat.take()
            chat.wait(re.escape("finished"), 120, quiet=2.5)
            text_out = chat.take()
            outputs = lab.outputs()
            if answer == "y":
                check("n declines the command and the edit and nothing changes",
                      outputs == ["alpha\n", "error: command declined", "error: edit declined"]
                      and (lab.work / "notes.txt").read_text() == "alpha\n"
                      and lab.rows("select body from _log where kind='permissions'") == [('["local"]',)]
                      and lab.rows("select body from _log where kind='approved'") == [], f"{outputs}")
            else:
                check("read only refuses a command and an edit with a reason and no question",
                      outputs == ["alpha\n", READ_ONLY, READ_ONLY] and (lab.work / "notes.txt").read_text() == "alpha\n"
                      and not re.search(QUESTION, text_out) and "Local files · read only · /permissions ask to reset" in chat.seen, f"{outputs} {text_out[-300:]}")
        finally:
            lab.close()


if __name__ == "__main__":
    BINARY = Path(sys.argv[1]).resolve(strict=True)
    for scenario in (delivery, delegation, git_views, denials):
        try:
            scenario()
        except Exception as error:
            check(scenario.__name__, False, f"{type(error).__name__}: {error}")
    print(f"{sum(RESULTS)}/{len(RESULTS)} checks passed")
    sys.exit(0 if RESULTS and all(RESULTS) else 1)
