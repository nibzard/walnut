import re
import sys

from lab import HOME, PY, STATE, Chat, Lab, finish, server, show

BIN = sys.argv[1]
RESULTS = []


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


lab = Lab(BIN, 'work5')
rc, out, err = lab.run('mcp', 'add', 'calculator', '--', PY, f'{HOME}/mcp-servers/calculator.py')
rc, out, err = lab.run('mcp', 'add', 'stub', '--', 'python3', f'{HOME}/mcp-servers/stub.py')
chat = Chat(lab)
chat.read_until(r'›', 20)
banner = chat.take()
show('banner', banner, 700)
check('the banner has a line for MCP', 'MCP · none attached · /mcp to choose' in banner, banner)
check('the banner shows the local access level', 'Local access · ask first · /permissions read for read-only access' in banner, banner)

chat.send('/mcp')
got = chat.read_until(r'Esc close\s*$', 15)
out = chat.take()
show('/mcp', out, 900)
check('/mcp opens a list of the servers', got and 'MCP servers for this chat · choose one to attach or detach' in out and '1. [ ] calculator · 1 tools · ask' in out and re.search(r'2\. \[ \] stub · 5 tools · ask', out) and 'Done' in out, out)
chat.send('1', enter=False)
chat.read_until(r'Esc close\s*$', 15)
out = chat.take()
check('a number marks the server', '1. [x] calculator · 1 tools · ask' in out, out)
chat.send('')
chat.read_until(r'›\s*$', 15)
out = chat.take()
show('after Enter', out, 300)
check('Enter closes the list and shows the attached servers', 'MCP · calculator' in out, out)

chat.send('/mcp calculator')
chat.read_until(r'›\s*$', 15)
out = chat.take()
check('/mcp NAME detaches an attached server', 'MCP · none attached' in out, out)
chat.send('/mcp nosuch')
chat.read_until(r'›\s*$', 15)
out = chat.take()
check('/mcp with an unknown name says so', 'Use a server name from /mcp.' in out, out)
chat.send('/mcp calculator')
chat.read_until(r'›\s*$', 15)
out = chat.take()
check('/mcp NAME attaches a server', 'MCP · calculator' in out, out)

STATE['plan'] = [('exec', 'python', 'mcp("calculator", "add", {"a": 2, "b": 3})'), ('final', '2 + 3 = 5.')]
chat.send('Use the calculator to add 2 and 3.')
got = chat.read_until(r'>\s*$', 60, quiet=2.0)
out = chat.take()
show('the question', out, 900)
check('Walnut asks before the call and names the server and the tool', got and 'Walnut asks to use MCP server calculator: call add (read-only hint) with {"a":2,"b":3}?' in out, out)
check('the question tells where the result goes', 'The server runs with your user access. The result goes to the model.' in out and 'Approve? [Y/n/yolo] >' in out, out)
chat.send('no')
chat.read_until(r'›\s*$', 90, quiet=2.0)
out = chat.take()
show('after no', out, 500)
STATE['plan'] = [('exec', 'python', 'mcp("calculator", "add", {"a": 2, "b": 3})'), ('final', '2 + 3 = 5.')]
chat.send('Use the calculator to add 2 and 3.')
got = chat.read_until(r'>\s*$', 60, quiet=2.0)
chat.take()
check('Walnut asks again for the next call', got)
chat.send('yes')
chat.read_until(r'›\s*$', 90, quiet=2.0)
out = chat.take()
show('after yes', out, 500)
check('after yes the tool runs and the model answers', '2 + 3 = 5.' in out, out)
chat.close()

rc, out, err = lab.run('log')
show('walnut log', out, 1500)
approved = lab.query("SELECT session, turn FROM _log WHERE kind='approved'")
print('  approvals:', approved)
check('the journal has the approval and the result of the call', rc == 0 and len(approved) == 1 and '"structuredContent": {"result": 5}' in out, f'approved={approved}')
rc, out, err = lab.run('mcp', 'list')
check('the conversation keeps the server attached', rc == 0 and 'calculator' in out, out)

lab.close()
finish(RESULTS)
