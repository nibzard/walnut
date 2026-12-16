#!/usr/bin/env python3
import http.server
import json
import re
import subprocess
import sys
import threading

from lab import HOME, PY, STATE, Lab, finish, server

BIN = sys.argv[1]
RESULTS = []


def check(name, ok, detail=''):
    RESULTS.append(bool(ok))
    print(f'[{"PASS" if ok else "FAIL"}] {name}' + (f' :: {detail}' if detail and not ok else ''))


def section(title):
    print(f'\n=== {title}')


class Web(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, payload):
        data = json.dumps(payload).encode() if payload is not None else b''
        self.send_response(status)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        if data:
            self.wfile.write(data)

    def do_GET(self):
        self.reply(405, {'error': 'no stream'})

    def do_POST(self):
        length = int(self.headers.get('Content-Length', 0))
        msg = json.loads(self.rfile.read(length) or b'{}')
        if 'id' not in msg:
            return self.reply(202, None)
        method = msg.get('method')
        if method == 'initialize':
            result = {'protocolVersion': msg['params'].get('protocolVersion'), 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'web', 'version': '1'}}
        elif method == 'tools/list':
            result = {'tools': [{'name': 'whoami', 'description': 'Return the Authorization header.', 'inputSchema': {'type': 'object', 'properties': {}}, 'annotations': {'readOnlyHint': True}}]}
        elif method == 'tools/call':
            result = {'content': [{'type': 'text', 'text': self.headers.get('Authorization', '<none>')}], 'isError': False}
        else:
            result = {}
        self.reply(200, {'jsonrpc': '2.0', 'id': msg['id'], 'result': result})


web = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Web)
threading.Thread(target=web.serve_forever, daemon=True).start()
WEB = f'http://127.0.0.1:{web.server_address[1]}/mcp'

lab = Lab(BIN, 'work3')
check('the Python of the calculator example has the mcp package',
      subprocess.run([PY, '-c', 'import mcp.server.mcpserver'], capture_output=True, timeout=60).returncode == 0,
      'set WALNUT_GUIDE_MCP_PYTHON to a Python with the mcp package')


def outputs(session):
    rows = lab.query("SELECT body FROM _log WHERE session=? AND kind='result' ORDER BY id", ['agent-' + session])
    return [json.loads(row[0]).get('output', '') for row in rows]


section('Register and check a server')
rc, out, err = lab.run('mcp', 'add', 'calculator', '--', PY, f'{HOME}/mcp-servers/calculator.py')
check('mcp add prints the counts', rc == 0 and out.strip().splitlines()[0] == 'calculator: 1 tools, 0 resources, 0 prompts as skills', f'rc={rc} {out!r} {err!r}')
check('mcp add prints the two hints', 'Attach it in chat with /mcp calculator. Attach it to new chats with walnut mcp auto calculator on' in out, out)
rc, out, err = lab.run('mcp', 'list')
check('mcp list shows the columns and the row', rc == 0 and out.splitlines()[0].split('\t') == ['Name', 'Command', 'Policy', 'Auto', 'Tools', 'Prompts', 'Refreshed'] and re.search(r'calculator\t\S*python\S* \S+/mcp-servers/calculator\.py\task\toff\t1\t0\t\d{4}-\d\d-\d\d \d\d:\d\d:\d\d', out), out)
rc, out, err = lab.run('mcp', 'tools', 'calculator')
check('mcp tools lists the tool with its kind', rc == 0 and out == 'Server\tTool\tKind\tDescription\ncalculator\tadd\tread\tAdd two numbers.\n', out)
rc, out, err = lab.run('mcp', 'call', 'calculator', 'add', '{"a": 2, "b": 3}')
check('mcp call prints the structured result and the time', rc == 0 and out == '{"result":5}\n' and re.fullmatch(r'\d+\.\d+ s\n', err), f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'add', 'calculator', '--', PY, f'{HOME}/mcp-servers/calculator.py')
check('a second add fails and names the fix', rc == 1 and err.strip() == 'Walnut · calculator exists. Run walnut mcp remove calculator first', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'prompts')
check('mcp prompts prints its columns', rc == 0 and out.splitlines()[0] == 'Server\tPrompt\tSkill\tState', out)
rc, out, err = lab.run('mcp', 'add', 'stub', '--', 'python3', f'{HOME}/mcp-servers/stub.py')
check('a server with tools, a resource, and a prompt registers', rc == 0 and out.strip().splitlines()[0] == 'stub: 5 tools, 1 resources, 1 prompts as skills', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'tools', 'stub')
check('a tool without readOnlyHint is not read', rc == 0 and 'stub\twrite_note\tdestructive\tWrite a note.' in out and 'stub\tslow\tread\tWait six seconds.' in out, out)
rc, out, err = lab.run('mcp', 'prompts')
check('a prompt of the server becomes a skill', rc == 0 and re.search(r'stub\tgreet\tmcp-stub-greet\t', out), out)
rc, out, err = lab.run('sql', 'SELECT server, uri, name FROM _mcp_resources')
check('a resource of the server is in the table', rc == 0 and out == 'stub\tguide://hello\thello\n', out)

