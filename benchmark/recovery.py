import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(request)
        if self.server.pause:
            self.server.waiting.set()
            self.server.release.wait(15)
            return
        if self.server.read:
            self.server.read = False
            args = dict(language="python", code="request('read_local', {'path':'note.txt'})")
            item = dict(type="function_call", name="exec", call_id="read", arguments=json.dumps(args))
        else:
            item = dict(type="message", role="assistant", content=[dict(type="output_text", text="done")])
        data = json.dumps(dict(output=[item])).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        try:
            self.wfile.write(data)
        except BrokenPipeError:
            pass


def exercise(binary, root, server):
    server.requests = []
    server.pause = server.read = False
    server.waiting = threading.Event()
    server.release = threading.Event()
    path = root / "state.db"
    env = dict(os.environ, WALNUT_DB=str(path), OPENAI_API_KEY="offline",
               OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}")
    a, b = root / "a", root / "b"
    for folder in (a, b):
        folder.mkdir()
        (folder / "note.txt").write_text(f"data-{folder.name}")
    alias = root / "alias"
    alias.symlink_to(a)

    def invoke(folder, *args, status=0):
        result = subprocess.run([binary, *args], env=env, cwd=folder, capture_output=True, text=True, timeout=30)
        if result.returncode != status:
            raise RuntimeError((args, result.returncode, result.stdout, result.stderr))
        return result

    for key in ("route", "luna_review"):
        invoke(a, "config", key, "0")
    db = sqlite3.connect(path)
    sessions = []
    for folder in (a, b, alias):
        invoke(folder, "folder prompt")
        sessions.append(db.execute("SELECT session FROM _log WHERE kind='user' ORDER BY id DESC LIMIT 1").fetchone()[0])
    if sessions[0] == sessions[1] or sessions[0] != sessions[2]:
        raise RuntimeError(sessions)
    if any(str(root) in json.dumps(r) for r in server.requests):
        raise RuntimeError("absolute root in provider request")
    print("folder selection and alias passed")

    for name, folder, grant in [("same", a, True), ("other", b, True), ("none", a, False), ("old", a, True)]:
        args = ["run", "--session", name]
        server.waiting.clear()
        server.release.clear()
        server.pause = True
        child = subprocess.Popen([binary, *args, "--allow-local", "read a file"], env=env, cwd=a,
                                 stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            if not server.waiting.wait(10):
                raise RuntimeError("provider did not receive request")
            busy = invoke(a, *args, "--resume", status=4)
            if "lease ends in" not in json.loads(busy.stdout)["error"]:
                raise RuntimeError(busy.stdout)
            bulk = invoke(a, "resume", status=3)
            if "session busy" not in bulk.stderr:
                raise RuntimeError(bulk.stderr)
        finally:
            child.kill()
            child.communicate()
            server.pause = False
            server.release.set()
        if name == "old":
            db.execute("DELETE FROM _turn_roots WHERE turn=(SELECT max(turn) FROM _log)")
            db.commit()
        server.read = True
        result = invoke(folder, *args, "--resume", *(["--allow-local"] if grant else []))
        turn = json.loads(result.stdout)["turn"]
        outputs = db.execute("SELECT body->>'output' FROM _log WHERE kind='result' AND turn=?", [turn]).fetchall()
        if len(outputs) != 1 or ("data-a" not in outputs[0][0] if name == "same" else not outputs[0][0].startswith("error")):
            raise RuntimeError((name, outputs, result.stderr))
        if db.execute("SELECT count(*) FROM _log WHERE kind='end' AND turn=?", [turn]).fetchone()[0] != 1:
            raise RuntimeError("missing or duplicate end")
        print(name, "live contention, crash recovery and local scope passed")
    db.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work, ThreadingHTTPServer(("127.0.0.1", 0), Provider) as provider:
        threading.Thread(target=provider.serve_forever, daemon=True).start()
        try:
            exercise(Path(sys.argv[1]).resolve(), Path(work), provider)
        finally:
            provider.shutdown()
