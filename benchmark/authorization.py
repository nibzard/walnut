import argparse
import base64
import hashlib
import http.client
import http.server
import json
import os
import re
import secrets
import select
import shlex
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import termios
import threading
import time
import tty
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from mcp import Chat, Failure, Lab, Report, runtime, same, serve

NAME = "provider"
USER = "dedicated-user"
WHOAMI = {"name": "whoami", "description": "Name the signed-in user.", "inputSchema": {"type": "object", "properties": {}},
          "annotations": {"readOnlyHint": True}}
DELEGATE = ("Delegate one task to an agent. The agent calls the MCP tool {tool} of the server provider with the arguments "
            "{arguments}, then reports the result of the call. The agent calls the tool one time. You do not call the tool.")
QUESTION = "1. Allow this agent and this call"
EXPIRED = "Walnut · MCP provider OAuth token expired; run walnut mcp auth provider"
SERVER_ERROR = '{"code":"validation_error","message":"No calendar is connected for this account"}'
REFUSED = ("run walnut mcp auth", "HTTP 401", "HTTP 403")
STOPPED = (Failure, OSError, ValueError, IndexError, KeyError, sqlite3.Error, subprocess.TimeoutExpired)


def reply(handler, status, payload, headers=()):
    data = json.dumps(payload).encode() if payload is not None else b""
    handler.send_response(status)
    for key, value in headers:
        handler.send_header(key, value)
    if data:
        handler.send_header("Content-Type", "application/json")
    handler.send_header("Content-Length", str(len(data)))
    handler.end_headers()
    if data:
        handler.wfile.write(data)


def challenge(verifier):
    return base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.server.mock.handle(self)

    def do_POST(self):
        self.server.mock.handle(self)


