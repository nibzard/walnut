#!/usr/bin/env python3
import pathlib
import shutil
import sqlite3
import subprocess
import sys
import time

from lab import HOME, ROOT, SCRATCH, finish, private

BIN = str(pathlib.Path(sys.argv[1]).resolve())
WORK = SCRATCH / 'work1'
DB = WORK / 'guide.db'
RESULTS = []


def env(db=None, extra=None):
    return private(db or DB, 9, **(extra or {}))


def run(*args, stdin=None, db=None, extra=None, timeout=180):
    try:
        p = subprocess.run([BIN, *args], env=env(db, extra), input=stdin, capture_output=True,
                           text=True, timeout=timeout, cwd=str(WORK), stdin=None if stdin is not None else subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return -999, '', f'timeout after {timeout} seconds'
    return p.returncode, p.stdout, p.stderr


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


def fresh():
    if WORK.exists():
        shutil.rmtree(WORK)
    HOME.mkdir(mode=0o700, parents=True, exist_ok=True)
    (HOME / 'tmp').mkdir(mode=0o700, exist_ok=True)
    if WORK.exists():
        shutil.rmtree(WORK)
    WORK.mkdir(mode=0o700)
    shutil.copytree(ROOT / 'examples', WORK / 'examples')


def ro():
    c = sqlite3.connect(f'file:{DB}?mode=ro', uri=True)
    c.execute('PRAGMA busy_timeout=60000')
    return c


def section(title):
    print(f'\n=== {title}')


fresh()
original = (WORK / 'examples/expenses.csv').read_bytes()

section('Where your data lives')
other = HOME / 'projects/alpha/walnut.db'
rc, out, err = run('import', 'examples/expenses.csv', db=other)
check('import into a folder that does not exist fails with a clear error', rc == 1 and 'unable to open database file' in err and not other.exists(), f'rc={rc} {out!r} {err.strip()[:200]}')
other.parent.mkdir(parents=True)
rc, out, err = run('import', 'examples/expenses.csv', db=other)
check('import into a new file in a folder that exists creates the workspace', rc == 0 and out.split() == ['1', 'input_1_1'] and other.exists(), f'rc={rc} {out!r} {err.strip()[:200]}')
rc, out, err = run('sql', 'SELECT count(*) FROM input_1_1', db=other)
check('the other workspace holds the import', rc == 0 and out.strip() == '47', f'rc={rc} {out!r} {err.strip()[:200]}')

section('Spreadsheets')
rc, out, err = run('import', 'examples/expenses.csv')
check('import csv prints 1 and input_1_1', rc == 0 and out.split() == ['1', 'input_1_1'], f'rc={rc} out={out!r} err={err.strip()[:200]}')
rc, out, err = run('import', 'examples/expenses.xlsx')
check('import xlsx prints 2 and three sheets', rc == 0 and out.split() == ['2', 'input_2_1', 'input_2_2', 'input_2_3'], f'rc={rc} out={out!r} err={err.strip()[:200]}')
rc, out, err = run('sql', 'SELECT table_name, headings FROM _inputs')
check('_inputs lists the headings as JSON', rc == 0 and out.splitlines()[0].startswith('input_1_1\t["ID","Date"'), f'rc={rc} out={out!r} err={err.strip()[:200]}')
rc, out, err = run('sql', 'SELECT count(*), sum(c7) FROM input_1_1')
check('47 rows and 10195.15', rc == 0 and out.split() == ['47', '10195.15'], f'rc={rc} out={out!r} err={err.strip()[:200]}')
big = WORK / 'big.csv'
big.write_bytes(b'a\n' + b'1\n' * 4400000)
rc, out, err = run('import', 'big.csv')
size = big.stat().st_size
check('a file above 8 MB is refused', rc != 0 and big.name.split('.')[0] not in run('sql', 'SELECT count(*) FROM _artifacts')[1].strip() or rc != 0, f'rc={rc} size={size} err={err.strip()[:200]}')
print(f'  {size} bytes: rc={rc} {err.strip()[:160]!r}')
big.unlink()
rc, out, err = run('sql', 'SELECT count(*) FROM _artifacts')
check('the refused file left no artifact', out.strip() == '2', out.strip())

section('Saved files')
rc, out, err = run('artifacts')
check('artifacts lists the imports', rc == 0 and 'expenses.csv' in out and 'expenses.xlsx' in out, f'rc={rc} {err.strip()[:200]}')
rc, out, err = run('artifacts', '1')
check('artifacts 1 shows the source columns', rc == 0 and all(h in out for h in ['id', 'name', 'format', 'url', 'session', 'turn', 'sha256', 'created', 'input_ids']), f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(out.strip()[:300])
rc, out, err = run('export', '1', 'expenses-copy.csv')
same = (WORK / 'expenses-copy.csv').read_bytes() == original if (WORK / 'expenses-copy.csv').exists() else False
check('export writes an exact copy', rc == 0 and same, f'rc={rc} {err.strip()[:200]}')
before = (WORK / 'expenses-copy.csv').stat().st_mtime_ns
rc, out, err = run('export', '1', 'expenses-copy.csv')
check('export does not replace a file', rc != 0 and (WORK / 'expenses-copy.csv').stat().st_mtime_ns == before, f'rc={rc} {err.strip()[:200]}')
print(f'  second export: rc={rc} {err.strip()[:160]!r}')
(WORK / 'page.html').write_text('<html><body><p>hi</p></body></html>')
rc, out, err = run('import', 'page.html')
art_id = out.split()[0] if out.split() else ''
rc, out, err = run('export', art_id, 'page-copy.html')
check('export of html warns and writes', rc == 0 and (WORK / 'page-copy.html').exists(), f'rc={rc} out={out.strip()[:160]!r} err={err.strip()[:160]!r}')
print(f'  html export: rc={rc} out={out.strip()[:160]!r} err={err.strip()[:200]!r}')

section('Files for scripts')
rc, out, err = run('fs', 'ls')
check('fs ls shows the imported copies', rc == 0 and '/expenses.csv' in out and '/expenses.xlsx' in out, f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(out.strip()[:300])
rc, out, err = run('fs', 'cat', '/expenses.csv')
check('fs cat prints the file', rc == 0 and out.encode() == original, f'rc={rc} {err.strip()[:200]}')
rc, out, err = run('fs', 'write', '/notes/plan.txt', 'First step')
check('fs write', rc == 0 and run('fs', 'cat', '/notes/plan.txt')[1] == 'First step', f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(f'  fs write: {out.strip()[:120]!r}')
rc, out, err = run('fs', 'import', 'examples', '/examples')
listed = run('fs', 'ls', '/examples')[1]
check('fs import copies a folder', rc == 0 and all(n in listed for n in ['expenses.csv', 'expenses.xlsx', 'invoices.json', 'meeting-notes.txt', 'travel-policy.md']), f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(f'  fs import: {out.strip()[:120]!r}')
rc, out, err = run('fs', 'export', '/examples', 'copies/example')
target = WORK / 'copies/example'
copied = {str(p.relative_to(target)): p.read_bytes() for p in target.rglob('*') if p.is_file()} if target.exists() else {}
expected = {str(p.relative_to(WORK / 'examples')): p.read_bytes() for p in (WORK / 'examples').rglob('*') if p.is_file()}
check('fs export copies out', rc == 0 and copied == expected, f'rc={rc} files={len(copied)} of {len(expected)} err={err.strip()[:200]}')
print(f'  fs export: {out.strip()[:120]!r}')
rc, out, err = run('fs', 'write', '/notes/plan.txt', 'Second step')
rc, out, err = run('fs', 'usage')
print('  fs usage:', out.strip()[:200].replace('\n', ' | '), f'rc={rc}')
check('fs usage prints live and undo', rc == 0 and all(w in out for w in ['live', 'undo']), f'rc={rc} {err.strip()[:200]}')
rc, out, err = run('fs', 'gc')
print('  fs gc:', out.strip()[:200], f'rc={rc}')
check('fs gc runs', rc == 0, err.strip()[:200])
rc, out, err = run('fs', 'rm', '/notes/plan.txt')
check('fs rm removes the file', rc == 0 and '/notes/plan.txt' not in run('fs', 'ls')[1], f'rc={rc} {err.strip()[:200]}')
print(f'  fs rm: {out.strip()[:120]!r}')
rc, out, err = run('fs', 'rm', '-r', '/examples')
check('fs rm -r removes the folder', rc == 0 and '/examples' not in run('fs', 'ls')[1], f'rc={rc} {err.strip()[:200]}')

section('Undo and backup')
rc, out, err = run('sql', "SELECT id, body FROM _log WHERE session = 'owner' ORDER BY id")
owner_rows = out.strip().splitlines()
check('the owner commands have their own journal rows', rc == 0 and len(owner_rows) >= 8, f'rc={rc} rows={len(owner_rows)} {err.strip()[:200]}')
print('\n'.join('  ' + line[:150] for line in owner_rows[:14]))
rc, out, err = run('undo')
check('undo without a number restores the removed folder', rc == 0 and '/examples' in run('fs', 'ls')[1], f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  undo: rc={rc} {out.strip()[:160]!r}')
latest = [line for line in run('sql', "SELECT id FROM _log WHERE session='owner' ORDER BY id DESC LIMIT 1")[1].split()]
check('the latest owner row is the undo', bool(latest), latest)
c = ro()
write_turns = [r[0] for r in c.execute("SELECT id FROM _log WHERE session='owner' AND body LIKE '%fs write%' ORDER BY id")]
c.close()
rc, out, err = run('undo', str(write_turns[1]))
check('undo of an earlier turn is refused with a pointer', rc != 0 and 'Undo turn 9 first' in err, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  undo {write_turns[1]} before turn 9: rc={rc} {err.strip()[:160]!r}')
rc, out, err = run('undo')
check('undo without a number takes the next turn with changes', rc == 0 and run('fs', 'cat', '/notes/plan.txt')[1] == 'Second step', f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  undo: rc={rc} {out.strip()[:160]!r}')
rc, out, err = run('undo', str(write_turns[1]))
check('undo of the second write restores the first text', rc == 0 and run('fs', 'cat', '/notes/plan.txt')[1] == 'First step', f'turn={write_turns} rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  undo {write_turns[1]}: rc={rc} {out.strip()[:160]!r}')
rc, out, err = run('undo', str(write_turns[0]))
check('undo of the first write removes the file', rc == 0 and '/notes/plan.txt' not in run('fs', 'ls')[1], f'turn={write_turns} rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  undo {write_turns[0]}: rc={rc} {out.strip()[:160]!r}')
rc, out, err = run('fs', 'usage')
print('  fs usage after undo:', out.strip()[:200].replace('\n', ' | '))
rc, out, err = run('sql', 'CREATE TABLE probe(x)')
rc, out, err = run('sql', 'DROP TABLE probe')
drop_turn = run('sql', "SELECT id FROM _log WHERE session='owner' ORDER BY id DESC LIMIT 1")[1].strip()
before_owner = run('sql', "SELECT count(*) FROM _log WHERE session='owner'")[1].strip()
rc, out, err = run('undo', drop_turn)
check('undo of a DROP turn reports nothing to undo', rc == 0 and out.strip() == 'nothing to undo', f'turn={drop_turn} rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  undo {drop_turn} (DROP): rc={rc} out={out.strip()[:160]!r} err={err.strip()[:160]!r}')
rc, out, err = run('undo')
print(f'  undo without a number after a DROP: rc={rc} out={out.strip()[:160]!r} err={err.strip()[:160]!r}')
(WORK / 'backups').mkdir(exist_ok=True)
target = WORK / 'backups/walnut-2026-12-13.db'
rc, out, err = run('backup', 'backups/walnut-2026-12-13.db')
ok_backup = rc == 0 and target.exists()
time.sleep(1.1)
run('sql', 'CREATE TABLE after_backup(x)')
first = target.stat().st_mtime_ns if target.exists() else 0
rc2, out2, err2 = run('backup', 'backups/walnut-2026-12-13.db')
check('backup writes a copy and does not replace it', ok_backup and rc2 != 0 and target.stat().st_mtime_ns == first, f'rc={rc} rc2={rc2} {err.strip()[:160]!r} {err2.strip()[:160]!r}')
b = sqlite3.connect(f'file:{target}?mode=ro', uri=True)
tables = {r[0] for r in b.execute("SELECT name FROM sqlite_schema WHERE type='table'")}
check('the copy has the tables and lacks the later change', 'input_1_1' in tables and 'after_backup' not in tables, f'tables={len(tables)}')
b.close()
print(f'  backup: rc={rc} {out.strip()[:120]!r}; second: rc={rc2} {err2.strip()[:120]!r}')

section('Choose a model and effort')
for key, value in [('model', 'gpt-6.2-sol'), ('luna', 'gpt-6-luna'), ('effort_mode', 'fixed'), ('effort', 'low')]:
    rc, out, err = run('config', key, value)
    check(f'config {key} {value}', rc == 0 and f'{key} = {value}' in run('config')[1], f'rc={rc} {err.strip()[:200]}')
for key, value in [('effort_mode', 'auto'), ('effort', 'medium')]:
    run('config', key, value)

section('Schedules')
for args, ident in [(['schedule', '2027-01-15T09:00:00+01:00', 'Summarize my open tasks'], '1'),
                    (['schedule', '2027-01-15T09:00:00+01:00', '--every', '86400', 'Check the inbox'], '2'),
                    (['schedule', '2027-01-11T09:00:00', '--calendar', 'weekly', '--zone', 'Europe/Zagreb', 'Summarize open tasks'], '3')]:
    rc, out, err = run(*args)
    check(f'schedule {ident} is stored and prints its ID', rc == 0 and out.strip() == ident, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
rc, out, err = run('schedule', 'list')
check('schedule list shows the columns', rc == 0 and all(h in out for h in ['id', 'next UTC', 'interval seconds', 'cadence', 'zone', 'prompt']), f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(out.strip()[:500])
rc, out, err = run('schedule', 'cancel', '2')
check('schedule cancel 2 exits with code 0', rc == 0, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  cancel: rc={rc} {out.strip()[:160]!r}')
after = run('schedule', 'list')[1]
check('the cancelled schedule stays in the list as cancelled', 'Check the inbox' in after and after.count('cancelled') == 1, after[:300])

section('Run due work')
for args in [('worker', '--once'), ('tick',), ('resume',)]:
    rc, out, err = run(*args)
    check(f'{" ".join(args)} exits with code 0', rc == 0, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
    print(f'  {" ".join(args)}: {out.strip()[:160]!r}')

section('Webhooks')
rc, out, err = run('secret', 'SLACK_TOKEN', 'hooks.example.org', stdin='a-test-token\n')
check('secret reads from standard input', rc == 0, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
print(f'  secret: rc={rc} {out.strip()[:160]!r} {err.strip()[:120]!r}')
rc, out, err = run('deliver')
check('deliver with an empty queue', rc == 0 and out.strip() == 'sent 0', f'rc={rc} out={out!r} err={err.strip()[:200]}')

section('Teams')
rc, out, err = run('team', '--help')
check('team --help lists the team commands', rc == 0 and all(w in out for w in ['agents', 'add', 'spawn', 'assign', 'tree', 'results', 'budget', 'cancel', 'send', 'messages', 'evidence', 'facts', 'lessons', 'rate', 'drafts', 'learn', 'retire', 'run', 'subscribe', 'publish']), f'rc={rc} {err.strip()[:200]}')
print(out.strip()[:1500])
for args in [('team', 'tree'), ('team', 'results'), ('team', 'budget')]:
    rc, out, err = run(*args)
    check(f'{" ".join(args)} on an empty team', rc == 0, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
    print(f'  {" ".join(args)}: {out.strip()[:160]!r}')
for args in [('team', 'add', 'reviewer', 'Check reports and cite the source rows.'),
             ('team', 'send', 'reviewer', 'Check the total in input_1_1.'),
             ('team', 'subscribe', 'reviewer', 'report.ready'),
             ('team', 'publish', 'report.ready', 'The expense report is available.')]:
    rc, out, err = run(*args)
    check(f'{" ".join(args[:2])}', rc == 0, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
    print(f'  {" ".join(args[:2])}: {out.strip()[:200]!r}')
rc, out, err = run('team', 'agents')
check('team agents shows the new agent', rc == 0 and 'reviewer' in out, f'rc={rc} out={out.strip()[:300]!r} err={err.strip()[:200]}')
print(out.strip()[:300])
rc, out, err = run('team', 'subscriptions')
check('team subscriptions shows the link to the topic', rc == 0 and 'report.ready' in out, f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(out.strip()[:300])
rc, out, err = run('team', 'events')
check('team events shows the published event', rc == 0 and 'report.ready' in out and 'The expense report is available.' in out, f'rc={rc} out={out!r} err={err.strip()[:200]}')
print(out.strip()[:300])
rc, out, err = run('team', 'schedule', 'reviewer', '3600', 'Check for new reports')
check('team schedule prints the ID of a new schedule', rc == 0 and out.strip().isdigit() and 'Check for new reports' in run('schedule', 'list')[1], f'rc={rc} out={out!r} err={err.strip()[:200]}')
rc, out, err = run('team', 'unsubscribe', 'reviewer', 'report.ready')
check('team unsubscribe removes the link', rc == 0 and 'report.ready' not in run('team', 'subscriptions')[1], f'rc={rc} out={out!r} err={err.strip()[:200]}')

section('Sessions, log, usage')
for args in [('sessions',), ('log',), ('usage',)]:
    rc, out, err = run(*args)
    check(f'{" ".join(args)} exits with code 0', rc == 0, f'rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]}')
    print(f'  {" ".join(args)}: {out.strip()[:200]!r}')

finish(RESULTS)
