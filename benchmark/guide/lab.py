import atexit
import fcntl
import html
import http.server
import json
import os
import pathlib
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

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRATCH = pathlib.Path(tempfile.mkdtemp(prefix='walnut-guide-'))
HOME = SCRATCH / 'home'
PY = os.environ.get('WALNUT_GUIDE_MCP_PYTHON', sys.executable)
RUNTIME = pathlib.Path.home() / '.cache/walnut/cpython-wasi'
STATE = {'plan': [], 'requests': []}
CHATS = []


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        length = int(self.headers.get('Content-Length', 0))
        body = json.loads(self.rfile.read(length) or b'{}')
        if self.path.endswith('/decisions'):
            questions = body.get('questions') or []
            if not isinstance(questions, list):
                questions = [questions]
            answers = []
            for q in questions:
                if q.get('type') == 'predicate':
                    answers.append({'name': q.get('name'), 'probability': 0.01})
                else:
                    first = (q.get('choices') or [{}])[0]
                    answers.append({'name': q.get('name'), q.get('type'): first.get('value') if isinstance(first, dict) else first})
            reply = {'answers': answers, 'usage': {'input_tokens': 5, 'output_tokens': 5}}
        elif self.path.endswith('/responses'):
            if STATE.get('delay') and len(STATE['plan']) == STATE.get('delay_left'):
                kind, *rest = STATE['plan'].pop(0)
                time.sleep(STATE['delay'])
            else:
                kind, *rest = STATE['plan'].pop(0) if STATE['plan'] else ('final', 'the plan is empty')
            STATE['requests'].append((body.get('prompt_cache_key', ''), kind))
            if kind == 'final':
                output = [{'type': 'message', 'role': 'assistant', 'content': [{'type': 'output_text', 'text': rest[0]}]}]
            else:
                output = [{'type': 'function_call', 'call_id': f"call-{time.time_ns()}", 'name': 'exec',
                           'arguments': json.dumps({'language': rest[0], 'code': rest[1]})}]
            reply = {'id': 'resp', 'status': 'completed', 'output': output,
                     'usage': {'input_tokens': 50, 'output_tokens': 5, 'input_tokens_details': {'cached_tokens': 0}}}
        else:
            reply = {}
        data = json.dumps(reply).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        try:
            self.wfile.write(data)
        except BrokenPipeError:
            pass


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Provider)
PORT = server.server_address[1]
threading.Thread(target=server.serve_forever, daemon=True).start()

STUB = '''#!/usr/bin/env python3
import json, os, sys, time


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\\n")
    sys.stdout.flush()


def tool(name, description, read, props=None):
    t = {"name": name, "description": description, "inputSchema": {"type": "object", "properties": props or {}}}
    if read:
        t["annotations"] = {"readOnlyHint": True}
    return t


def call(name, args):
    if name == "write_note":
        return {"content": [{"type": "text", "text": "noted " + args.get("text", "")}]}
    if name == "slow":
        time.sleep(6)
        return {"content": [{"type": "text", "text": "done after six seconds"}]}
    if name == "long_text":
        return {"content": [{"type": "text", "text": "x" * int(args.get("length", 9013))}]}
    if name == "env_token":
        return {"content": [{"type": "text", "text": os.environ.get("API_TOKEN", "<unset>")}]}
    if name == "pid":
        return {"content": [{"type": "text", "text": str(os.getpid())}]}
    return {"content": [{"type": "text", "text": "unknown tool"}], "isError": True}


TOOLS = [tool("write_note", "Write a note.", False, {"text": {"type": "string"}}), tool("slow", "Wait six seconds.", True), tool("long_text", "Return a long text.", True, {"length": {"type": "integer"}}), tool("env_token", "Return the API_TOKEN variable.", True), tool("pid", "Return the process ID.", True)]
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    if "id" not in msg:
        continue
    if method == "initialize":
        result = {"protocolVersion": msg["params"].get("protocolVersion"), "capabilities": {"tools": {}, "resources": {}, "prompts": {}}, "serverInfo": {"name": "stub", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": TOOLS}
    elif method == "tools/call":
        result = call(msg["params"]["name"], msg["params"].get("arguments") or {})
    elif method == "resources/list":
        result = {"resources": [{"uri": "guide://hello", "name": "hello", "description": "A short guide.", "mimeType": "text/plain"}]}
    elif method == "resources/read":
        result = {"contents": [{"uri": "guide://hello", "mimeType": "text/plain", "text": "hello from the resource"}]}
    elif method == "prompts/list":
        result = {"prompts": [{"name": "greet", "description": "Write a greeting.", "arguments": []}]}
    else:
        result = {}
    send({"jsonrpc": "2.0", "id": msg["id"], "result": result})
'''



def example_server():
    guide = (ROOT / 'docs/index.html').read_text(encoding='utf-8')
    block = guide[guide.index('This server offers one tool'):]
    code = re.search(r'<pre data-lang="python"><code>(.*?)</code></pre>', block, flags=re.S).group(1)
    return html.unescape(re.sub(r'<[^>]+>', '', code)) + '\n'


