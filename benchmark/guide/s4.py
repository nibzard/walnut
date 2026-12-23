#!/usr/bin/env python3
import atexit
import http.server
import json
import os
import pathlib
import pty
import re
import select
import shutil
import signal
import subprocess
import sys
import threading
import time

from lab import ROOT, SCRATCH, finish, prepare, private

BIN = str(pathlib.Path(sys.argv[1]).resolve())
WORK = SCRATCH / 'work4'
DB = WORK / 'guide.db'
STATE = {'plan': [], 'requests': []}
RESULTS = []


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
            kind, *rest = STATE['plan'].pop(0) if STATE['plan'] else ('final', 'the plan is empty')
            STATE['requests'].append((body.get('prompt_cache_key', ''), kind))
            if kind == 'final':
                output = [{'type': 'message', 'role': 'assistant', 'content': [{'type': 'output_text', 'text': rest[0]}]}]
            else:
                output = [{'type': 'function_call', 'call_id': f"call-{len(STATE['requests'])}", 'name': 'exec',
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
        self.wfile.write(data)


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Provider)
PORT = server.server_address[1]
threading.Thread(target=server.serve_forever, daemon=True).start()

prepare()
WORK.mkdir(mode=0o700)
shutil.copytree(ROOT / 'examples', WORK / 'examples')

env = private(DB, PORT, TERM='xterm-256color', COLUMNS='100', LINES='40')
subprocess.run([BIN, 'sql', 'select 1'], env=env, cwd=str(WORK), stdin=subprocess.DEVNULL, capture_output=True, timeout=60, check=True)
master, slave = pty.openpty()
import fcntl, struct, termios
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 40, 100, 0, 0))
proc = subprocess.Popen([BIN], env=env, cwd=str(WORK), stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
os.close(slave)


def stop():
    if proc.poll() is None:
        proc.kill()
        proc.communicate()


atexit.register(stop)
RAW = {'text': ''}


def clean(text):
    text = re.sub(r'\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)', '', text)
    text = re.sub(r'\x1b\[[0-9;?]*[a-zA-Z]', '', text)
    text = re.sub(r'\x1b[()][0-9A-B]', '', text)
    text = re.sub(r'\x1b[=>]', '', text)
    return text.replace('\r', '')


def read_until(pattern, timeout=20, quiet=1.2):
    start = time.time()
    last = time.time()
    while time.time() - start < timeout:
        ready, _, _ = select.select([master], [], [], 0.1)
        if ready:
            try:
                data = os.read(master, 65536)
            except OSError:
                break
            if not data:
                break
            RAW['text'] += clean(data.decode('utf-8', 'replace'))
            last = time.time()
        elif re.search(pattern, RAW['text']) and time.time() - last > quiet:
            return True
        elif time.time() - last > 6:
            return False
    return bool(re.search(pattern, RAW['text']))


def send(line, enter=True):
    for ch in line:
        os.write(master, ch.encode())
        time.sleep(0.03)
    time.sleep(0.5)
    if enter:
        os.write(master, b'\r')
        time.sleep(0.3)


def take():
    out, RAW['text'] = RAW['text'], ''
    return out


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


def show(title, text, limit=1400):
    lines = [line.rstrip() for line in text.splitlines() if line.strip()]
    print(f'--- {title}')
    print('\n'.join(line[:160] for line in lines[:60])[:limit])


read_until(r'›', 20)
banner = take()
show('banner at start', banner, 900)
check('banner shows the model and the effort', bool(re.search(r'gpt-6\.2-sol · effort auto', banner)), banner[-300:])
check('banner shows the session ID and the workspace path', bool(re.search(r'[0-9]{8}-[0-9]{6}-[0-9a-z]{4}\s*·', banner)) and str(DB) in banner, banner[-300:])
check('banner shows the local access level', 'Local access · ask first · /permissions read for read-only access' in banner, banner[-300:])
check('banner lists the keys and commands', all(w in banner for w in ['/  commands', '/new  fresh chat', 'Tab  complete', 'Ctrl+D  exit']), banner[-300:])
session_id = (re.search(r'([0-9]{8}-[0-9]{6}-[0-9a-z]{4})\s*·', banner) or [None, None])[1]
print('  session:', session_id)

send('/attach examples/expenses.csv')
read_until(r'›\s*$', 30)
out = take()
show('/attach', out, 500)
check('/attach saves the file and loads the sheet', 'input_1_1' in out, out[-400:])
for command, expect, name in [
    ('/fs', '/expenses.csv', 'the files of /workspace'),
    ('/artifacts', 'expenses.csv', 'the saved files'),
    ('/permissions', 'Local reads require approval', 'the active permissions'),
    ('/clock', 'UTC', 'local time, UTC, and Unix time'),
]:
    send(command)
    read_until(r'›\s*$', 15)
    out = take()
    show(command, out, 600)
    check(f'{command} shows {name}', expect in out, out[-300:])

send('usage', enter=False)
read_until(r'›\s*$', 15)
os.write(master, b'\r')
read_until(r'›\s*$', 15)
raw = take()
show('usage without the slash', raw, 400)
check('a command without the slash gets a suggestion', 'Did you mean /usage?' in raw and 'Enter runs it' in raw and 'delete the slash to send text' in raw, raw[-300:])
os.write(master, b'\r')
read_until(r'›\s*$', 15)
out = take()
show('after the second Enter', out, 300)
check('Enter again runs the suggested command', 'No results yet.' in out, out[-300:])

STATE['plan'] = [('final', 'The time is noon.')]
send('What is the time?')
read_until(r'›\s*$', 60, quiet=2.0)
out = take()
show('a short answer', out, 600)
check('the answer and the footer with calls and tokens', 'The time is noon.' in out and bool(re.search(r'\d+ agents · \d+ calls · [\d,]+ tokens · [\d,]+ cached · [\d,]+ uncached', out)), out[-400:])
send('/usage')
read_until(r'›\s*$', 15)
out = take()
show('/usage after an answer', out, 600)
check('/usage shows the totals of the conversation', all(h in out for h in ['Model', 'Calls', 'Input', 'Cached', 'Output', 'Seconds']), out[-400:])

STATE['plan'] = [('exec', 'python', 'request("read_local", {"path": "examples/meeting-notes.txt"})'), ('final', 'I read the notes.')]
first_line = (WORK / 'examples/meeting-notes.txt').read_text().splitlines()[0][:30]
STATE['plan'] = [('exec', 'python', 'request("read_local", {"path": "examples/meeting-notes.txt"})'), ('final', 'I read the notes.')]
send('Read examples/meeting-notes.txt and tell me the first line.')
got_prompt = read_until(r'yolo\] >\s*$', 40)
out = take()
show('the approval question', out, 700)
check('Walnut asks before the first read of a local file', got_prompt and 'Read files in' in out and str(WORK) in out, out[-400:])
check('the question offers read only and allow reads', 'r  Read only · block edits and commands' in out and 'y  Allow reads · ask for edits and commands' in out, out[-400:])
check('the question names the journal', 'Excerpts go to the model and journal.' in out, out[-400:])
send('y')
read_until(r'›\s*$', 90, quiet=2.0)
out = take()
show('the answer after the approval', out, 600)
check('after y the model reads the file and answers', 'I read the notes.' in out, out[-400:])
send('/permissions')
read_until(r'›\s*$', 15)
out = take()
show('/permissions after the approval', out, 500)
check('/permissions shows the approved folder', 'Local folder' in out and str(WORK) in out, out[-300:])

STATE['plan'] = [('final', 'The notes say hello.')]
send('Read it again, please')
got_prompt = read_until(r'yolo\] >\s*$', 40)
out = take()
check('the second read needs no new approval', not got_prompt and 'The notes say hello.' in out, out[-400:])

send('/history')
read_until(r'›\s*$', 15)
show('/history', take(), 500)

os.write(master, b'\x04')
try:
    out, err = proc.communicate(timeout=30)
except subprocess.TimeoutExpired:
    proc.kill()
    proc.communicate()
    out = err = b''
rest = clean(os.read(master, 65536).decode('utf-8', 'replace')) if select.select([master], [], [], 2)[0] else ''
show('after Ctrl+D', rest, 300)
check('Ctrl+D leaves the chat', proc.returncode == 0, f'rc={proc.returncode}')

os.close(master)
rc = subprocess.run([BIN, 'log'], env=env, cwd=str(WORK), capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
check('walnut log without an ID shows the latest conversation of a person', rc.returncode == 0 and 'The time is noon.' in rc.stdout and 'I read the notes.' in rc.stdout, f'rc={rc.returncode} out={rc.stdout[:200]!r}')
rc3 = subprocess.run([BIN, 'sql', "SELECT count(*) FROM _log WHERE kind='result' AND body LIKE '%' || ?1 || '%'"], env=env, cwd=str(WORK), capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
c = __import__('sqlite3').connect(f'file:{DB}?mode=ro', uri=True)
hits = c.execute("SELECT count(*) FROM _log WHERE kind='result' AND body LIKE ?", ['%' + first_line + '%']).fetchone()[0]
c.close()
check('the journal holds the content of the approved read', hits == 1, f'hits={hits}')
rc2 = subprocess.run([BIN, 'sessions'], env=env, cwd=str(WORK), capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
print('  walnut sessions:', rc2.stdout.strip()[:200].replace('\n', ' | '))

print('\nprovider requests:', STATE['requests'])
server.shutdown()
finish(RESULTS)