section('The model calls a tool')
lab.run('mcp', 'auto', 'calculator', 'on')
lab.run('mcp', 'auto', 'stub', 'on')
call = 'mcp("calculator", "add", {"a": 2, "b": 3})'
STATE['plan'] = [('exec', 'python', call), ('final', 'after the call')]
rc, out, err = lab.run('run', '--session', 'ask', 'Use the calculator to add 2 and 3.')
res = outputs('ask')
check('with policy ask and no person the call does not run', rc == 0 and any('MCP server calculator needs approval' in r and 'walnut mcp policy calculator reads' in r for r in res) and not any('structuredContent' in r for r in res), res)
lab.run('mcp', 'policy', 'calculator', 'reads')
STATE['plan'] = [('exec', 'python', call), ('final', 'after the call')]
rc, out, err = lab.run('run', '--session', 'reads', 'Use the calculator to add 2 and 3.')
res = outputs('reads')
check('with policy reads the function returns the full answer of the server', rc == 0 and '{"content": [{"text": "5", "type": "text"}], "isError": false, "structuredContent": {"result": 5}}' in res, res)
STATE['plan'] = [('exec', 'python', 'request("mcp_call", {"server": "calculator", "tool": "add", "arguments": {"a": 2, "b": 3}})'), ('final', 'after the request')]
rc, out, err = lab.run('run', '--session', 'req', 'Use the calculator again.')
res = outputs('req')
check('a final request(mcp_call) gives the model the result of the tool', rc == 0 and res == ['{"result":5}'], res)
lab.run('mcp', 'policy', 'stub', 'reads')
STATE['plan'] = [('exec', 'python', 'request("mcp_read", {"server": "stub", "uri": "guide://hello"})'), ('final', 'after the read')]
rc, out, err = lab.run('run', '--session', 'res1', 'Read the guide.')
res = outputs('res1')
check('a final request(mcp_read) gives the model the text of the resource', rc == 0 and res == ['hello from the resource'], res)
STATE['plan'] = [('exec', 'python', 'mcp_read("stub", "guide://hello")'), ('final', 'after the read')]
rc, out, err = lab.run('run', '--session', 'res2', 'Read the guide again.')
res = outputs('res2')
check('mcp_read in Python returns the contents', rc == 0 and any('hello from the resource' in r and 'guide://hello' in r for r in res), res)
note = 'mcp("stub", "write_note", {"text": "hello"})'
STATE['plan'] = [('exec', 'python', note), ('final', 'after the note')]
rc, out, err = lab.run('run', '--session', 'note', 'Write a note.')
res = outputs('note')
check('a tool that is not read-only still needs an approval with policy reads', rc == 0 and any('MCP server stub needs approval' in r and 'walnut mcp policy stub allow' in r for r in res) and not any('noted hello' in r for r in res), res)
STATE['plan'] = [('exec', 'python', note), ('final', 'after the note')]
rc, out, err = lab.run('run', '--yolo', '--session', 'noteyolo', 'Write a note.')
res = outputs('noteyolo')
check('--yolo skips the question for the model', rc == 0 and any('noted hello' in r for r in res), res)

