#!/usr/bin/env python3
import os
import re
import select
import signal
import sys
import time

from lab import STATE, Chat, Lab, finish, server

BIN = sys.argv[1]
RESULTS = []
SPIN = '⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏'


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


def section(title):
    print(f'\n=== {title}')


def plain(text):
    out = []
    for line in text.replace('\r', '').splitlines():
        line = re.sub('[' + SPIN + r']\s*(Thinking|Working)[^|]*?·\s*[\d.]+s\s*', ' ', line).strip()
        if line:
            out.append(line)
    return out


def show(title, text, keep=8):
    print(f'--- {title}')
    for line in plain(text)[-keep:]:
        print('   ', line[:200])


def watch(chat, seconds, quiet=1.5):
    start = last = time.time()
    buf = ''
    done = False
    while time.time() - start < seconds and not done:
        ready, _, _ = select.select([chat.master], [], [], 0.2)
        if ready:
            try:
                data = os.read(chat.master, 65536)
            except OSError:
                break
            if not data:
                break
            buf += chat.clean(data.decode('utf-8', 'replace'))
            last = time.time()
        elif time.time() - last > quiet:
            done = True
    return buf


lab = Lab(BIN, 'work6')
lab.run('config', 'lease', '10')
(lab.work / 'resume.txt').write_text('hello\n')
read = ('exec', 'python', 'request("read_local", {"path": "examples/meeting-notes.txt"})')
command = ('exec', 'python', 'request("command", {"argv": ["echo", "hello-resume"]})')
edit = ('exec', 'python', 'request("edit_local", {"path": "resume.txt", "old": "hello", "new": "goodbye"})')
DENIED = 'error: start chat with walnut --allow-local'
CONTENT = 'STUDIO ORAH'
INTERRUPTED = 'Interrupted · press Ctrl+C again within 2 seconds to exit · /resume for unfinished work'


def start(*flags):
    c = Chat(lab, *flags)
    c.read_until(r'›', 20)
    c.take()
    return c


def ends():
    return lab.query("SELECT count(*) FROM _log WHERE kind='end'")[0][0]


def last_result():
    row = lab.query("SELECT body FROM _log WHERE kind='result' ORDER BY id DESC LIMIT 1")
    return row[0][0] if row else ''


def file_text():
    return (lab.work / 'resume.txt').read_text()


def open_turn(chat, prompt, plan, left, sig):
    STATE['plan'] = list(plan)
    STATE['delay'] = 12
    STATE['delay_left'] = left
    chat.send(prompt)
    until = time.time() + 30
    while len(STATE['plan']) >= left and time.time() < until:
        time.sleep(0.1)
    time.sleep(0.5)
    chat.proc.send_signal(sig)
    STATE['delay'] = 0


