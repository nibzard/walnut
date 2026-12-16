#!/usr/bin/env python3
import os
import re
import sys

from lab import STATE, Chat, Lab, finish, server, show

BIN = sys.argv[1]
RESULTS = []


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


def section(title):
    print(f'\n=== {title}')


lab = Lab(BIN, 'work7')
(lab.work / 'notes').mkdir()
lab.run('sql', 'select 1')
FILE = lab.work / 'notes/hello.txt'
ECHO = ('exec', 'python', 'request("command", {"argv": ["echo", "hello-from-command"]})')
DATE = ('exec', 'python', 'request("command", {"argv": ["echo", "second-command"]})')
READ = ('exec', 'python', 'request("read_local", {"path": "examples/meeting-notes.txt"})')
EDIT = ('exec', 'python', 'request("edit_local", {"path": "notes/hello.txt", "old": "hello", "new": "goodbye"})')
CHOICES = ['y  Approve once', 'r  Skip · allow folder reads only for this chat', 'Enter a choice or press Enter to deny >']
SKIPPED = 'error: Skipped. Local files are read only for this chat. Use read_local and search_local. Do not retry commands or edits.'
DECLINED = 'error: command declined'
ECHO_OUT = 'Exit 0\\nhello-from-command\\n'
DATE_OUT = 'Exit 0\\nsecond-command\\n'


def start(*flags):
    c = Chat(lab, *flags)
    c.read_until(r'›', 20)
    c.take()
    return c


def fresh(c):
    c.send('/new')
    c.read_until(r'›\s*$', 15)
    c.take()


def last_result():
    row = lab.query("SELECT body FROM _log WHERE kind='result' ORDER BY id DESC LIMIT 1")
    return row[0][0] if row else ''


def has(text):
    return text in last_result()


def approvals():
    return lab.query("SELECT count(*) FROM _log WHERE kind='approved'")[0][0]


def done(c, timeout=90):
    c.read_until(r'›\s*$', timeout, quiet=2.0)
    return c.take()


def permissions(c):
    c.send('/permissions')
    c.read_until(r'›\s*$', 15)
    return c.take()


def ask(c, prompt, plan, marker=r'(.*)>', timeout=40):
    STATE['plan'] = list(plan)
    c.send(prompt)
    got = c.read_until(marker, timeout)
    return got, c.take()