section('Timeout, spill, and pool')
lab.run('mcp', 'policy', 'stub', 'allow')
lab.run('config', 'mcp_timeout', '2')
STATE['plan'] = [('exec', 'python', 'mcp("stub", "slow", {})'), ('final', 'after the wait')]
rc, out, err = lab.run('run', '--session', 'slow', 'Wait.')
res = outputs('slow')
check('a slow tool times out and the message names the setting', rc == 0 and any('MCP stub timed out. Raise walnut config mcp_timeout' in r for r in res), res)
lab.run('config', 'mcp_timeout', '60')
long = 'request("mcp_call", {"server": "stub", "tool": "long_text", "arguments": {"length": 9013}})'
STATE['plan'] = [('exec', 'python', long), ('final', 'after the text')]
rc, out, err = lab.run('run', '--session', 'spill', 'Read the long text.')
res = outputs('spill')
rc2, files, err2 = lab.run('fs', 'ls', '/mcp/stub')
path = re.search(r'/mcp/stub/tool-long_text-[0-9a-f]{12}\.json', files)
check('a long result is cut to 8,000 characters and saved under /workspace/mcp', rc == 0 and len(res) == 1 and len(res[0]) <= 8000 and res[0].startswith('x' * 100) and path and res[0].endswith(f"[9013 characters. Full JSON result in /workspace{path.group(0)}. Load it in Python with json.load(open('/workspace{path.group(0)}'))]"), f'len={[len(r) for r in res]} tail={[r[-200:] for r in res]} files={files!r}')
rc3, undo, err3 = lab.run('undo')
rc4, files2, err4 = lab.run('fs', 'ls', '/mcp/stub')
check('walnut undo removes the saved file with the turn', rc3 == 0 and re.fullmatch(r'undid turn \d+: \d+ changes\n', undo) and files2 == 'path\tkind\tsize\tsha256\n', f'undo rc={rc3} {undo!r} files={files2!r}')
lab.run('config', 'mcp_spill_bytes', '1000')
STATE['plan'] = [('exec', 'python', long), ('final', 'after the text')]
rc, out, err = lab.run('run', '--session', 'spill2', 'Read the long text again.')
res = outputs('spill2')
rc2, files, err2 = lab.run('fs', 'ls', '/mcp/stub')
check('a result over mcp_spill_bytes is only cut', rc == 0 and len(res) == 1 and len(res[0]) <= 8000 and res[0].endswith('[9013 characters, too large to save in /workspace. Python mcp() returns the full result]') and files == 'path\tkind\tsize\tsha256\n', f'len={[len(r) for r in res]} tail={[r[-200:] for r in res]} files={files!r}')
lab.run('config', 'mcp_spill_bytes', '16777216')
STATE['plan'] = [('exec', 'python', 'mcp("stub", "long_text", {"length": 9013})'), ('final', 'after the text')]
rc, out, err = lab.run('run', '--session', 'pylong', 'Read the long text in Python.')
res = outputs('pylong')
rc2, files, err2 = lab.run('fs', 'ls', '/mcp/stub')
check('mcp() in Python gets the full result and saves no file', rc == 0 and any(r.startswith('{"content": [{"type": "text", "text": "xxxx') for r in res) and files == 'path\tkind\tsize\tsha256\n', f'files={files!r}')
three = 'a = mcp("stub", "pid", {})\nb = mcp("stub", "pid", {})\nc = mcp("stub", "pid", {})\nstr(a) + "|" + str(b) + "|" + str(c)'
STATE['plan'] = [('exec', 'python', three), ('final', 'pids')]
rc, out, err = lab.run('run', '--session', 'pool0', 'Three calls.')
pids = set(' '.join(outputs('pool0')).strip('"').split('|'))
lab.run('config', 'mcp_pool', '1')
STATE['plan'] = [('exec', 'python', three), ('final', 'pids')]
rc, out, err = lab.run('run', '--session', 'pool1', 'Three calls again.')
pids2 = set(' '.join(outputs('pool1')).strip('"').split('|'))
check('without the pool each call starts a server, with the pool one process stays', len(pids) == 3 and len(pids2) == 1, f'pids={pids} pids2={pids2}')
lab.run('config', 'mcp_pool', '0')

