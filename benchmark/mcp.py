import argparse
import fcntl
import json
import os
import pty
import re
import select
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve

STUB = """import json, os, sys, time

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "calls.log")


def tool(name, description, read, props=None):
    item = {"name": name, "description": description, "inputSchema": {"type": "object", "properties": props or {}}}
    if read:
        item["annotations"] = {"readOnlyHint": True}
    return item


def call(name, args):
    if name == "write_note":
        time.sleep(float(args.get("delay", 0)))
        return {"content": [{"type": "text", "text": "noted " + args.get("text", "")}]}
    if name == "slow":
        time.sleep(float(args.get("seconds", 6)))
        return {"content": [{"type": "text", "text": "saved after the wait"}]}
    if name == "lookup":
        time.sleep(float(args.get("delay", 0)))
        key = str(args.get("key", ""))
        return {"content": [{"type": "text", "text": "value-" + key}], "structuredContent": {"key": key}}
    if name == "add":
        total = int(args.get("a", 0)) + int(args.get("b", 0))
        return {"content": [{"type": "text", "text": str(total)}], "isError": False, "structuredContent": {"result": total}}
    return {"content": [{"type": "text", "text": "no such record: " + str(args.get("key", ""))}], "isError": True}


TOOLS = [
    tool("write_note", "Save a note after an optional delay.", False,
         {"text": {"type": "string"}, "delay": {"type": "number"}}),
    tool("slow", "Wait some seconds, then save a note.", False, {"seconds": {"type": "number"}}),
    tool("lookup", "Look up a key after an optional delay.", True, {"key": {"type": "string"}, "delay": {"type": "number"}}),
    tool("add", "Add two numbers.", True, {"a": {"type": "integer"}, "b": {"type": "integer"}}),
    tool("fail", "Fail to find a key.", True, {"key": {"type": "string"}}),
]

for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if not isinstance(message, dict) or "id" not in message:
        continue
    method = message.get("method")
    if method == "tools/call":
        name, arguments = message["params"]["name"], message["params"].get("arguments") or {}
        with open(LOG, "a") as handle:
            entry = dict(at=time.time(), kind="call", pid=os.getpid(), name=name, arguments=arguments)
            handle.write(json.dumps(entry) + "\\n")
        result = call(name, arguments)
    elif method == "tools/list":
        result = {"tools": TOOLS}
    elif method == "initialize":
        params = message.get("params", {})
        result = {"protocolVersion": params.get("protocolVersion"), "capabilities": {"tools": {}},
                  "serverInfo": {"name": "stub", "version": "1"}}
    else:
        result = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\\n")
    sys.stdout.flush()
"""

REFUSAL = "error: interrupted during an MCP call, verify the outcome before calling the tool again"
DETACHED = "error: MCP server stub is not attached to the parent chat"
UNANSWERED = "error: MCP server stub needs the user's permission for agents. Report this to the parent agent"
DENIED = "error: the user denied this agent access to MCP server stub. Do not retry"
DECLINED = "error: MCP call declined. Do not retry"
STOPPED = "interrupted · use walnut run --session stop --resume"
ANSWER = {"content": [{"text": "5", "type": "text"}], "isError": False, "structuredContent": {"result": 5}}
PICK = r"Choose 1-3 > "
APPROVE = r"Type yes to approve this action > "
FINAL = {"text": "after the call"}
NEWEST = "SELECT session FROM _log WHERE session LIKE 'agent-team-%' AND kind='model' ORDER BY id DESC LIMIT 1"


class Failure(Exception):
    pass


class Report:
    def __init__(self):
        self.ok = self.total = 0

    def check(self, name, passed, detail=""):
        self.total += 1
        self.ok += bool(passed)
        print(f"{'PASS' if passed else 'FAIL'} {name}" + (f" :: {detail}" if detail and not passed else ""), flush=True)

    def skip(self, name, why):
        print(f"SKIP {name} :: {why}", flush=True)

    def done(self):
        print(f"{self.ok}/{self.total} checks passed")
        return self.ok == self.total