try:
    section('A command in a default chat')
    c = start()
    got, out = ask(c, 'Run the echo command.', [ECHO, ('final', 'The command ran.')], r'deny >\s*$')
    check('a command before the folder question shows its description and two choices', got and f'Run in "{lab.work}"' in out and 'echo hello-from-command' in out
          and 'Full account access, including other folders and the network. Output goes to the model.' in out and all(x in out for x in CHOICES), out[-500:])
    before = approvals()
    c.send('y')
    out = done(c)
    check('y approves the command once', 'The command ran.' in out and has(ECHO_OUT) and approvals() == before + 1, f'{out[-300:]} {last_result()[:200]}')
    out = permissions(c)
    check('an approval once does not grant the reads of the folder', 'Local reads require approval for this chat.' in out, out[-300:])
    got, out = ask(c, 'Run the second command.', [DATE, ('final', 'The second command ran.')], r'deny >\s*$')
    check('the next command asks again with the same choices', got and 'echo second-command' in out and all(x in out for x in CHOICES), out[-500:])
    c.send('y')
    out = done(c)
    check('y approves the second command', has(DATE_OUT), last_result()[:200])
    before = approvals()
    ask(c, 'Run the third command.', [DATE, ('final', 'The third command ran.')], r'deny >\s*$')
    c.send('no')
    done(c)
    check('no declines the command', has(DECLINED) and approvals() == before, last_result()[:200])
    ask(c, 'Run the fourth command.', [DATE, ('final', 'The fourth command ran.')], r'deny >\s*$')
    c.send('yes')
    done(c)
    check('yes approves the command', has(DATE_OUT) and approvals() == before + 1, last_result()[:200])
    c.close()

    section('r at a prompt with a pending command')
    c = start()
    got, out = ask(c, 'Run the echo command.', [ECHO, ('final', 'done')])
    check('the prompt appears in a new conversation', got and all(x in out for x in CHOICES), out[-500:])
    c.send('r')
    out = done(c)
    check('r prints the line for read-only access', 'Local files · read only · /permissions ask to reset' in out, out[-300:])
    check('r skips the command and tells the model why', has(SKIPPED), last_result()[:240])
    got, out = ask(c, 'Read the notes.', [READ, ('final', 'The notes are read.')], timeout=20)
    check('a read after r needs no question and returns the file', not got and has('STUDIO ORAH'), f'{got} {last_result()[:120]}')
    out = permissions(c)
    check('/permissions shows the read-only access', 'local' in out and 'Local files · read only · edits and commands blocked' in out, out[-300:])
    c.close()

    section('Enter at a prompt with a pending command')
    c = start()
    fresh(c)
    got, out = ask(c, 'Run the echo command.', [ECHO, ('final', 'done')])
    check('the prompt appears after /new', got and all(x in out for x in CHOICES), out[-500:])
    os.write(c.master, b'\r')
    done(c)
    check('Enter declines the command', has(DECLINED), last_result()[:200])
    got, out = ask(c, 'Run the echo command again.', [ECHO, ('final', 'done again')])
    check('the next command asks again after Enter', got and all(x in out for x in CHOICES), out[-500:])
    c.close()

    section('An edit after the approval of the folder reads')
    FILE.write_text('hello\n')
    c = start()
    got, out = ask(c, 'Read the notes.', [READ, ('final', 'The notes are read.')], r'deny >\s*$')
    check('the folder question appears', got and 'Read files in' in out, out[-300:])
    c.send('y')
    done(c)
    got, out = ask(c, 'Replace hello with goodbye in notes/hello.txt.', [EDIT, ('final', 'The file is changed.')], r'deny >\s*$')
    check('an edit shows the file, the old text, the new text, and the two choices', got and f'Write "notes/hello.txt" in "{lab.work}"' in out and 'Replace "hello"' in out and 'With "goodbye"' in out and all(x in out for x in CHOICES), out[-500:])
    c.send('no')
    done(c)
    check('no declines the edit and the file does not change', has('error: edit declined') and FILE.read_text() == 'hello\n', last_result()[:200])
    ask(c, 'Replace hello with goodbye in notes/hello.txt again.', [EDIT, ('final', 'The file is changed.')], r'deny >\s*$')
    c.send('yes')
    done(c)
    check('yes approves the edit and the file changes', has('Saved notes/hello.txt') and FILE.read_text() == 'goodbye\n', last_result()[:200])
    c.close()

    section('With --review')
    FILE.write_text('hello\n')
    c = start('--review')
    got, out = ask(c, 'Read the notes.', [READ, ('final', 'The notes are read.')], r'deny >\s*$', timeout=20)
    check('--review reads a local file without a question', not got and has('STUDIO ORAH'), f'{got} {out[-300:]}')
    got, out = ask(c, 'Run the echo command.', [ECHO, ('final', 'done')], r'approve this action >\s*$')
    show('--review: the command prompt', out, 600)
    check('--review asks before a command with "Type yes to approve this action"', got and f'Run in "{lab.work}"' in out and 'echo hello-from-command' in out and 'Type yes to approve this action >' in out, out[-500:])
    c.send('y')
    done(c)
    check('y does not approve the command with --review', has(DECLINED), last_result()[:200])
    ask(c, 'Run the echo command again.', [ECHO, ('final', 'done again')], r'approve this action >\s*$')
    c.send('yes')
    done(c)
    check('yes approves the command with --review', has(ECHO_OUT), last_result()[:200])
    got, out = ask(c, 'Replace hello with goodbye in notes/hello.txt.', [EDIT, ('final', 'done')], r'approve this action >\s*$')
    show('--review: the edit prompt', out, 600)
    check('--review asks before an edit with "Type yes to approve this action"', got and 'Replace "hello"' in out and 'Type yes to approve this action >' in out, out[-500:])
    c.send('yes')
    done(c)
    check('yes approves the edit with --review', FILE.read_text() == 'goodbye\n' and has('Saved notes/hello.txt'), last_result()[:200])
    c.close()

    finish(RESULTS)
finally:
    lab.close()
    server.shutdown()