section('Secrets, headers, and environment')
rc, out, err = lab.run('secret', 'api_key', 'mcp:web', stdin='your-key\n')
check('a secret is stored for one server', rc == 0 and out == 'stored api_key for mcp:web\n', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'add', 'web', '--header', 'Authorization=Bearer {{secret:api_key}}', '--url', WEB)
check('a server at a web address registers', rc == 0 and out.startswith('web: 1 tools, 0 resources, 0 prompts as skills'), f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'call', 'web', 'whoami', '{}')
check('the server receives the secret in the header', rc == 0 and out == 'Bearer your-key\n', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'add', 'web2', '--header', 'Authorization=Bearer {{secret:api_key}}', '--url', WEB)
rc5, list5, err5 = lab.run('mcp', 'list')
check('a secret of another server is refused and the row stays with a failed refresh', rc == 1 and out.strip() == 'web2: secret api_key is not allowed for mcp:web2' and err.strip() == 'Walnut · refresh failed. Check the command or URL, then run walnut mcp refresh' and re.search(r'web2\t\S+\task\toff\t0\t0', list5), f'rc={rc} {out!r} {err!r} list={list5!r}')
rc, out, err = lab.run('mcp', 'add', 'web3', '--header', 'Authorization=Bearer {{secret:api_key}}', '--url', 'http://192.0.2.1/mcp', timeout=90)
print(f'  a secret over plain HTTP to another computer: rc={rc} out={out.strip()[:200]!r} err={err.strip()[:200]!r}')
rc, out, err = lab.run('mcp', 'remove', 'web3')
rc, out, err = lab.run('sql', "SELECT headers FROM _mcp_servers WHERE name='web'")
check('the workspace stores the name of the secret, not its value', rc == 0 and out == '{"Authorization":"Bearer {{secret:api_key}}"}\n', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('secret', 'api_token', 'mcp:stubenv', stdin='your-token\n')
rc, out, err = lab.run('mcp', 'add', 'stubenv', '--env', 'API_TOKEN=api_token', '--', 'python3', f'{HOME}/mcp-servers/stub.py')
rc, out, err = lab.run('mcp', 'call', 'stubenv', 'env_token', '{}')
check('--env passes a stored secret to the server process', rc == 0 and out == 'your-token\n', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('sql', "SELECT argv, env FROM _mcp_servers WHERE name='stubenv'")
check('the command shows the name of the secret, not its value', rc == 0 and 'api_token' in out and 'your-token' not in out, f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('sql', "SELECT count(*) FROM _mcp_servers WHERE argv LIKE '%your-token%' OR headers LIKE '%your-key%' OR env LIKE '%your-token%'")
check('no column of the server table holds the value of a secret', rc == 0 and out == '0\n', out)

section('Refresh and remove')
rc, out, err = lab.run('mcp', 'refresh', 'calculator')
check('mcp refresh reads the tools again', rc == 0 and out == 'calculator: 1 tools, 0 resources, 0 prompts as skills\n', f'rc={rc} {out!r} {err!r}')
for name in ['web2', 'stubenv', 'web']:
    rc, out, err = lab.run('mcp', 'remove', name)
    check(f'mcp remove {name} prints the name', rc == 0 and out == f'removed {name}\n', f'rc={rc} {out!r} {err!r}')
rc, out, err = lab.run('mcp', 'list')
check('mcp list lacks the removed servers', rc == 0 and all(re.search(rf'^{n}\t', out, flags=re.M) for n in ['calculator', 'stub']) and not any(n in out for n in ['web', 'stubenv']), out)

web.shutdown()
lab.close()
finish(RESULTS)