class Mock:
    def __init__(self):
        self.lock = threading.Lock()
        self.clients, self.codes, self.access, self.refresh, self.events = {}, {}, {}, {}, []
        self.answer = "allow"
        self.fails = False
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.mock, self.server.daemon_threads = self, True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()

    @property
    def resource(self):
        return f"http://127.0.0.1:{self.server.server_address[1]}/mcp"

    @property
    def issuer(self):
        return self.resource.rsplit("/", 1)[0]

    def event(self, kind):
        with self.lock:
            return next((event[1] for event in self.events if event[0] == kind), {})

    def last(self, kind):
        with self.lock:
            return next((event[1] for event in reversed(self.events) if event[0] == kind), {})

    def count(self, kind):
        with self.lock:
            return sum(event[0] == kind for event in self.events)

    def secrets(self):
        with self.lock:
            return list(self.access) + list(self.refresh)

    def handle(self, handler):
        url = urllib.parse.urlsplit(handler.path)
        body = handler.rfile.read(int(handler.headers.get("Content-Length", 0)))
        if url.path == "/mcp":
            return self.mcp(handler, body)
        if url.path == "/.well-known/oauth-protected-resource/mcp":
            return reply(handler, 200, {"resource": self.resource, "authorization_servers": [self.issuer],
                                        "scopes_supported": ["mcp:read"], "bearer_methods_supported": ["header"]})
        if url.path == "/.well-known/oauth-authorization-server":
            return reply(handler, 200, {"issuer": self.issuer, "authorization_endpoint": self.issuer + "/authorize",
                                        "token_endpoint": self.issuer + "/token", "registration_endpoint": self.issuer + "/register",
                                        "code_challenge_methods_supported": ["S256"],
                                        "grant_types_supported": ["authorization_code", "refresh_token"],
                                        "response_types_supported": ["code"], "token_endpoint_auth_methods_supported": ["none"],
                                        "scopes_supported": ["mcp:read"]})
        if url.path == "/register":
            return self.register(handler, body)
        if url.path == "/authorize":
            return self.authorize(handler, url)
        if url.path == "/token":
            return self.token(handler, body)
        reply(handler, 404, {"error": "not found"})

    def mcp(self, handler, body):
        token = (handler.headers.get("Authorization") or "").removeprefix("Bearer ")
        with self.lock:
            user = self.access.get(token)
            self.events.append(("request", token in self.access))
        if user is None:
            return reply(handler, 401, None, [("WWW-Authenticate", f'Bearer error="invalid_request", error_description="No access token '
                                                                   f'was provided in this request", resource_metadata="{self.issuer}'
                                                                   f'/.well-known/oauth-protected-resource/mcp"')])
        if handler.command != "POST":
            return reply(handler, 405, {"error": "no stream"})
        message = json.loads(body or b"{}")
        if "id" not in message:
            return reply(handler, 202, None)
        method = message.get("method")
        if method == "initialize":
            result = {"protocolVersion": message["params"].get("protocolVersion"), "capabilities": {"tools": {}},
                      "serverInfo": {"name": "mock", "version": "1"}}
        elif method == "tools/list":
            result = {"tools": [WHOAMI]}
        elif method == "tools/call":
            with self.lock:
                self.events.append(("call", message["params"]["name"], message["params"].get("arguments")))
                fails = self.fails
            result = ({"content": [{"type": "text", "text": SERVER_ERROR}], "isError": True} if fails
                      else {"content": [{"type": "text", "text": "user " + user}], "isError": False})
        else:
            result = {}
        reply(handler, 200, {"jsonrpc": "2.0", "id": message["id"], "result": result})

    def register(self, handler, body):
        sent = json.loads(body or b"{}")
        with self.lock:
            client = f"mock-{len(self.clients) + 1}"
            self.clients[client], last = sent, len(self.events)
            self.events.append(("register", sent))
        reply(handler, 201, {"client_id": client, "client_id_issued_at": int(time.time()), "client_secret_expires_at": 0,
                             "grant_types": sent.get("grant_types"), "response_types": sent.get("response_types"),
                             "redirect_uris": sent.get("redirect_uris")})
        return client

    def authorize(self, handler, url):
        query = {key: value[0] for key, value in urllib.parse.parse_qs(url.query).items()}
        with self.lock:
            self.events.append(("authorize", query))
            code = secrets.token_urlsafe(12)
            if query.get("client_id") in self.clients:
                self.codes[code] = dict(query, code_challenge=query.get("code_challenge"))
            state = "wrong" if self.answer == "state" else query.get("state")
        back = query.get("redirect_uri", self.issuer + "/callback") + "?"
        if self.answer == "deny":
            return reply(handler, 302, None, [("Location", back + urllib.parse.urlencode({"error": "access_denied", "state": state}))])
        reply(handler, 302, None, [("Location", back + urllib.parse.urlencode({"code": code, "state": state}))])

    def token(self, handler, body):
        form = {key: value[0] for key, value in urllib.parse.parse_qs(body.decode()).items()}
        with self.lock:
            self.events.append(("token", form))
            if form.get("grant_type") == "authorization_code":
                code = self.codes.pop(form.get("code"), None)
                known = (code is not None and form.get("client_id") == code.get("client_id")
                         and form.get("redirect_uri") == code.get("redirect_uri")
                         and challenge(form.get("code_verifier", "")) == code.get("code_challenge")
                         and form.get("resource") == self.resource)
            else:
                client = self.refresh.get(form.get("refresh_token"))
                known = (form.get("grant_type") == "refresh_token" and client is not None
                         and form.get("client_id") == client and form.get("resource") == self.resource)
            if known:
                access, refresh = f"access-{secrets.token_urlsafe(12)}", f"refresh-{secrets.token_urlsafe(12)}"
                self.access[access], self.refresh[refresh] = USER, form.get("client_id")
        reply(handler, 200 if known else 400,
              {"access_token": access, "token_type": "Bearer", "expires_in": 3600, "refresh_token": refresh} if known
              else {"error": "invalid_grant"})


class Record(Report):
    def __init__(self):
        super().__init__()
        self.lines = []

    def check(self, name, passed, detail=""):
        super().check(name, passed, detail)
        self.lines.append(f"{'PASS' if passed else 'FAIL'} {name}" + (f" :: {detail}" if detail and not passed else ""))

    def skip(self, name, why):
        super().skip(name, why)
        self.lines.append(f"SKIP {name} :: {why}")


class Private(Lab):
    def __init__(self, binary, folder, env):
        self.binary, self.home, self.work, self.db, self.env, self.live = binary, folder / "home", folder / "work", folder / "state.db", env, env


class Screen(Chat):
    def __init__(self, binary, env, cwd):
        super().__init__(binary, env, cwd)
        self.shown = b""

    def feed(self):
        try:
            data = os.read(self.master, 65536)
        except OSError:
            return False
        self.shown += data
        self.text += self.clean(data.decode("utf-8", "replace"))
        return bool(data)