def prepare():
    HOME.mkdir(mode=0o700, parents=True, exist_ok=True)
    (HOME / 'tmp').mkdir(mode=0o700, exist_ok=True)
    (HOME / 'mcp-servers').mkdir(exist_ok=True)
    target = HOME / '.cache/walnut/cpython-wasi'
    if RUNTIME.is_dir() and not target.exists():
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(RUNTIME, target)
    (HOME / 'mcp-servers/stub.py').write_text(STUB)
    (HOME / 'mcp-servers/calculator.py').write_text(example_server())


def private(db, port, **extra):
    e = {'HOME': str(HOME), 'WALNUT_DB': str(db), 'PATH': os.environ['PATH'], 'LANG': 'C.UTF-8',
         'TMPDIR': str(HOME / 'tmp'), 'OPENAI_BASE_URL': f'http://127.0.0.1:{port}/v1', 'OPENAI_API_KEY': 'offline',
         'WALNUT_CPYTHON_SOCK': str(HOME / 'cpython.sock')}
    e.update(extra)
    return e


def finish(results):
    print(f'\n{sum(results)}/{len(results)} checks passed')
    sys.exit(0 if results and all(results) else 1)


@atexit.register
def stop():
    for chat in CHATS:
        try:
            chat.proc.kill()
            chat.proc.communicate(timeout=10)
        except Exception:
            pass
    server.shutdown()
    shutil.rmtree(SCRATCH, ignore_errors=True)


class Lab:
    def __init__(self, binary, name, examples=True):
        self.bin = str(pathlib.Path(binary).resolve())
        self.work = SCRATCH / name
        self.db = self.work / 'guide.db'
        prepare()
        if self.work.exists():
            shutil.rmtree(self.work)
        self.work.mkdir(mode=0o700)
        if examples:
            shutil.copytree(ROOT / 'examples', self.work / 'examples')

    def env(self, **extra):
        return private(self.db, PORT, **extra)

    def run(self, *args, stdin=None, timeout=180):
        try:
            p = subprocess.run([self.bin, *args], env=self.env(), input=stdin, capture_output=True, text=True, timeout=timeout,
                               cwd=str(self.work), stdin=None if stdin is not None else subprocess.DEVNULL)
        except subprocess.TimeoutExpired:
            return -999, '', f'timeout after {timeout} seconds'
        return p.returncode, p.stdout, p.stderr

    def journal(self, session=None):
        c = sqlite3.connect(f'file:{self.db}?mode=ro', uri=True)
        if session is None:
            rows = c.execute('SELECT rowid, session, turn, kind, substr(body,1,600) FROM _log ORDER BY id').fetchall()
        else:
            rows = c.execute('SELECT rowid, session, turn, kind, substr(body,1,600) FROM _log WHERE session=? ORDER BY id', ['agent-' + session]).fetchall()
        c.close()
        return rows

    def query(self, sql, params=()):
        c = sqlite3.connect(f'file:{self.db}?mode=ro', uri=True)
        rows = c.execute(sql, params).fetchall()
        c.close()
        return rows

    def close(self):
        shutil.rmtree(self.work)


def dump(lab, session=None):
    for row in lab.journal(session):
        print('   ', row[0], (row[1] or '')[:12], row[2], row[3], repr(row[4][:300]))


class Chat:
    def __init__(self, lab, *args, columns=100, lines=40):
        env = lab.env(TERM='xterm-256color', COLUMNS=str(columns), LINES=str(lines))
        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', lines, columns, 0, 0))
        self.proc = subprocess.Popen([lab.bin, *args], env=env, cwd=str(lab.work), stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        self.text = ''
        CHATS.append(self)

    @staticmethod
    def clean(text):
        text = re.sub(r'\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)', '', text)
        text = re.sub(r'\x1b\[[0-9;?]*[a-zA-Z]', '', text)
        text = re.sub(r'\x1b[()][0-9A-B]', '', text)
        text = re.sub(r'\x1b[=>]', '', text)
        return text.replace('\r', '')

    def read_until(self, pattern, timeout=20, quiet=1.2):
        start = last = time.time()
        while time.time() - start < timeout:
            ready, _, _ = select.select([self.master], [], [], 0.1)
            if ready:
                try:
                    data = os.read(self.master, 65536)
                except OSError:
                    break
                if not data:
                    break
                self.text += self.clean(data.decode('utf-8', 'replace'))
                last = time.time()
            elif re.search(pattern, self.text) and time.time() - last > quiet:
                return True
            elif time.time() - last > 6:
                return False
        return bool(re.search(pattern, self.text))

    def send(self, line, enter=True):
        for ch in line:
            os.write(self.master, ch.encode())
            time.sleep(0.03)
        time.sleep(0.5)
        if enter:
            os.write(self.master, b'\r')
            time.sleep(0.3)

    def take(self):
        out, self.text = self.text, ''
        return out

    def close(self):
        os.write(self.master, b'\x04')
        try:
            self.proc.communicate(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.communicate()
        os.close(self.master)
        if self in CHATS:
            CHATS.remove(self)


def show(title, text, limit=1500):
    lines = [line.rstrip() for line in text.splitlines() if line.strip()]
    print(f'--- {title}')
    print('\n'.join(line[:170] for line in lines[:60])[:limit])