def runtime():
    for path in (os.environ.get("WALNUT_CPYTHON_WASM"), Path.home() / ".cache" / "walnut" / "cpython-wasi"):
        if path and (Path(path) / "python.wasm").is_file() and (Path(path) / "lib").is_dir():
            return Path(path)
    return None


def same(report, name, actual, want):
    report.check(name, actual == want, f"got {str(actual)[:300]}, want {str(want)[:300]}")


def call(cid, tool, arguments):
    code = f"request('mcp_call', {{'server': 'stub', 'tool': {tool!r}, 'arguments': {arguments!r}}})"
    return {"exec": {"language": "python", "code": code}, "id": cid}


def python(cid, code):
    return {"exec": {"language": "python", "code": code}, "id": cid}


def turns(*replies):
    state = {"n": 0}

    def hook(request):
        if not request.get("prompt_cache_key", "").startswith("agent-"):
            return None
        n, state["n"] = state["n"], state["n"] + 1
        return replies[n] if n < len(replies) else FINAL

    return hook


def team():
    task = python("d1", "request('delegate', {'tasks': ['use the tool']})")
    state, seen = {"root": None, "parent": 0, "child": 1, "task": task}, {}

    def hook(request):
        key = request.get("prompt_cache_key", "")
        if key == state["root"]:
            n, state["parent"] = state["parent"], state["parent"] + 1
            return state["task"] if n == 0 else {"text": "parent done"}
        if key.startswith("agent-team-"):
            n, seen[key] = seen.get(key, 0), seen.get(key, 0) + 1
            return call(f"c{n}", "write_note", {"text": "child"}) if n < state["child"] else {"text": "child done"}
        return None

    return state, hook