def ask(lab, verb, url, show=lambda line: None, browser=None, typed=None):
    command = ["mcp", "add", NAME, "--oauth", "--url", url] if verb == "add" else ["mcp", "auth", NAME]
    person = typed is None and sys.stdin.isatty()
    proc = subprocess.Popen([lab.binary, *command], env=lab.env, cwd=lab.work,
                            stdin=sys.stdin if person else subprocess.PIPE if typed else subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    link, out, opening = None, "", False
    while link is None:
        line = proc.stdout.readline()
        if not line:
            break
        out += line
        show(line)
        if opening and line.strip():
            link = line.split()[0]
        opening = line.startswith("Open to authorize")
    if link and browser:
        browser(link)
    if link and typed:
        proc.stdin.write("".join(text + "\n" for text in typed(link)))
        proc.stdin.flush()
    try:
        for line in proc.stdout:
            out += line
            show(line)
        rest, err = proc.communicate(timeout=30)
    except BaseException:
        proc.kill()
        raise
    return proc.returncode, out + rest, err, link


def open_link(url):
    return urllib.request.urlopen(url, timeout=30).read()


def redirect(link):
    url = urllib.parse.urlsplit(link)
    con = http.client.HTTPConnection(url.hostname, url.port, timeout=30)
    try:
        con.request("GET", url.path + "?" + url.query)
        return con.getresponse().headers["Location"]
    finally:
        con.close()


def telling(line):
    print(line, end="", flush=True)


def pasted(report, lab, mock):
    mock.answer = "allow"
    rc, out, err, link = ask(lab, "auth", mock.resource, typed=lambda link: [link, redirect(link)])
    report.check("paste: an address of another page is refused, then the address of the answer page completes the sign-in",
                 [rc, len(stored(lab)), out.count("That address is not the end of this sign-in"), "Address received. You can close that tab." in out]
                 == [0, 1, 1, True], f"err={err.strip()[-200:]!r} out={out[-300:]!r}")
    report.check("paste: the output of Walnut shows no token", not any(secret in out + err for secret in mock.secrets()),
                 f"out={out[-200:]!r} err={err[-200:]!r}")
    lab.run("mcp", "logout", NAME, status=0)
    mock.answer = "deny"
    rc, out, err, link = ask(lab, "auth", mock.resource, typed=lambda link: [redirect(link)])
    same(report, "paste: a denied sign-in names the error and stores no token",
         [rc, err.strip(), lab.rows("SELECT count(*) FROM _mcp_oauth")], [1, "Walnut · OAuth authorization denied: access_denied", [(0,)]])
    def wrong_then_denied(link):
        mock.answer = "state"
        wrong = redirect(link)
        mock.answer = "deny"
        return [wrong, redirect(link)]

    rc, out, err, link = ask(lab, "auth", mock.resource, typed=wrong_then_denied)
    same(report, "paste: ignore another state and wait for the matching denial",
         [rc, out.count("That address is not the end of this sign-in"), err.strip(), stored(lab)],
         [1, 1, "Walnut · OAuth authorization denied: access_denied", []])
    mock.answer = "allow"


def stored(lab):
    return lab.rows("SELECT issuer,client_id,access_token<>'',refresh_token IS NOT NULL,expires_at>unixepoch() FROM _mcp_oauth WHERE server=?", [NAME])


def tokens(lab):
    return [row[0] for row in lab.rows("SELECT access_token FROM _mcp_oauth WHERE server=? UNION SELECT refresh_token FROM _mcp_oauth WHERE server=? AND refresh_token IS NOT NULL", [NAME, NAME])]


def allowed(output):
    return bool(output) and not any(mark in output for mark in REFUSED)


def granted(grants, root):
    rows = [row for row in grants if row[0] == root]
    named = [row[2] for row in rows if row[2] not in (None, "*") and row[3] == 1]
    if len(rows) == 1 and named:
        return named[0], ""
    if any(row[2] in (None, "*") for row in rows):
        return None, "The answer at the question was 2, a grant for all agents in this chat."
    if any(row[3] == 0 for row in rows):
        return None, "The answer at the question was 3, a denial."
    return None, f"The chat holds {len(rows)} grants for a call of an agent. The check needs one call of one agent."


def calls_with_token(report, lab, mock, tool, arguments, label):
    done = lab.run("mcp", "call", NAME, tool, arguments)
    report.check(f"{label}: walnut mcp call reaches the server with the token", done.returncode == 0 and "user " + USER in done.stdout,
                 f"rc={done.returncode} out={done.stdout[:200]!r} err={done.stderr[:200]!r}")
    before = lab.rows("SELECT access_token,refresh_token,client_id FROM _mcp_oauth WHERE server=?", [NAME])[0]
    lab.edit("UPDATE _mcp_oauth SET expires_at=unixepoch()-10 WHERE server=?", [NAME])
    done = lab.run("mcp", "call", NAME, tool, arguments)
    form = mock.last("token")
    after = lab.rows("SELECT access_token,expires_at>unixepoch() FROM _mcp_oauth WHERE server=?", [NAME])[0]
    same(report, f"{label}: a call with an ended token gets a new token through the refresh token",
         [done.returncode, form.get("grant_type"), form.get("refresh_token"), form.get("client_id"), after[0] != before[0], after[1]],
         [0, "refresh_token", before[1], before[2], True, 1])


def delegation():
    seen = {}
    delegate = "request('delegate', {'tasks': ['use the tool']})"
    call = "request('mcp_call', {'server': 'provider', 'tool': 'whoami', 'arguments': {}})"

    def hook(request):
        key = request.get("prompt_cache_key", "")
        if not key:
            return None
        seen[key] = seen.get(key, 0) + 1
        if key.startswith("agent-team-"):
            return {"exec": {"language": "python", "code": call}} if seen[key] == 1 else {"text": "child done"}
        return {"exec": {"language": "python", "code": delegate}} if seen[key] == 1 else {"text": "parent done"}

    return hook


def approvals(report, lab, mock, provider):
    before = mock.count("call")
    lab.run("config", "route", "0", status=0)
    lab.run("config", "luna_review", "0", status=0)
    lab.run("mcp", "refresh", NAME, status=0)
    provider.hook = delegation()
    chat = lab.chat()
    try:
        if not chat.read("›"):
            raise Failure(f"no prompt in the banner: {chat.take()[-300:]!r}")
        chat.send("/mcp provider")
        if not chat.read(r"MCP · provider"):
            raise Failure(f"/mcp provider did not attach the server: {chat.take()[-300:]!r}")
        root = lab.rows("SELECT session FROM _mcp_chats WHERE server='provider' AND attached=1")[0][0]
        chat.take()
        chat.send("delegate one")
        if not chat.read(QUESTION):
            raise Failure(f"no question for the agent: {chat.take()[-400:]!r}")
        complete = chat.read(r"3\. Deny this agent", timeout=10)
        shown = chat.take()
        report.check("agent approval: the chat asks before the first call of an agent that signs in",
                     complete and all(part in shown for part in ("Agent walnut-1 asks to use MCP server provider: call whoami", "The result goes to the agent.",
                                                    "2. Allow all agents in this chat", "3. Deny this agent")) and mock.count("call") == before,
                     f"the server got {mock.count('call') - before} calls before the answer; screen: {shown[-300:]!r}")
        chat.send("1")
        limit = time.time() + 60
        while time.time() < limit and lab.ends(root) == 0:
            time.sleep(0.1)
        chat.drain()
        if lab.ends(root) == 0:
            raise Failure(f"the turn did not end: {chat.take()[-400:]!r}")
        child = lab.rows("SELECT agent FROM _mcp_delegates WHERE server='provider' AND allowed=1")
        same(report, "agent approval: the answer of 1 saves a grant for this agent only",
             lab.grants(), [(root, "provider", child[0][0] if child else None, 1)])
        outputs = lab.outputs(child[0][0]) if child else []
        same(report, "agent approval: the agent reads the result of the call that the token allowed",
             ["user " + USER in output for output in outputs], [True])
        chat.send("/exit")
    finally:
        chat.close()


def delegated(lab, provider, before=None):
    hook = provider.hook
    provider.hook = delegation()
    work = lab.home.parent / f"delegated-{time.time_ns()}"
    work.mkdir()
    chat = Chat(lab.binary, lab.live, work)
    try:
        if not chat.read("›"):
            raise Failure(f"no prompt in the banner: {chat.take()[-300:]!r}")
        chat.send("/mcp provider")
        if not chat.read(r"MCP · provider"):
            raise Failure(f"/mcp provider did not attach the server: {chat.take()[-300:]!r}")
        root = lab.rows("SELECT session FROM _mcp_chats WHERE server='provider' AND attached=1 ORDER BY rowid DESC")[0][0]
        if before:
            before()
        chat.take()
        chat.send("delegate one")
        if not chat.read(QUESTION):
            raise Failure(f"no question for the agent: {chat.take()[-400:]!r}")
        chat.send("1")
        limit = time.time() + 60
        while time.time() < limit and lab.ends(root) == 0:
            time.sleep(0.1)
        chat.drain()
        if lab.ends(root) == 0:
            raise Failure(f"the turn did not end: {chat.take()[-400:]!r}")
        chat.send("/exit")
        return granted(lab.grants(), root)[0]
    finally:
        provider.hook = hook
        chat.close()


def server_errors(report, lab, mock, provider):
    mock.fails = True
    child = delegated(lab, provider)
    mock.fails = False
    same(report, "agent approval: the error of a server is a result that the token allowed",
         [[mark[0] for mark in lab.marks(child)][:2], lab.outputs(child), [allowed(output) for output in lab.outputs(child)]],
         [["approved", "result"], ["error: " + SERVER_ERROR], [True]])
    child = delegated(lab, provider, lambda: lab.edit("UPDATE _mcp_oauth SET refresh_token=NULL,expires_at=unixepoch()-10 WHERE server=?", [NAME]))
    outputs = lab.outputs(child)
    same(report, "agent approval: a failure of the token is not a result that the token allowed",
         [[allowed(output) for output in outputs], ["run walnut mcp auth" in output for output in outputs]], [[False], [True]])


def converse(chat, lab, root):
    initial = termios.tcgetattr(sys.stdin) if sys.stdin.isatty() else None
    shown, asked, ended, checked = 0, False, False, 0.0
    sources = [chat.master, sys.stdin]
    if initial:
        tty.setraw(sys.stdin)
    try:
        while True:
            ready = select.select(sources, [], [], 0.5)[0]
            if sys.stdin in ready:
                data = os.read(sys.stdin.fileno(), 4096)
                if data:
                    os.write(chat.master, data)
                else:
                    os.write(chat.master, b"\x04")
                    sources.remove(sys.stdin)
            if chat.master in ready:
                if not chat.feed():
                    break
                sys.stdout.buffer.write(chat.shown[shown:])
                sys.stdout.buffer.flush()
                shown = len(chat.shown)
                if not asked and QUESTION in chat.text:
                    asked, checked = True, time.time()
                    sys.stdout.buffer.write(b"\n  Walnut asks for permission. Type 1 and press Enter.\n")
            if asked and not ended and time.time() - checked > 0.5 and lab.ends(root):
                ended = True
                sys.stdout.buffer.write(b"\n  The turn ended. Type /exit and press Enter.\n")
    finally:
        if initial:
            termios.tcsetattr(sys.stdin, termios.TCSADRAIN, initial)


def choice(lab, tool, arguments):
    if tool:
        return tool, arguments
    free = lab.rows("SELECT name FROM _mcp_tools WHERE server=? AND read_only=1 AND coalesce(json_extract(input_schema,'$.required'),'[]')='[]' ORDER BY name", [NAME])
    if free:
        print(f"  The check calls the read-only tool {free[0][0]} with no arguments.", flush=True)
        return free[0][0], "{}"
    print("  No read-only tool takes no arguments. Give a tool and its arguments.", flush=True)
    for name, schema in lab.rows("SELECT name,input_schema FROM _mcp_tools WHERE server=? AND read_only=1 ORDER BY name", [NAME]):
        print(f"    {name}: {schema}", flush=True)
    return input("  Tool: ").strip(), input("  Arguments as a JSON object: ").strip() or "{}"


def procedure(binary, url, tool, arguments, folder):
    report = Record()
    digest = hashlib.sha256(Path(binary).read_bytes()).hexdigest()
    cpython = runtime()
    tool = arguments = None
    if folder.exists():
        shutil.move(str(folder), str(folder.with_name(f"{folder.name}-{time.strftime('%Y%m%d-%H%M%S')}")))
    folder.mkdir(parents=True, mode=0o700)
    (folder / "home").mkdir()
    (folder / "work").mkdir()
    env = dict(os.environ, HOME=str(folder / "home"), WALNUT_DB=str(folder / "state.db"))
    env.pop("WALNUT_NO_STATUS", None)
    if cpython:
        env["WALNUT_CPYTHON_WASM"] = str(cpython)
    lab = Private(binary, folder, env)
    print(f"Executable: {binary}\n  sha256 {digest}\nProvider: {url}\nPrivate folder: {folder}. The check does not open your own workspace.", flush=True)
    try:
        if not cpython:
            raise Failure("the CPython runtime is not installed. See WALNUT_CPYTHON_WASM in the manual")
        lab.run("sql", "select 1", status=0)
        for key, value in (("route", "0"), ("luna_review", "0"), ("team_max_tokens", "100000")):
            lab.run("config", key, value, status=0)
        print("\nStep 1 of 3. Sign in with the dedicated account.\n"
              "  If your browser is on another computer, sign in there. The last page of the sign-in does not open.\n"
              "  Copy the address of that page, paste it here, and press Enter.\n"
              "  Ctrl-C stops the check.", flush=True)
        rc, out, err, link = ask(lab, "add", url, telling)
        same(report, "sign-in: walnut mcp add --oauth ends with exit code 0 and names the next step",
             [rc, bool(link), "Attach it in chat with /mcp provider" in out], [0, True, True])
        if rc:
            raise Failure(f"the sign-in failed: {(err or out).strip()[-300:]}")
        state = stored(lab)
        report.check("sign-in: the workspace holds a token that ends in the future", len(state) == 1 and state[0][2] == 1 and state[0][4] == 1,
                     f"rows={[(row[0], row[1], row[2], row[3]) for row in state]}")
        if state:
            print(f"  Signed in. Issuer: {state[0][0]}. Refresh token: {'yes' if state[0][3] else 'no'}", flush=True)
        report.check("sign-in: the output of Walnut shows no token", not any(secret in out + err for secret in tokens(lab)))
        lab.run("mcp", "refresh", NAME, status=0)
        tools = lab.rows("SELECT count(*) FROM _mcp_tools WHERE server=?", [NAME])[0][0]
        report.check("tools: walnut mcp refresh reads at least one tool", tools > 0, f"tools={tools}")
        tool, arguments = choice(lab, tool, arguments)
        done = lab.run("mcp", "call", NAME, tool, arguments)
        report.check(f"call: walnut mcp call {tool} reaches the server with the token", done.returncode == 0 and bool(done.stdout.strip()),
                     f"rc={done.returncode} err={done.stderr[:300]!r}")
        print(f"\nStep 2 of 3. Approve the call of an agent. A chat opens.\n"
              f"  Walnut sends /mcp provider and this request for you:\n    {DELEGATE.format(tool=tool, arguments=arguments)}\n"
              f"  When the chat asks about the agent, type 1 and press Enter. The answer 2 does not pass this check.\n"
              f"  When the turn ends, type /exit and press Enter. Send no other message in that chat.\n"
              f"  To stop, press Ctrl-C, then type /exit.", flush=True)
        chat = Screen(binary, lab.live, lab.work)
        try:
            if not chat.read("›"):
                raise Failure(f"no prompt in the banner: {chat.take()[-300:]!r}")
            chat.send("/mcp provider")
            if not chat.read(r"MCP · provider"):
                raise Failure(f"/mcp provider did not attach the server: {chat.take()[-300:]!r}")
            root = lab.rows("SELECT session FROM _mcp_chats WHERE server='provider' AND attached=1")[0][0]
            chat.take()
            chat.send(DELEGATE.format(tool=tool, arguments=arguments))
            converse(chat, lab, root)
        finally:
            chat.close()
        child, why = granted(lab.grants(), root)
        report.check("approval: the answer at the question saves a grant for one agent", not why,
                     f"grants={lab.grants()}. {why} Run the check again and type 1 at the question." if why else "")
        if child:
            marks, outputs = lab.marks(child), lab.outputs(child)
            report.check("approval: the agent reads the result of the call that the token allowed",
                         [mark[0] for mark in marks][:2] == ["approved", "result"] and any(allowed(output) for output in outputs),
                         f"marks={[mark[0] for mark in marks]} outputs={len(outputs)}")
        else:
            report.skip("approval: the agent reads the result of the call that the token allowed", "the grant names no agent")
        print("\nStep 3 of 3. Refresh and sign out.", flush=True)
        if state[0][3]:
            before = tokens(lab)
            lab.edit("UPDATE _mcp_oauth SET expires_at=unixepoch()-10 WHERE server=?", [NAME])
            done = lab.run("mcp", "call", NAME, tool, arguments)
            after = stored(lab)
            same(report, "refresh: a call with an ended token gets a new token through the refresh token",
                 [done.returncode, after[0][2] == 1, after[0][4] == 1, tokens(lab)[0] not in before], [0, True, True, True])
        else:
            report.skip("refresh: the provider gave no refresh token")
        done = lab.run("mcp", "logout", NAME)
        same(report, "logout: walnut mcp logout clears the token", [done.returncode, lab.rows("SELECT count(*) FROM _mcp_oauth")], [0, [(0,)]])
    except KeyboardInterrupt:
        report.check("the procedure ran to the end", False, "stopped with Ctrl-C")
    except STOPPED as error:
        report.check("the procedure ran to the end", False, f"{type(error).__name__}: {error}"[:400])
    finally:
        try:
            if lab.rows("SELECT count(*) FROM _mcp_oauth WHERE access_token<>''")[0][0]:
                lab.run("mcp", "logout", NAME)
        except STOPPED:
            print("The private workspace still holds a token. Remove the folder when you end the check.", flush=True)
        passed = report.done()
        (folder / "result.txt").write_text(
            f"Walnut authorization check, {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())}\nProvider: {url}\n"
            f"Executable: {binary}\nsha256: {digest}\nTool: {tool} with {arguments}\n"
            + "\n".join(report.lines + [f"{report.ok}/{report.total} checks passed"]) + "\n")
        print(f"\nThe record is in {folder / 'result.txt'}. Tell the agent that the check ended.", flush=True)
    return passed


def person(report, mock, provider, binary, tmp):
    for answer in ("1", "2"):
        folder, runner = Path(tmp) / f"person-{answer}", Path(tmp) / f"person-{answer}.sh"
        command = [sys.executable, str(Path(__file__).resolve()), binary, "--url", mock.resource, "--tool", "whoami", "--folder", str(folder)]
        runner.write_text("#!/bin/sh\nexec " + " ".join(shlex.quote(part) for part in command) + "\n")
        runner.chmod(0o755)
        before, hook = dict(os.environ), provider.hook
        os.environ.update(provider.env)
        provider.hook = delegation()
        chat = Chat(str(runner), os.environ, Path(tmp))
        try:
            if not chat.read("Open to authorize provider"):
                raise Failure(f"no link in the output of the procedure: {chat.take()[-300:]!r}")
            chat.drain()
            shown = chat.take()
            if answer == "1":
                report.check("procedure: at a terminal, the sign-in names the way for a browser on another computer",
                             "paste it here, and press Enter" in shown, f"screen: {shown[-300:]!r}")
            link = re.search(r"(https?://\S+)", shown.split("Open to authorize provider", 1)[1]).group(1)
            try:
                open_link(link)
            except OSError as error:
                raise Failure(f"the link did not open: {error}; link: {link[:60]}…; screen: {shown[-300:]!r}")
            if not chat.read(QUESTION, timeout=90):
                raise Failure(f"no question in the chat of the procedure: {chat.take()[-400:]!r}")
            chat.send(answer)
            limit, ended = time.time() + 60, 0
            while time.time() < limit:
                try:
                    con = sqlite3.connect(f"file:{folder / 'state.db'}?mode=ro", uri=True)
                    root = con.execute("SELECT session FROM _mcp_chats WHERE server='provider' AND attached=1").fetchone()
                    ended = con.execute("SELECT count(*) FROM _log WHERE session=? AND kind='end'", [root[0] if root else ""]).fetchone()[0]
                    con.close()
                except sqlite3.Error:
                    ended = 0
                if ended:
                    break
                time.sleep(0.2)
            if not ended:
                raise Failure(f"the turn in the procedure did not end: {chat.take()[-400:]!r}")
            chat.send("/exit")
            if not chat.read("checks passed", timeout=60):
                raise Failure(f"no result line from the procedure: {chat.take()[-300:]!r}")
        finally:
            os.environ.clear()
            os.environ.update(before)
            provider.hook = hook
            chat.close()
        record = (folder / "result.txt").read_text()
        lines = [line for line in record.splitlines() if line.startswith(("PASS", "FAIL"))]
        con = sqlite3.connect(f"file:{folder / 'state.db'}?mode=ro", uri=True)
        left = con.execute("SELECT count(*) FROM _mcp_oauth").fetchone()[0]
        con.close()
        if answer == "1":
            same(report, "procedure: the one-command run for a person ends with exit code 0", chat.proc.returncode, 0)
            same(report, "procedure: the record shows each check and holds no token",
                 [len(lines), all(line.startswith("PASS") for line in lines), not any(secret in record for secret in mock.secrets())], [9, True, True])
            same(report, "procedure: the private workspace holds no token after the run", left, 0)
        else:
            same(report, "procedure: the answer of 2 fails the check, names the answer and the repair, and exits with code 1",
                 [chat.proc.returncode, len(lines), [line.split(" :: ")[0] for line in lines if line.startswith("FAIL")], all(line.startswith("PASS") for line in lines if not line.startswith("FAIL")),
                  "'*'" in record, "The answer at the question was 2, a grant for all agents in this chat. Run the check again and type 1 at the question." in record,
                  "SKIP approval: the agent reads the result of the call that the token allowed" in record, record.split()[-3], left],
                 [1, 8, ["FAIL approval: the answer at the question saves a grant for one agent"], True, True, True, True, "7/8", 0])


def main():
    parser = argparse.ArgumentParser(description="Check the sign-in at a tool server and the approval of a call by an agent.")
    parser.add_argument("binary")
    parser.add_argument("--url", help="A real provider. You sign in with a dedicated account and approve the call of an agent.")
    parser.add_argument("--tool", help="A read-only tool of the provider. The first one without required arguments is the default.")
    parser.add_argument("--arguments", default="{}", help="The arguments of the tool as a JSON object.")
    parser.add_argument("--folder", help=f"The private folder for the run. The default is ~/.cache/walnut/authorization.")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    if args.url:
        folder = Path(args.folder) if args.folder else Path.home() / ".cache" / "walnut" / "authorization"
        sys.exit(0 if procedure(binary, args.url, args.tool, args.arguments, folder) else 1)
    report = Report()
    with tempfile.TemporaryDirectory(prefix="walnut-authorization-") as tmp, serve() as provider:
        lab = Lab(binary, Path(tmp), provider, runtime())
        lab.run("sql", "select 1", status=0)
        mock = Mock()
        try:
            rc, out, err, link = ask(lab, "add", mock.resource, browser=open_link)
            registration = mock.event("register")
            query = mock.event("authorize")
            client = query.get("client_id")
            same(report, "sign-in: walnut mcp add --oauth ends with exit code 0 and names the next step",
                 [rc, bool(link), "Attach it in chat with /mcp provider" in out], [0, True, True])
            same(report, "sign-in: Walnut registers a public client for one loopback callback",
                 [registration.get(key) for key in ("client_name", "grant_types", "response_types", "token_endpoint_auth_method")]
                 + [len(registration.get("redirect_uris") or []), bool(re.fullmatch(r"http://127\.0\.0\.1:\d+/callback", (registration.get("redirect_uris") or [""])[0]))],
                 ["walnut", ["authorization_code", "refresh_token"], ["code"], "none", 1, True])
            same(report, "sign-in: the authorization request sends code, the client, the redirect, S256, state, resource and scope",
                 [query.get(key) for key in ("response_type", "code_challenge_method", "resource", "scope", "client_id", "redirect_uri")]
                 + [len(query.get("state", "")), bool(query.get("code_challenge"))],
                 ["code", "S256", mock.resource, "mcp:read", client, registration["redirect_uris"][0], 32, True])
            form = mock.event("token")
            same(report, "sign-in: the token request exchanges the code with the verifier of the challenge",
                 [form.get("grant_type"), form.get("client_id"), form.get("redirect_uri"), form.get("resource"),
                  challenge(form.get("code_verifier", "")) == query.get("code_challenge")],
                 ["authorization_code", client, registration["redirect_uris"][0], mock.resource, True])
            same(report, "sign-in: the workspace holds the token, the refresh token and the end time",
                 stored(lab), [(mock.issuer, client, 1, 1, 1)])
            report.check("sign-in: the output of Walnut shows no token",
                         not any(secret in out + err for secret in mock.secrets()), f"out={out[-200:]!r} err={err[-200:]!r}")
            lab.run("mcp", "refresh", NAME, status=0)
            same(report, "sign-in: walnut mcp refresh reads the tools of the server",
                 lab.rows("SELECT name,read_only FROM _mcp_tools WHERE server=?", [NAME]), [("whoami", 1)])
            calls_with_token(report, lab, mock, "whoami", "{}", "sign-in")
            lab.edit("UPDATE _mcp_oauth SET refresh_token=NULL,expires_at=unixepoch()-10 WHERE server=?", [NAME])
            done = lab.run("mcp", "call", NAME, "whoami")
            same(report, "refresh: an ended token without a refresh token names the repair",
                 [done.returncode, done.stderr.strip()], [1, EXPIRED])
            done = lab.run("mcp", "logout", NAME)
            same(report, "logout: walnut mcp logout clears the token",
                 [done.returncode, done.stdout, lab.rows("SELECT count(*) FROM _mcp_oauth")], [0, "cleared oauth for provider\n", [(0,)]])
            mock.answer = "deny"
            rc, out, err, link = ask(lab, "auth", mock.resource, browser=open_link)
            same(report, "denied: a denied sign-in names the error and stores no token",
                 [rc, err.strip(), lab.rows("SELECT count(*) FROM _mcp_oauth")], [1, "Walnut · OAuth authorization denied: access_denied", [(0,)]])
            def wrong_then_denied(link):
                mock.answer = "state"
                try:
                    open_link(link)
                except urllib.error.HTTPError as error:
                    same(report, "state: reject the unrelated callback", error.code, 404)
                    error.close()
                else:
                    report.check("state: reject the unrelated callback", False, "expected HTTP 404")
                same(report, "state: the unrelated callback saved no token", stored(lab), [])
                mock.answer = "deny"
                open_link(link)

            rc, out, err, link = ask(lab, "auth", mock.resource, browser=wrong_then_denied)
            same(report, "state: wait for the matching denial and store no token",
                 [rc, out.count("Ignored a callback"), err.strip(), stored(lab)],
                 [1, 1, "Walnut · OAuth authorization denied: access_denied", []])
            pasted(report, lab, mock)
            rc, out, err, link = ask(lab, "auth", mock.resource, browser=open_link)
            same(report, "sign-in: walnut mcp auth signs in to a registered server", [rc, len(stored(lab))], [0, 1])
            approvals(report, lab, mock, provider)
            server_errors(report, lab, mock, provider)
            person(report, mock, provider, binary, tmp)
        except (STOPPED + (KeyboardInterrupt,)) as error:
            report.check("the scenario ran to the end", False, f"{type(error).__name__}: {error}"[:400])
        finally:
            mock.close()
            lab.stop_servers()
    sys.exit(0 if report.done() else 1)


if __name__ == "__main__":
    main()