try:
    section('The banner at the next start')
    STATE['plan'] = [('final', 'The time is noon.')]
    c = start()
    c.send('What is the time?')
    raw = watch(c, 60)
    check('a turn ends with the answer of the model', 'The time is noon.' in plain(raw) and ends() == 1, raw[-300:])
    c.close()
    c = Chat(lab)
    c.read_until(r'›', 20)
    banner = c.take()
    show('banner after a finished turn', banner, 8)
    check('the banner shows the last question and the last reply', 'Continuing chat · you asked   What is the time?' in banner and 'Last reply   The time is noon.' in banner, banner)
    check('a finished turn shows no line about unfinished work', 'Unfinished' not in banner, banner)

    section('An interrupt in the same chat')
    before = ends()
    open_turn(c, 'Read the notes, then wait.', [('exec', 'sql', 'SELECT 1 AS one'), read, ('final', 'done')], 2, signal.SIGINT)
    t0 = time.time()
    raw = watch(c, 40, quiet=2.0)
    check('Ctrl+C stops a turn and names the two ways to continue', INTERRUPTED in plain(raw) and time.time() - t0 < 6, raw[-400:])
    check('an interrupted turn has no end row', ends() == before)
    c.send('Another question.')
    raw = watch(c, 20)
    check('a new message does not run while a turn is open', 'Use /resume for unfinished work or /new for a fresh chat.' in plain(raw) and ends() == before, raw[-300:])
    STATE['plan'] = [read, ('final', 'The resumed turn read the notes.')]
    c.send('/resume')
    raw = watch(c, 60, quiet=2.5)
    show('/resume in the same chat, no grant before', raw, 9)
    check('/resume in the same chat asks before the first read of a local file', 'Read files in' in raw, raw[-300:])
    c.send('y')
    raw = watch(c, 120)
    check('after y the resumed turn reads the file and answers', 'The resumed turn read the notes.' in raw and CONTENT in last_result(), raw[-300:])
    before = ends()
    open_turn(c, 'Read the notes again, then wait.', [('exec', 'sql', 'SELECT 2 AS two'), read, ('final', 'done again')], 2, signal.SIGINT)
    raw = watch(c, 40, quiet=2.0)
    check('a second interrupt stops the turn again', INTERRUPTED in plain(raw) and ends() == before, raw[-300:])
    STATE['plan'] = [read, ('final', 'The resumed turn read the notes again.')]
    c.send('/resume')
    raw = watch(c, 60, quiet=2.5)
    check('/resume in the same chat needs no new question when the conversation has the grant', 'Read files in' not in raw and 'The resumed turn read the notes again.' in raw and CONTENT in last_result(), raw[-300:])

    section('Two interrupts and a restart')
    STATE['plan'] = [('final', 'late')]
    STATE['delay'] = 12
    STATE['delay_left'] = 1
    c.send('Wait.')
    time.sleep(2)
    c.proc.send_signal(signal.SIGINT)
    time.sleep(0.5)
    c.proc.send_signal(signal.SIGINT)
    rc = c.proc.wait(30)
    STATE['delay'] = 0
    os.close(c.master)
    check('a second Ctrl+C within two seconds leaves the chat with exit code 0', rc == 0, f'rc={rc}')
    c = Chat(lab)
    c.read_until(r'›', 20)
    banner = c.take()
    show('banner with an open turn', banner, 8)
    check('the banner names an open turn in two lines', 'Continuing chat · you asked   Wait.' in banner and 'Unfinished turn · /resume to continue' in banner and 'Unfinished work · /resume to continue' in banner and 'Last reply' not in banner, banner)
    before = ends()
    STATE['plan'] = [('final', 'The wait is over.')]
    c.send('/resume')
    raw = watch(c, 60, quiet=2.0)
    check('/resume continues an interrupted turn after a restart', 'The wait is over.' in raw and ends() == before + 1, raw[-300:])
    c.close()

    section('A crash, the lease, and local files')
    c = start()
    before = ends()
    open_turn(c, 'Read the notes after a crash.', [('exec', 'sql', 'SELECT 3 AS three'), read, ('final', 'done')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    check('a kill during a model call leaves the turn open', ends() == before)
    c = start()
    STATE['plan'] = [read, ('final', 'The resumed turn read the notes.')]
    c.send('/resume')
    raw = watch(c, 30, quiet=2.0)
    show('/resume after a crash, in the original folder', raw, 6)
    check('/resume after a crash takes the turn over and asks before the first read of a local file', 'session busy' not in plain(raw) and 'Read files in' in raw and ends() == before, raw[-300:])
    c.send('y')
    raw = watch(c, 60, quiet=2.5)
    check('after y the resumed turn reads the file and answers', 'The resumed turn read the notes.' in raw and CONTENT in last_result() and ends() == before + 1, raw[-300:])
    STATE['plan'] = [read, ('final', 'A new turn read the notes.')]
    c.send('Read the notes in a new turn.')
    raw = watch(c, 60, quiet=2.5)
    check('a new turn after the resumed turn needs no new question', 'Read files in' not in raw and 'A new turn read the notes.' in raw and CONTENT in last_result(), raw[-300:])
    c.close()
    c = start()
    before = ends()
    STATE['plan'] = [('exec', 'sql', 'SELECT 7 AS seven'), ('final', 'The owner finished.')]
    STATE['delay'] = 12
    STATE['delay_left'] = 1
    c.send('Wait for the model.')
    time.sleep(2)
    c2 = start()
    c2.send('/resume')
    raw = watch(c2, 20, quiet=2.0)
    show('/resume while another process holds the lease', raw, 3)
    check('/resume answers session busy with the lease time while another process holds the session', any('session busy · lease ends in' in line for line in plain(raw)) and ends() == before, raw[-300:])
    rc1, out1, err1 = lab.run('resume', timeout=60)
    print(f'  walnut resume during the lease of a live process: rc={rc1} out={out1.strip()[:120]!r} err={err1.strip()[:160]!r}')
    check('walnut resume during the lease of a live process exits with code 3 and names the lease', rc1 == 3 and not out1.strip() and 'session busy · lease ends in' in err1 and ends() == before, f'rc={rc1} {out1!r} {err1!r}')
    c2.close()
    STATE['delay'] = 0
    raw = watch(c, 40, quiet=2.0)
    check('the process that holds the lease finishes its turn', 'The owner finished.' in raw and ends() == before + 1, raw[-300:])
    c.close()

    section('A command and an edit in a resumed turn')
    c = start()
    open_turn(c, 'Run a command after a crash.', [('exec', 'sql', 'SELECT 4 AS four'), command, ('final', 'after the command')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    c = start()
    STATE['plan'] = [command, ('final', 'after the command')]
    c.send('/resume')
    raw = watch(c, 30, quiet=2.0)
    show('a command in a resumed turn, no flag', raw, 6)
    check('a command in a resumed turn asks before it runs', 'Run in' in raw and 'echo hello-resume' in raw and 'y  Approve once' in raw, raw[-300:])
    c.send('Enter')
    time.sleep(0.3)
    raw = watch(c, 60, quiet=2.5)
    check('Enter declines the command in the resumed turn', 'after the command' in raw and last_result().endswith('"output":"error: command declined"}'), last_result()[:300])
    c.close()
    c = start()
    open_turn(c, 'Run a command after a second crash.', [('exec', 'sql', 'SELECT 4 AS four'), command, ('final', 'after the command')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    c = start()
    STATE['plan'] = [command, ('final', 'after the command')]
    c.send('/resume')
    raw = watch(c, 30, quiet=2.0)
    c.send('y')
    raw = watch(c, 60, quiet=2.5)
    check('y approves the command in the resumed turn', 'after the command' in raw and 'hello-resume' in last_result(), raw[-300:])
    c.close()
    c = start()
    open_turn(c, 'Change the file after a crash.', [('exec', 'sql', 'SELECT 5 AS five'), edit, ('final', 'after the edit')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    c = start()
    STATE['plan'] = [edit, ('final', 'after the edit')]
    c.send('/resume')
    raw = watch(c, 30, quiet=2.0)
    show('an edit in a resumed turn, no flag', raw, 6)
    check('an edit in a resumed turn asks before the first access of the folder', 'Read files in' in raw and 'y  Allow reads' in raw, raw[-300:])
    c.send('Enter')
    time.sleep(0.3)
    raw = watch(c, 60, quiet=2.5)
    check('Enter at the folder question declines the edit and the file does not change', 'after the edit' in raw and last_result().endswith('"output":"error: local access declined for this turn"}') and file_text() == 'hello\n', (last_result()[:200], file_text()))
    c.close()
    c = start()
    open_turn(c, 'Change the file after a second crash.', [('exec', 'sql', 'SELECT 5 AS five'), edit, ('final', 'after the edit')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    c = start()
    STATE['plan'] = [edit, ('final', 'after the edit')]
    c.send('/resume')
    raw = watch(c, 30, quiet=2.0)
    c.send('y')
    raw = watch(c, 30, quiet=2.0)
    show('an edit in a resumed turn after the folder question', raw, 6)
    check('reads do not approve an edit in the resumed turn', 'Write "resume.txt"' in raw and 'y  Approve once' in raw and file_text() == 'hello\n', raw[-300:])
    c.send('y')
    raw = watch(c, 60, quiet=2.5)
    check('y approves the edit in the resumed turn', 'after the edit' in raw and file_text() == 'goodbye\n', (raw[-200:], file_text()))
    c.close()
    (lab.work / 'resume.txt').write_text('hello\n')

    section('The local flag after a crash')
    c = start()
    before = ends()
    open_turn(c, 'Read the notes before a restart with the flag.', [('exec', 'sql', 'SELECT 8 AS eight'), read, ('final', 'done')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    c = start('--allow-local')
    STATE['plan'] = [read, ('final', 'The flag gave access.')]
    c.send('/resume')
    raw = watch(c, 60, quiet=2.5)
    show('/resume with --allow-local after a crash in a chat without the flag', raw, 6)
    check('a restart with --allow-local gives a resumed turn local access without a question', 'Read files in' not in raw and 'The flag gave access.' in raw and CONTENT in last_result() and ends() == before + 1, (raw[-300:], last_result()[:120]))
    c.close()
    c = start('--allow-local')
    before = ends()
    open_turn(c, 'Read the notes in a chat with the flag.', [('exec', 'sql', 'SELECT 9 AS nine'), read, ('final', 'done')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    c = start()
    STATE['plan'] = [read, ('final', 'Read-only after the answer.')]
    c.send('/resume')
    raw = watch(c, 30, quiet=2.0)
    show('/resume without the flag after a crash in a chat with the flag', raw, 6)
    check('a restart without the flag asks for read-only access in a turn that had the flag', 'Resume with read-only access to' in raw, raw[-300:])
    c.send('yes')
    raw = watch(c, 60, quiet=2.5)
    check('yes gives read-only access to the resumed turn', 'Read-only after the answer.' in raw and CONTENT in last_result() and ends() == before + 1, (raw[-300:], last_result()[:120]))
    c.close()

    section('The shell and a fresh chat')
    c = start()
    before = ends()
    open_turn(c, 'A turn for the shell.', [('exec', 'sql', 'SELECT 6 AS six'), ('final', 'done in the shell')], 2, signal.SIGKILL)
    c.proc.wait(30)
    os.close(c.master)
    rc1, out1, err1 = lab.run('resume', timeout=120)
    print(f'  walnut resume after a crash: rc={rc1} out={out1.strip()[:120]!r} err={err1.strip()[:160]!r}')
    check('walnut resume after a crash takes the turn over and prints the answer', rc1 == 0 and out1.strip() == 'done in the shell' and ends() == before + 1, f'rc={rc1} {out1!r} {err1!r}')
    rc2, out2, err2 = lab.run('resume', timeout=120)
    print(f'  walnut resume with no unfinished work: rc={rc2} out={out2.strip()[:120]!r} err={err2.strip()[:160]!r}')
    check('walnut resume with no unfinished work prints nothing and exits with code 0', rc2 == 0 and not out2.strip() and not err2.strip() and ends() == before + 1, f'rc={rc2} {out2!r} {err2!r}')
    c = start()
    c.send('/new')
    watch(c, 20)
    STATE['plan'] = [read, ('final', 'A fresh chat read the notes.')]
    c.send('Read the notes.')
    raw = watch(c, 60, quiet=2.5)
    check('/new starts a conversation that asks before the first read', 'Read files in' in raw, raw[-300:])
    c.send('y')
    raw = watch(c, 120)
    check('the fresh chat reads the file after y', 'A fresh chat read the notes.' in raw and CONTENT in last_result(), raw[-300:])
    c.close()

    finish(RESULTS)
finally:
    lab.close()
    server.shutdown()