class Chat:
    def __init__(self, binary, env, cwd):
        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
        self.proc = subprocess.Popen([binary], env=dict(env, TERM="xterm-256color", COLUMNS="120", LINES="40"), cwd=cwd,
                                     stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        self.text = ""

    @staticmethod
    def clean(data):
        data = re.sub(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)", "", data)
        data = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", data)
        return re.sub(r"\x1b[()][0-9A-B]|\x1b[=>]|\r", "", data)

    def feed(self):
        try:
            data = os.read(self.master, 65536)
        except OSError:
            return False
        self.text += self.clean(data.decode("utf-8", "replace"))
        return bool(data)

    def read(self, pattern, timeout=30):
        start = time.time()
        while time.time() - start < timeout:
            if select.select([self.master], [], [], 0.05)[0] and not self.feed():
                break
            elif re.search(pattern, self.text):
                return True
        return False

    def drain(self, quiet=0.6):
        last = time.time()
        while time.time() - last < quiet:
            if select.select([self.master], [], [], 0.05)[0] and self.feed():
                last = time.time()

    def take(self):
        shown, self.text = self.text, ""
        return re.sub(r"\s+", " ", shown)

    def send(self, line):
        for char in line:
            os.write(self.master, char.encode())
            time.sleep(0.01)
        time.sleep(0.2)
        os.write(self.master, b"\r")

    def close(self):
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
        os.close(self.master)


class Lab:
    def __init__(self, binary, folder, provider, cpython):
        self.binary, self.cpython = binary, cpython
        self.home, self.work, self.db = folder / "home", folder / "work", folder / "state.db"
        self.home.mkdir(parents=True)
        self.work.mkdir()
        self.stub = self.home / "stub.py"
        self.stub.write_text(STUB)
        env = dict(os.environ, HOME=str(self.home), WALNUT_DB=str(self.db), WALNUT_NO_STATUS="1", **provider.env)
        env.pop("WALNUT_CPYTHON_WASM", None)
        env.update(WALNUT_CPYTHON_DAEMON="0", WALNUT_CPYTHON_SOCK=str(folder / "python.sock"))
        if cpython:
            env["WALNUT_CPYTHON_WASM"] = str(cpython)
        self.env, self.live = env, {key: value for key, value in env.items() if key != "WALNUT_NO_STATUS"}

    def start(self, workers=False):
        self.run("sql", "select 1", status=0)
        for key, value in (("route", "0"), ("luna_review", "0")) + (("team_workers", "1"),) * workers:
            self.run("config", key, value, status=0)
        self.run("mcp", "add", "stub", "--", sys.executable, str(self.stub), status=0)
        self.run("mcp", "policy", "stub", "allow", status=0)
        self.run("mcp", "auto", "stub", "on", status=0)

    def run(self, *args, status=None):
        done = subprocess.run([self.binary, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=90)
        if status is not None and done.returncode != status:
            raise Failure(f"walnut {' '.join(args[:4])} exited {done.returncode}: "
                          f"{(done.stderr or done.stdout).strip()[:200]}")
        return done

    def spawn(self, *args):
        return subprocess.Popen([self.binary, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def chat(self):
        return Chat(self.binary, self.live, self.work)

    def rows(self, sql, params=()):
        con = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        try:
            return con.execute(sql, params).fetchall()
        finally:
            con.close()

    def edit(self, sql, params=()):
        con = sqlite3.connect(self.db)
        try:
            con.execute(sql, params)
            con.commit()
        finally:
            con.close()

    def outputs(self, session):
        query = "SELECT body->>'output' FROM _log WHERE session=? AND kind='result' ORDER BY id"
        return [row[0] for row in self.rows(query, [session])]

    def ends(self, session):
        return self.rows("SELECT count(*) FROM _log WHERE session=? AND kind='end'", [session])[0][0]

    def grants(self):
        return self.rows("SELECT session,server,agent,allowed FROM _mcp_delegates ORDER BY rowid")

    def marks(self, session):
        query = "SELECT kind,at FROM _log WHERE session=? AND kind IN ('approved','result') ORDER BY id"
        return self.rows(query, [session])

    def log(self):
        path = self.home / "calls.log"
        return [json.loads(line) for line in (path.read_text().splitlines() if path.exists() else []) if line.endswith("}")]

    def calls(self):
        return [item["name"] for item in self.log() if item["kind"] == "call"]

    def await_call(self, name):
        limit = time.time() + 20
        while time.time() < limit and name not in self.calls():
            time.sleep(0.02)
        if name not in self.calls():
            raise Failure(f"the server did not receive a {name} call")

    def stop_servers(self):
        for item in self.log():
            try:
                if str(self.stub).encode() in Path(f"/proc/{item['pid']}/cmdline").read_bytes():
                    os.kill(item["pid"], signal.SIGKILL)
            except OSError:
                continue


def crash(lab, name):
    proc = lab.spawn("run", "--session", "crash", "use the tool")
    try:
        lab.await_call(name)
        time.sleep(0.3)
    finally:
        proc.kill()
        proc.communicate(timeout=20)


def replay(report, lab, provider):
    provider.hook = turns(call("call1", "write_note", {"text": "first", "delay": 3}))
    crash(lab, "write_note")
    left = [kind for kind, _ in lab.marks("agent-crash")]
    same(report, "ordered replay: a crash leaves the marker and no result", left, ["approved"])
    lab.run("run", "--session", "crash", "--resume", status=0)
    marks, sent = lab.marks("agent-crash"), [item["at"] for item in lab.log() if item["kind"] == "call"]
    order = [marks[0][0], "call", marks[-1][0]] if len(marks) == 2 else marks
    same(report, "ordered replay: the journal shows approved, the call and the result in order",
         order, ["approved", "call", "result"])
    same(report, "ordered replay: the marker commits before the server receives the call",
         len(sent) == 1 and marks[0][1] <= sent[0] <= marks[-1][1], True)
    same(report, "ordered replay: the call runs once in total", lab.calls(), ["write_note"])
    same(report, "ordered replay: the resume refuses the call and ends the turn once",
         [lab.outputs("agent-crash"), lab.ends("agent-crash")], [[REFUSAL], 1])
    provider.hook = turns(call("call1", "lookup", {"key": "k", "delay": 2}))
    crash(lab, "lookup")
    lab.run("run", "--session", "crash", "--resume", status=0)
    same(report, "ordered replay: a read-only tool runs again after a crash", lab.calls(), ["write_note", "lookup", "lookup"])
    same(report, "ordered replay: the second run of a read-only tool gives its result",
         json.loads(lab.outputs("agent-crash")[-1]), {"key": "k"})


def interrupt(report, lab, provider):
    provider.hook = turns(call("call1", "slow", {"seconds": 8}))
    proc = lab.spawn("run", "--session", "stop", "use the tool")
    try:
        lab.await_call("slow")
        proc.send_signal(signal.SIGINT)
        out, _ = proc.communicate(timeout=30)
    finally:
        proc.kill()
        proc.communicate(timeout=20)
    reply, ends = (json.loads(out) if out.strip() else {}), lab.ends("agent-stop")
    report.check("interrupted call: walnut run exits with 130 and keeps the turn open",
                 proc.returncode == 130 and reply.get("error") == STOPPED and ends == 0,
                 f"exit {proc.returncode}, status {reply.get('status')!r}, error {reply.get('error')!r}, {ends} end rows")
    resumed = lab.run("run", "--session", "stop", "--resume")
    same(report, "interrupted call: the server receives one call", lab.calls().count("slow"), 1)
    report.check("interrupted call: --resume completes the turn with one end row",
                 resumed.returncode == 0 and lab.ends("agent-stop") == 1,
                 f"--resume exited {resumed.returncode}: {(resumed.stderr or resumed.stdout).strip()[:120]}; "
                 f"{lab.ends('agent-stop')} end rows")


def results(report, lab, provider):
    provider.hook = turns(call("c1", "fail", {"key": "k1"}), call("c2", "add", {"a": 2, "b": 3}),
                          call("c3", "slow", {"seconds": 0}))
    lab.run("run", "--session", "results", "use the tools", status=0)
    out = lab.outputs("agent-results")
    same(report, "error result: a final request gives the model the error text", out[0], "error: no such record: k1")
    same(report, "tool result: a final request gives the model the structured result", out[1], '{"result":5}')
    same(report, "tool result: a final request gives the model the text", out[2], "saved after the wait")
    if not lab.cpython:
        report.skip("mcp() in Python", "the CPython runtime is not installed")
        return
    provider.hook = turns(python("p1", "mcp('stub', 'fail', {'key': 'k1'})"),
                          python("p2", "a = mcp('stub', 'fail', {'key': 'k1'})\n[a['isError'], a['content'][0]['text']]"),
                          python("p3", "mcp('stub', 'add', {'a': 2, 'b': 3})"))
    lab.run("run", "--session", "python", "use the tools", status=0)
    out = lab.outputs("agent-python")
    same(report, "error result: mcp() gives the model the answer with isError", json.loads(out[0]),
         {"content": [{"type": "text", "text": "no such record: k1"}], "isError": True})
    same(report, "error result: mcp() returns the answer as data", json.loads(out[1]), [True, "no such record: k1"])
    same(report, "tool result: mcp() returns the full answer of the server", json.loads(out[2]), ANSWER)


def delegates(report, lab, provider):
    lab.run("config", "team_workers", "1", status=0)
    state, provider.hook = team()
    state["root"] = "agent-parent"

    def turn(label, *flags):
        state["parent"], before = 0, len(lab.calls())
        lab.run("run", "--session", "parent", *flags, "delegate " + label, status=0)
        child = lab.rows(NEWEST)[0][0]
        return lab.outputs(child), len(lab.calls()) - before

    out, ran = turn("alone", "--yolo")
    same(report, "grants without a person: --yolo does not answer the agent's question", [out, ran], [[UNANSWERED], 0])
    lab.edit("INSERT INTO _mcp_delegates(session,server,agent,allowed) VALUES('agent-parent','stub','*',1)")
    out, ran = turn("granted")
    same(report, "grants without a person: a saved grant lets the agent call", [out, ran], [["noted child"], 1])
    off = lab.run("mcp", "auto", "stub", "off", status=0)
    out, ran = turn("revoked")
    same(report, "grant change after detach: auto off revokes the inherited grant",
         ["revoked 1 agent grants in chats that inherited stub" in off.stdout, lab.grants()], [True, []])
    same(report, "grant change after detach: the agent is refused after auto off", [out, ran], [[DETACHED], 0])
    lab.run("mcp", "auto", "stub", "on", status=0)
    out, ran = turn("again")
    same(report, "grant change after detach: auto on restores no grant", [lab.grants(), out, ran], [[], [UNANSWERED], 0])


class Talk:
    def __init__(self, lab, chat, state):
        self.lab, self.chat, self.state, self.root, self.ended = lab, chat, state, None, 0

    def attach(self, shown):
        self.chat.take()
        self.chat.send("/mcp stub")
        if not self.chat.read(shown):
            raise Failure(f"/mcp stub did not show {shown!r}: {self.chat.take()[-300:]!r}")
        return self.chat.take()

    def settle(self, label):
        limit = time.time() + 30
        while time.time() < limit and self.lab.ends(self.root) == self.ended:
            time.sleep(0.1)
        self.chat.drain()
        shown = self.chat.take()
        if self.lab.ends(self.root) == self.ended:
            raise Failure(f"turn {label!r} did not end: {shown[-400:]!r}")
        self.ended = self.lab.ends(self.root)
        return shown

    def ask(self, label, question, answer):
        self.state["parent"], before = 0, len(self.lab.calls())
        self.chat.take()
        self.chat.send("delegate " + label)
        if not self.chat.read(question):
            raise Failure(f"no question {question!r} in turn {label!r}: {self.chat.take()[-400:]!r}")
        shown, pending = self.chat.take(), len(self.lab.calls()) - before
        self.chat.send(answer)
        return shown, pending

    def plain(self, label):
        self.state["parent"], before = 0, len(self.lab.calls())
        self.chat.take()
        self.chat.send("delegate " + label)
        return self.settle(label), len(self.lab.calls()) - before

    def refused(self, label, text):
        shown, ran = self.plain(label)
        return ["Choose" in shown, self.last()[1], ran], [False, [text], 0]

    def last(self):
        session = self.lab.rows(NEWEST)[0][0]
        return session, self.lab.outputs(session)


def chat_detach(report, talk):
    talk.attach(r"MCP · stub")
    root = talk.root = talk.state["root"] = talk.lab.rows("SELECT session FROM _mcp_chats WHERE server='stub'")[0][0]
    shown, pending = talk.ask("one", PICK, "2")
    talk.settle("one")
    report.check("agent approval: the chat asks before the first call of an agent",
                 all(part in shown for part in ("Agent walnut-1 asks to use MCP server stub: call write_note "
                                                "with {\"text\":\"child\"}.", "The result goes to the agent.",
                                                "1. Allow this agent and this call", "2. Allow all agents in this chat",
                                                "3. Deny this agent")) and pending == 0,
                 f"the server received {pending} calls before the answer; screen: {shown[-300:]!r}")
    same(report, "agent approval: allow all agents saves one grant and runs the call",
         [talk.lab.grants(), talk.last()[1]], [[(root, "stub", "*", 1)], ["noted child"]])
    shown, ran = talk.plain("two")
    same(report, "agent approval: a later agent with the grant calls without a question",
         ["Choose" in shown, talk.last()[1], ran], [False, ["noted child"], 1])
    talk.attach(r"MCP · none attached")
    same(report, "grant after detach: /mcp NAME detaches the server and revokes the grants of the chat",
         [talk.lab.rows("SELECT session,server,attached FROM _mcp_chats"), talk.lab.grants()], [[(root, "stub", 0)], []])
    same(report, "grant after detach: an agent is refused after the detach", *talk.refused("three", DETACHED))
    talk.lab.edit("INSERT INTO _mcp_delegates(session,server,agent,allowed) VALUES(?,'stub','*',1)", [root])
    same(report, "grant after detach: a leftover allow row gives no access", *talk.refused("four", DETACHED))
    talk.lab.edit("DELETE FROM _mcp_delegates")


def chat_policy(report, talk):
    root = talk.root
    talk.attach(r"MCP · stub")
    talk.ask("five", PICK, "3")
    talk.settle("five")
    agent, out = talk.last()
    same(report, "agent approval: a re-attach asks again and deny saves a denial",
         [talk.lab.grants(), out], [[(root, "stub", agent, 0)], [DENIED]])
    talk.lab.run("mcp", "policy", "stub", "ask", status=0)
    talk.state["child"], before = 3, len(talk.lab.calls())
    talk.ask("six", PICK, "1")
    if not talk.chat.read(APPROVE):
        raise Failure(f"no approval for the second call: {talk.chat.take()[-400:]!r}")
    middle, first = talk.chat.take(), len(talk.lab.calls()) - before
    talk.chat.send("no")
    if not talk.chat.read(APPROVE):
        raise Failure(f"no approval for the third call: {talk.chat.take()[-400:]!r}")
    talk.chat.take()
    talk.chat.send("yes")
    talk.settle("six")
    agent, out = talk.last()
    same(report, "agent approval: the question names the agent as the reader and the answer counts for that call only",
         ["An agent asks to use MCP server stub: call write_note" in middle, "The result goes to the agent." in middle, first,
          (root, "stub", agent, 1) in talk.lab.grants()],
         [True, True, 1, True])
    same(report, "agent approval: later calls follow the policy of the server", out, ["noted child", DECLINED, "noted child"])
    talk.attach(r"MCP · none attached")
    same(report, "grant after detach: the detach keeps the denials", talk.lab.grants(),
         [row for row in talk.lab.grants() if row[3] == 0])


def chat_interrupt(report, talk):
    lab, state = talk.lab, talk.state
    lab.run("mcp", "policy", "stub", "allow", status=0)
    talk.attach(r"MCP · stub")
    state["task"], state["parent"] = call("s1", "slow", {"seconds": 8}), 0
    calls, ended = lab.calls().count("slow"), talk.ended
    talk.chat.take()
    talk.chat.send("use the slow tool")
    lab.await_call("slow")
    time.sleep(0.3)
    os.kill(talk.chat.proc.pid, signal.SIGINT)
    stopped = talk.chat.read(r"Interrupted")
    shown = talk.chat.take()
    report.check("interrupted call in a chat: Ctrl+C stops the turn", stopped and lab.ends(talk.root) == ended,
                 f"{'Interrupted' if stopped else 'no notice'} on the screen and {lab.ends(talk.root) - ended} end rows; "
                 f"screen: {shown[-300:]!r}")
    talk.chat.send("/resume")
    talk.settle("resume")
    same(report, "interrupted call in a chat: /resume ends the turn once with one call",
         [lab.ends(talk.root) - ended, lab.calls().count("slow") - calls], [1, 1])


def chat_scenario(report, lab, provider):
    lab.start(workers=True)
    lab.run("mcp", "auto", "stub", "off", status=0)
    state, provider.hook = team()
    chat = lab.chat()
    try:
        if not chat.read("›"):
            raise Failure(f"no prompt in the banner: {chat.take()[-300:]!r}")
        talk = Talk(lab, chat, state)
        for part in (chat_detach, chat_policy, chat_interrupt):
            part(report, talk)
        chat.send("/exit")
    finally:
        chat.close()


def main():
    parser = argparse.ArgumentParser(description="Check MCP ordered replay, error results, interrupts and agent grants.")
    parser.add_argument("binary")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    report = Report()
    with tempfile.TemporaryDirectory(prefix="walnut-mcp-") as tmp, serve() as provider:
        root = Path(tmp)
        labs = [Lab(binary, root / "run", provider, runtime()), Lab(binary, root / "chat", provider, None)]
        labs[0].start()
        for name, part, lab in (("replay", replay, labs[0]), ("interrupt", interrupt, labs[0]), ("results", results, labs[0]),
                                ("delegates", delegates, labs[0]), ("chat", chat_scenario, labs[1])):
            try:
                part(report, lab, provider)
            except (Failure, OSError, ValueError, IndexError, KeyError, sqlite3.Error, subprocess.TimeoutExpired) as error:
                report.check(f"{name}: the scenario ran to the end", False, f"{type(error).__name__}: {error}"[:400])
        for lab in labs:
            lab.stop_servers()
    sys.exit(0 if report.done() else 1)


if __name__ == "__main__":
    main()
