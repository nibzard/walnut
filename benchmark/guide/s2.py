#!/usr/bin/env python3
import atexit
import datetime
import http.server
import json
import pathlib
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import threading
import time

from lab import HOME, ROOT, SCRATCH, finish, prepare, private

BIN = str(pathlib.Path(sys.argv[1]).resolve())
WORK = SCRATCH / 'work2'
DB = WORK / 'guide.db'
STATE = {'plan': [], 'calls': [], 'decisions': [], 'questions': [], 'hits': []}
RESULTS = []


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def step(self):
        while STATE['plan']:
            item = STATE['plan'].pop(0)
            if item[0] == 'delay':
                time.sleep(item[1])
                continue
            if item[0] == 'http' and len(item) > 2:
                STATE['plan'].insert(0, item)
            return item
        return ('final', 'the plan is empty')

    def do_POST(self):
        length = int(self.headers.get('Content-Length', 0))
        body = json.loads(self.rfile.read(length) or b'{}')
        if self.path.endswith('/decisions'):
            questions = body.get('questions') or []
            if not isinstance(questions, list):
                questions = [questions]
            answers = []
            for q in questions:
                kind = q.get('type')
                STATE['questions'].append({k: (v if k in ('name', 'type') else '...') for k, v in q.items()})
                if kind == 'predicate':
                    answers.append({'name': q.get('name'), 'probability': 0.01})
                else:
                    first = None
                    for key in ('choices', 'levels', 'options', 'values'):
                        if isinstance(q.get(key), list) and q[key]:
                            first = q[key][0]
                            first = (first.get('value') or first.get('name')) if isinstance(first, dict) else first
                            break
                    answers.append({'name': q.get('name'), kind: first})
            STATE['decisions'].append(len(questions))
            reply = {'answers': answers, 'usage': {'input_tokens': 5, 'output_tokens': 5}}
        elif self.path.endswith('/responses'):
            key = body.get('prompt_cache_key', '')
            kind, *rest = self.step()
            count = sum(1 for c in STATE['calls'] if c[0] == key)
            STATE['calls'].append((key, kind))
            output = []
            if kind == 'final':
                output = [{'type': 'message', 'role': 'assistant', 'content': [{'type': 'output_text', 'text': rest[0]}]}]
            elif kind == 'exec':
                output = [{'type': 'function_call', 'call_id': f'call-{count}', 'name': 'exec',
                           'arguments': json.dumps({'language': rest[0], 'code': rest[1]})}]
            elif kind == 'multi':
                output = [{'type': 'function_call', 'call_id': f'call-{count}-{i}', 'name': 'exec',
                           'arguments': json.dumps({'language': lang, 'code': code})}
                          for i, (lang, code) in enumerate(rest[0])]
            elif kind == 'http':
                data = json.dumps({'error': {'message': 'scripted failure'}}).encode()
                self.send_response(rest[0])
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                return
            reply = {'id': f'resp-{len(STATE["calls"])}', 'status': 'completed', 'output': output,
                     'usage': {'input_tokens': 50, 'output_tokens': 5, 'input_tokens_details': {'cached_tokens': 0}}}
        else:
            STATE['hits'].append(self.path)
            reply = {}
        data = json.dumps(reply).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def run(*args, stdin=None, db=None, extra=None, cwd=None, timeout=180):
    env = private(db or DB, PORT, **(extra or {}))
    try:
        p = subprocess.run([BIN, *args], env=env, input=stdin, capture_output=True, text=True, timeout=timeout,
                           cwd=str(cwd or WORK), stdin=None if stdin is not None else subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return -999, '', f'timeout after {timeout} seconds'
    return p.returncode, p.stdout, p.stderr


def spawn(*args, **kwargs):
    env = private(DB, PORT)
    child = subprocess.Popen([BIN, *args], env=env, cwd=str(WORK), stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
    CHILDREN.append(child)
    return child


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


def ro(path=None):
    c = sqlite3.connect(f'file:{path or DB}?mode=ro', uri=True)
    c.execute('PRAGMA busy_timeout=60000')
    return c


def journal(session):
    if not session.startswith('agent-') and not re.fullmatch(r'[0-9]{8}-[0-9]{6}-[0-9a-f]{4}', session):
        session = 'agent-' + session
    c = ro()
    rows = c.execute("SELECT kind, substr(body,1,300) FROM _log WHERE session=? ORDER BY id", [session]).fetchall()
    c.close()
    return rows


def plan(*items):
    STATE['plan'] = list(items)
    STATE['calls'].clear()
    STATE['decisions'].clear()


def section(title):
    print(f'\n=== {title}')


CHILDREN = []
atexit.register(lambda: [p.kill() for p in CHILDREN if p.poll() is None])

KEYS = {'status', 'session', 'turn', 'answer', 'artifacts', 'error', 'usage'}
USAGE = {'agents', 'artifacts', 'cached', 'calls', 'completed', 'luna_calls', 'output', 'parent_tokens', 'tokens'}

server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Provider)
PORT = server.server_address[1]
threading.Thread(target=server.serve_forever, daemon=True).start()

prepare()
WORK.mkdir(mode=0o700)
shutil.copytree(ROOT / 'examples', WORK / 'examples')

section('Run one turn')
plan(('final', '16 + 17 = 33'))
rc, out, err = run('run', '--session', 'math', 'What is 16 + 17?')
try:
    data = json.loads(out)
except Exception:
    data = {}
check('run prints one JSON object with the documented fields', rc == 0 and set(data) == KEYS, f'rc={rc} keys={sorted(data)} err={err.strip()[:200]}')
check('usage has the documented fields', set(data.get('usage', {})) == USAGE, sorted(data.get('usage', {})))
check('status, session, and answer', data.get('status') == 'ok' and data.get('session') == 'math' and data.get('answer') == '16 + 17 = 33', f'{data.get("status")} {data.get("session")} {data.get("turn")} {data.get("answer")}')
turn_first = data.get('turn')
rc, out, err = run('sql', f"SELECT session, kind FROM _log WHERE id={int(turn_first)}")
check('turn is the ID of the user row in the journal', rc == 0 and out.split()[:1] == ['agent-math'] and out.split()[1:] == ['user'], f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(f'  journal row {turn_first}: {out.strip()!r} {err.strip()[:120]!r}')
plan(('final', 'only text'))
rc, out, err = run('run', '--text', '--session', 'textsession', 'Say it')
check('--text prints only the answer', rc == 0 and out == 'only text\n', f'rc={rc} out={out!r} err={err.strip()[:200]}')
for alias in (['--json'], ['--non-interactive']):
    plan(('final', 'alias answer'))
    rc, out, err = run(*alias, '--session', 'math', 'Again?')
    try:
        data = json.loads(out)
    except Exception:
        data = {}
    check(f'walnut {alias[0]} does the same as walnut run', rc == 0 and data.get('answer') == 'alias answer' and data.get('session') == 'math' and data.get('turn', 0) > turn_first, f'rc={rc} out={out[:200]!r} err={err.strip()[:200]}')
    turn_first = data.get('turn', turn_first)
plan(('exec', 'sql', 'SELECT 1 AS probe'), ('final', 'done after one call'))
rc, out, err = run('run', '--session', 'steps', 'Run one query')
data = json.loads(out) if out.startswith('{') else {}
check('a tool call and then the answer', rc == 0 and data.get('answer') == 'done after one call' and data.get('usage', {}).get('calls') == 3, f'rc={rc} out={out[:300]!r} err={err.strip()[:200]}')
rows = journal('steps')
print('  journal kinds:', [k for k, _ in rows])
check('the journal holds the call and its result', [k for k, _ in rows if k not in ('system', 'decision')] == ['user', 'context', 'route', 'model', 'result', 'model', 'end'], [k for k, _ in rows])
rc, out, err = run('log', 'agent-steps')
check('walnut log agent-steps reads the transcript', rc == 0 and 'probe' in out and 'done after one call' in out, f'rc={rc} out={out[:200]!r} err={err.strip()[:200]}')
rc, out, err = run('log', 'steps')
print('  log steps (without the prefix): rc', rc, out[:80].strip().replace('\n', ' | '), err[:120].strip())

section('Continue a conversation')
plan(('final', 'three largest'))
rc, out, err = run('run', '--session', 'report', 'Find the three largest expenses in input_1_1.')
first = json.loads(out) if out.startswith('{') else {}
plan(('final', 'from standard input'))
rc, out, err = run('run', '--session', 'report', '-', stdin='Which of them are recurring?\n')
second = json.loads(out) if out.startswith('{') else {}
check('a prompt from standard input with -', rc == 0 and second.get('answer') == 'from standard input' and second.get('turn', 0) > first.get('turn', 0), f'rc={rc} out={out[:200]!r} err={err.strip()[:200]}')
plan(('final', 'stdin without a dash'))
rc, out, err = run('run', '--session', 'report', stdin='And now?\n')
third = json.loads(out) if out.startswith('{') else {}
check('standard input without a prompt argument', rc == 0 and third.get('answer') == 'stdin without a dash' and third.get('turn', 0) > second.get('turn', 0), f'rc={rc} out={out[:200]!r} err={err.strip()[:200]}')
plan(('exec', 'sql', "INSERT INTO saved SELECT 1"), ('final', 'saved'))
rc, out, err = run('run', '--text', '--session', 'report', 'Save the result as a CSV file.')
check('--text with a continued session', rc == 0 and out == 'saved\n', f'rc={rc} out={out[:200]!r} err={err.strip()[:200]}')
rc, out, err = run('run', '--text', '--session', 'report', 'Save the result as a CSV file.')
check('a text run with an empty plan still ends', rc == 0, f'rc={rc} {err.strip()[:200]}')

section('Sessions without a name')
plan(('final', 'fresh'))
rc, out, err = run('run', 'What is the time?')
data = json.loads(out) if out.startswith('{') else {}
rc2, listed, err2 = run('sessions')
new_id = str(data.get('session'))
check('a run without --session returns a new ID of 32 hex characters', rc == 0 and data.get('status') == 'ok' and bool(re.fullmatch(r'[0-9a-f]{32}', new_id)), f'rc={rc} session={new_id!r} err={err.strip()[:200]}')
rc2, listed, err2 = run('sessions')
check('walnut sessions lists only conversations that a person started', rc2 == 0 and new_id not in listed, f'rc2={rc2} listed={listed!r}')
rc3, out3, err3 = run('log', 'agent-' + new_id)
check('the transcript is walnut log agent-ID', rc3 == 0 and 'fresh' in out3, f'rc3={rc3} out={out3[:120]!r} err={err3.strip()[:160]}')
plan(('final', 'continued by ID'))
rc4, out4, err4 = run('run', '--session', new_id, 'And now?')
check('the returned ID continues the conversation with --session', rc4 == 0 and json.loads(out4).get('answer') == 'continued by ID' and json.loads(out4).get('turn', 0) > data.get('turn', 0), f'rc4={rc4} out={out4[:200]!r} err={err4.strip()[:200]}')
plan(('final', 'asked once'))
rc, out, err = run('What is the time again?', stdin='')
print(f'  walnut "prompt": rc={rc} out={out[:200]!r} err={err.strip()[:200]!r}')
rc2, listed, err2 = run('sessions')
check('walnut "prompt" asks once in the latest conversation', rc == 0 and 'asked once' in out and listed.count('\n') == 2, f'rc={rc} out={out[:200]!r} listed={listed!r}')
print('  sessions after:', listed.strip()[:200].replace('\n', ' | '))
section('An agent session')
plan(('final', 'reviewed'))
rc, out, err = run('run', '--session', 'review', 'Check it')
data = json.loads(out) if out.startswith('{') else {}
rc2, out2, err2 = run('log', 'agent-review')
check('--session review is stored as agent-review', rc == 0 and 'reviewed' in out2, f'rc={rc} session={data.get("session")} rc2={rc2} out2={out2[:200]!r} err={err.strip()[:200]} {err2.strip()[:200]}')
print('  JSON session field:', data.get('session'), '| log agent-review rc:', rc2)
rc3, out3, err3 = run('log', 'review')
print('  log review rc:', rc3, out3[:120].strip().replace('\n', ' | '), err3[:120].strip())
plan(('final', 'direct again'))
plan(('final', 'continued with -c'))
rc, out, err = run('-c', 'And what else?', stdin='')
rc5, listed, err5 = run('sessions')
last_id = listed.strip().splitlines()[-1].split('\t')[0] if listed.strip() else ''
rows = [k for k, _ in journal(last_id)]
check('walnut -c continues the latest conversation of a person', rc == 0 and 'continued with -c' in out and rows.count('user') == 2, f'rc={rc} out={out[:160]!r} err={err.strip()[:160]!r} rows={rows} listed={listed!r}')
print(f'  walnut -c: rc={rc} out={out[:160]!r} err={err.strip()[:160]!r} session={last_id}')
plan(('final', 'new conversation'))
rc, out, err = run('--new', 'Start over', stdin='')
rc5, listed, err5 = run('sessions')
check('walnut --new starts a fresh conversation', rc == 0 and 'new conversation' in out and listed.count('\n') == 3, f'rc={rc} out={out[:160]!r} listed={listed!r}')
print(f'  walnut --new: rc={rc} out={out[:160]!r} err={err.strip()[:160]!r}')

section('Options')
other = WORK / 'other.db'
plan(('final', 'other workspace'))
rc, out, err = run('run', '--db', 'other.db', 'In another workspace?')
check('--db PATH uses another workspace file', rc == 0 and other.exists() and json.loads(out).get('answer') == 'other workspace', f'rc={rc} exists={other.exists()} err={err.strip()[:200]}')
long_id = 'a' * 57
plan()
rc, out, err = run('run', '--session', long_id, 'x')
check('a session ID of 57 characters is not valid', rc == 2, f'rc={rc} out={out[:120]!r} err={err.strip()[:200]}')
plan(('final', 'fifty-six'))
rc, out, err = run('run', '--session', 'a' * 56, 'x')
check('a session ID of 56 characters is valid', rc == 0, f'rc={rc} err={err.strip()[:200]}')
plan()
rc, out, err = run('run', '--session', 'bad name!', 'x')
check('a session ID with a space is not valid', rc == 2, f'rc={rc} err={err.strip()[:200]}')

section('Exit codes')
plan(('http', 500, 'always'))
rc, out, err = run('run', '--session', 'broken', 'Fail please', timeout=300)
check('a provider error stops the call with exit code 1', rc == 1, f'rc={rc} out={out[:200]!r} err={err.strip()[:300]}')
print(f'  provider 500: rc={rc} out={out[:200]!r} err={err.strip()[:300]!r}')
plan()
rc, out, err = run('run', '--session', 'math', '--resume')
check('--resume with no open turn gives exit code 2', rc == 2, f'rc={rc} out={out[:200]!r} err={err.strip()[:300]}')
print(f'  resume without an open turn: rc={rc} out={out[:200]!r} err={err.strip()[:300]!r}')
plan(('delay', 6), ('final', 'slow'))
slow = spawn('run', '--session', 'busy', 'Take your time')
time.sleep(2.5)
plan(('final', 'second'))
rc, out, err = run('run', '--session', 'busy', 'Me too')
slow_out, slow_err = slow.communicate(timeout=120)
check('a second call on a busy session gives exit code 4', rc == 4, f'rc={rc} out={out[:200]!r} err={err.strip()[:300]}')
print(f'  busy: rc={rc} out={out[:200]!r} err={err.strip()[:300]!r}')
print(f'  slow run: rc={slow.returncode} out={slow_out[:200]!r} err={slow_err[:200]!r}')
rc, out, err = run('run', '--session', 'busy', '--resume')
print(f'  resume after the slow run: rc={rc} out={out[:160]!r} err={err.strip()[:200]!r}')

pause_code = 'request("sleep_until", {"after": 900})'
plan(('exec', 'python', pause_code), ('final', 'continued'))
rc, out, err = run('run', '--session', 'paused', 'Pause this work')
data = json.loads(out) if out.startswith('{') else {}
check('a paused turn gives exit code 3 and status paused', rc == 3 and data.get('status') == 'paused' and data.get('answer') is None, f'rc={rc} out={out[:300]!r} err={err.strip()[:300]}')
print(f'  paused: rc={rc} out={out[:300]!r} err={err.strip()[:300]!r}')
rc, out, err = run('run', '--session', 'paused', '--resume')
print(f'  resume before the due time: rc={rc} out={out[:200]!r} err={err.strip()[:200]!r}')
check('resume before the due time does not finish the turn', rc != 0, f'rc={rc}')
rc, out, err = run('resume')
print(f'  walnut resume: rc={rc} out={out[:200]!r} err={err.strip()[:200]!r}')
c = sqlite3.connect(DB, timeout=60)
c.execute('PRAGMA busy_timeout=60000')
c.execute("UPDATE _wakeups SET due_at=unixepoch()-1")
c.commit()
c.close()
plan(('final', 'continued after the pause'))
rc, out, err = run('worker', '--once', timeout=120)
ends = [b for k, b in journal('agent-paused') if k == 'end']
check('the worker continues the due turn', len(ends) == 1 and 'continued after the pause' in ends[-1], f'worker rc={rc} ends={ends} err={err.strip()[:200]}')
print(f'  worker --once: rc={rc} out={out[:200]!r} err={err.strip()[:200]!r}')
plan(('delay', 40), ('final', 'late'))
proc = spawn('run', '--session', 'interrupt', 'Wait')
time.sleep(3)
proc.send_signal(signal.SIGINT)
try:
    out, err = proc.communicate(timeout=60)
    rc = proc.returncode
except subprocess.TimeoutExpired:
    proc.kill()
    out, err = proc.communicate()
    rc = 'killed'
check('an interrupt ends the call by signal 2, which a shell reports as 130', rc in (130, -2), f'rc={rc} out={out[:200]!r} err={err.strip()[:200]}')
print(f'  interrupt: rc={rc} out={out[:200]!r} err={err.strip()[:200]!r}')

section('Permissions in walnut run')
read = 'request("read_local", {"path": "examples/meeting-notes.txt"})'
first_line = (WORK / 'examples/meeting-notes.txt').read_text().splitlines()[0][:40]
for label, flags in (('without a flag', []), ('with --allow-local', ['--allow-local'])):
    plan(('exec', 'python', read), ('final', 'after the read'))
    rc, out, err = run('run', *flags, '--session', 'read-' + str(len(flags)), 'Read the notes')
    results = [b for k, b in journal('read-' + str(len(flags))) if k == 'result']
    ok_read = any(first_line in b for b in results)
    print(f'  {label}: rc={rc} result={[b[:220] for b in results]}')
    if flags:
        check('--allow-local lets the model read a local file', rc == 0 and ok_read, f'rc={rc} err={err.strip()[:200]}')
    else:
        check('without --allow-local the read is denied and names the flag', rc == 0 and not ok_read and any('allow-local' in b for b in results), f'rc={rc} results={results}')
command = 'request("command", {"argv": ["echo", "hello-from-command"]})'
plan(('exec', 'python', command), ('final', 'after the command'))
rc, out, err = run('run', '--allow-local', '--session', 'cmd-local', 'Run a command')
results = [b for k, b in journal('cmd-local') if k == 'result']
check('--allow-local does not permit a command', rc == 0 and not any('hello-from-command' in b for b in results), f'rc={rc} results={results}')
print('  command with --allow-local:', [b[:200] for b in results])
plan(('exec', 'python', command), ('final', 'after the command'))
rc, out, err = run('run', '--yolo', '--session', 'cmd-yolo', 'Run a command')
results = [b for k, b in journal('cmd-yolo') if k == 'result']
check('--yolo permits a command', rc == 0 and any('hello-from-command' in b for b in results), f'rc={rc} results={results}')
edit = 'request("edit_local", {"path": "notes/out.txt", "old": "", "new": "x"})'
plan(('exec', 'python', edit), ('final', 'after the edit'))
rc, out, err = run('run', '--allow-local', '--session', 'edit-local', 'Edit a file')
results = [b for k, b in journal('edit-local') if k == 'result']
check('--allow-local does not permit an edit', rc == 0 and not (WORK / 'notes/out.txt').exists(), f'rc={rc} results={results} exists={(WORK / "notes/out.txt").exists()}')
print('  edit with --allow-local:', [b[:200] for b in results])
for label, flags, session in (('without a grant', [], 'destructive_none'), ('with --allow-destructive', ['--allow-destructive'], 'destructive_yes')):
    plan(('exec', 'sql', f'CREATE TABLE {session}(x, y)'), ('exec', 'sql', f"INSERT INTO {session} VALUES (1, 'a'), (2, 'b')"), ('exec', 'sql', f'UPDATE {session} SET x=3 WHERE x=1'), ('exec', 'sql', f"DELETE FROM {session} WHERE x=2"), ('exec', 'sql', f'ALTER TABLE {session} DROP COLUMN y'), ('final', 'after the changes'))
    rc, out, err = run('run', *flags, '--session', session, 'Change data')
    results = [json.loads(b)['output'] for k, b in journal(session) if k == 'result']
    rcq, left, errq = run('sql', f'SELECT group_concat(x) FROM {session}')
    print(f'  changes {label}: {[r[:90] for r in results]} table={left.strip()!r}')
    if flags:
        check('--allow-destructive permits UPDATE, DELETE and a dropped column', rc == 0 and left.strip() == '3' and all(not r.startswith('error') for r in results), f'rc={rc} results={results} table={left!r}')
    else:
        check('without a grant UPDATE and DELETE get an undo, and a dropped column is refused', rc == 0 and any('allow-destructive' in r for r in results) and left.strip() == '3', f'rc={rc} results={results} table={left!r}')

section('Webhooks')
receivers = []


class Hook(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        n = int(self.headers.get('Content-Length', 0))
        body = self.rfile.read(n)
        receivers.append((self.path, dict(self.headers), body))
        self.send_response(200)
        self.send_header('Content-Length', '0')
        self.end_headers()


hook = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Hook)
threading.Thread(target=hook.serve_forever, daemon=True).start()
run('config', 'webhook_private', '1')
url = f'http://127.0.0.1:{hook.server_address[1]}/hook'
insert = "INSERT INTO outbox(kind,payload,key) VALUES('webhook', json_object('url', '" + url + "', 'method', 'POST', 'body', 'Report 42 is ready'), 'report-42')"
plan(('exec', 'sql', insert), ('final', 'queued'))
rc, out, err = run('run', '--allow-delivery', '--session', 'hook', 'Send the message')
c = ro()
pending = c.execute("SELECT status, count(*) FROM outbox GROUP BY status").fetchall()
c.close()
check('with --allow-delivery the model queues a webhook and walnut run leaves it', rc == 0 and not receivers and pending == [('pending', 1)], f'rc={rc} received={len(receivers)} outbox={pending} err={err.strip()[:200]}')
rc, out, err = run('deliver')
c = ro()
sent = c.execute("SELECT status, attempts FROM outbox").fetchall()
c.close()
check('walnut deliver sends the queued row once', rc == 0 and len(receivers) == 1 and sent == [('sent', 1)], f'rc={rc} out={out.strip()[:100]!r} received={len(receivers)} outbox={sent} err={err.strip()[:200]}')
headers = receivers[0][1] if receivers else {}
print('  received:', receivers[0][0] if receivers else None, {k.lower(): v for k, v in headers.items() if k.lower() in ('idempotency-key', 'content-type')}, receivers[0][2][:80] if receivers else '')
plan(('exec', 'sql', insert.replace('report-42', 'report-43')), ('final', 'queued without the grant'))
rc, out, err = run('run', '--session', 'hook2', 'Send the message')
c = ro()
count = c.execute("SELECT count(*) FROM outbox WHERE key LIKE 'report-43%'").fetchone()[0]
c.close()
check('without --allow-delivery the model cannot queue a webhook', rc == 0 and count == 0, f'rc={rc} rows={count}')
hook.shutdown()

print('\nquestion shapes that Luna received:', STATE['questions'][:12])
server.shutdown()
finish(RESULTS)
