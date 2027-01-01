import ctypes as c
import json
import resource
import sqlite3
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

lib = c.CDLL(sys.argv[1])
P, T = c.c_void_p, c.c_char_p


def fn(name, returns, *args):
    f = getattr(lib, "walnut_" + name)
    f.argtypes = args
    f.restype = returns
    return f


new = fn("progress_new", P)
read = fn("progress_text", P, P)
stop = fn("progress_stop", None, P)
release = fn("progress_free", None, P)
free = fn("string_free", None, P)
chat = fn("chat_live", c.c_int, P, T, T, T, T, T, P, P)
hatch = fn("hatch", c.c_int, T, P)


def take(p):
    if not p:
        return ""
    t = c.string_at(p).decode()
    free(p)
    return t


if sys.platform == "linux":
    soft, hard = resource.getrlimit(resource.RLIMIT_AS)
    limit = 2 * 1024**3
    if soft != resource.RLIM_INFINITY:
        limit = min(soft, limit)
    with tempfile.TemporaryDirectory() as directory:
        resource.setrlimit(resource.RLIMIT_AS, (limit, hard))
        try:
            status = fn("probe", c.c_int, T)(directory.encode())
        finally:
            resource.setrlimit(resource.RLIMIT_AS, (soft, hard))
        if status != 42:
            with open(directory + "/diagnostic.txt") as diagnostic:
                raise AssertionError(diagnostic.read())


go = threading.Event()
seen = []
requests = []
writes = []


class Server(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        requests.append(body)
        seen.append(body.get("stream"))
        index = len(seen)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def event(kind, **kwargs):
            self.wfile.write(
                ("data: " + json.dumps(dict(type=kind, **kwargs)) + "\n\n").encode()
            )
            self.wfile.flush()

        if writes:
            call = {"type": "function_call", "name": "exec", "call_id": f"write{index}",
                    "arguments": json.dumps({"language": "sql", "code": writes.pop(0)})}
            event("response.completed", response={"status": "completed", "output": [call]})
            return
        event("response.output_item.added", item={"type": "message"})
        event("response.reasoning_text.delta", delta="Private")
        event("response.output_text.delta", delta="Hello 🌍")
        go.wait(4)
        if index in (2, 3):
            return
        event(
            "response.completed",
            response={
                "status": "completed",
                "output": [
                    {
                        "type": "message",
                        "role": "assistant",
                        "content": [{"type": "output_text", "text": "Hello 🌍!"}],
                    }
                ],
            },
        )


server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory() as d:
    path = (d + "/Probe.nut").encode()
    assert hatch(path, None) == 0
    db = sqlite3.connect(path.decode())
    db.execute(
        "INSERT INTO _providers(name,url) VALUES('',?)",
        (f"http://127.0.0.1:{server.server_port}",),
    )
    db.executemany(
        "INSERT OR REPLACE INTO _config(k,v) VALUES(?,?)",
        [("model", "/test"), ("route", "0"), ("luna_review", "0")],
    )
    db.commit()
    db.close()
    photo = d + "/photo.jpg"
    with open(photo, "wb") as file:
        file.write(bytes.fromhex("ffd8ffd9"))
    for attempt in range(4):
        photos = json.dumps([photo]).encode() if attempt == 0 else None
        cancel = attempt == 1
        p = new()
        go.clear()
        out, err = P(), P()

        t = threading.Thread(
            target=chat,
            args=(p, path, b"pocket", b"Hi", b"test", photos, c.byref(out), c.byref(err)),
        )
        t.start()
        for _ in range(300):
            value = take(read(p))
            if value or not t.is_alive():
                break
            time.sleep(0.01)
        if cancel:
            stop(p)
        else:
            go.set()
        t.join(5)
        assert not t.is_alive()
        result, error = take(out), take(err)
        if attempt == 2:
            assert error == "response stream ended before completion" and not result
            release(p)
            continue
        assert (
            value == "Hello 🌍"
            and result == ("Stopped." if cancel else "Hello 🌍!")
            and not error
        )
        release(p)
        go.set()
    assert seen == [True] * 4
    db = sqlite3.connect(path.decode())
    assert db.execute("SELECT count(*) FROM _log WHERE kind='user'").fetchone() == (3,)
    assert db.execute(
        "SELECT json_extract(body,'$.answer') FROM _log WHERE kind='end' ORDER BY id"
    ).fetchall() == [("Hello 🌍!",), ("Stopped.",), ("Hello 🌍!",)]
    assert db.execute("SELECT count(*) FROM _log WHERE kind='error'").fetchone() == (1,)
    db.execute("INSERT INTO walnut_memory(fact) VALUES('Likes lemon cake')")
    db.execute(
        "INSERT INTO skills VALUES('cake scaler','description','Rescale a recipe')"
    )
    db.commit()
    db.close()
    prompts = [
        b"What do you remember about me?",
        b"Show my memories",
        b"List my memories",
        b"List your skills",
        b"Show your skills",
        b"What skills have you learned?",
        b"Which skills did I teach you?",
    ]
    for prompt in prompts:
        p = new()
        out, err = P(), P()
        status = chat(
            p, path, b"pocket", prompt, b"test", None, c.byref(out), c.byref(err)
        )
        assert status == 0 and not err and take(out) == "Hello 🌍!", prompt
        release(p)
    assert seen == [True] * (4 + len(prompts))
    db = sqlite3.connect(path.decode())
    photo_id, = db.execute("SELECT id FROM _artifacts").fetchone()
    for request in (requests[0], requests[-1]):
        parts = next(item["content"] for item in request["input"]
                     if item.get("role") == "user" and isinstance(item["content"], list))
        assert parts[-1]["type"] == "input_image"
        assert f"artifact ID {photo_id}" in parts[-2]["text"]
        instructions = "\n".join(item["content"] for item in request["input"]
                                 if item.get("role") == "developer")
        for rule in ("ADD COLUMN", "custom fields", "photo_artifact_id", "square the diameter ratio"):
            assert rule in instructions, rule
    db.executescript("""
        CREATE TABLE product_ideas(id INTEGER PRIMARY KEY,name TEXT,quick_wins_score INTEGER);
        INSERT INTO product_ideas VALUES(1,'Lemonade stand',NULL),(2,'sell consume',NULL);
        CREATE TABLE product_idea_ratings(idea_id INTEGER PRIMARY KEY REFERENCES product_ideas(id),
            stupidity_level INTEGER CHECK(stupidity_level BETWEEN 1 AND 10));
        INSERT INTO product_idea_ratings VALUES(1,7);
        CREATE TABLE votes(idea_id INTEGER REFERENCES product_ideas(id),body TEXT);
        INSERT INTO votes VALUES(1,'private vote'),(1,'another vote');
        CREATE TABLE costs(idea INTEGER UNIQUE REFERENCES product_ideas, price INTEGER);
        INSERT INTO costs VALUES(1,42);
        CREATE TABLE tags(idea_id INTEGER UNIQUE REFERENCES product_ideas(id),name TEXT);
        INSERT INTO tags VALUES(1,'Collision test');
        CREATE TABLE catalog(id INTEGER PRIMARY KEY, title TEXT);
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<10000)
          INSERT INTO catalog SELECT i,'Item '||i FROM seq;
        CREATE TABLE recipes(title TEXT,pan_cm INTEGER,photo_artifact_id INTEGER,recipe TEXT,PRIMARY KEY(title,pan_cm));
        INSERT INTO recipes VALUES('Basque cheesecake',20,1,'private recipe text');
        UPDATE skills SET body='Scale Basque cheesecake by diameter in cm' WHERE skill='cake scaler';
        INSERT INTO skills VALUES('cake scaler','reads','SELECT :value*:value/400.0');
    """)
    db.close()
    for session, question, expected, excluded in [
        (b"ideas", b"List my ideas", ['"stupidity_level": 7', "Lemonade stand", "BETWEEN 1 AND 10"], "Basque cheesecake"),
        (b"score", b"Set stupidity score to 3", ["Lemonade stand", "product_idea_ratings"], "private vote"),
        (b"ideas", b"Add quick wins rating", ["quick_wins_score", "sell consume"], "private vote"),
        (b"ideas", b"3", ["quick_wins_score", "sell consume", "Lemonade stand"], "private vote"),
        (b"ideas", b"Consume", ["sell consume", "quick_wins_score"], "private vote"),
        (b"big", b"List catalog", ["Item 1", "Item 3"], "Item 4"),
        (b"unrelated", b"3", [], "Lemonade stand"),
        (b"baking", b"Scale Basque to 28", ["Basque cheesecake", '"pan_cm": 20', "diameter in cm", '"photo_artifact_id": 1'], "Lemonade stand"),
    ]:
        p = new()
        out, err = P(), P()
        status = chat(p, path, session, question, b"test", None, c.byref(out), c.byref(err))
        release(p)
        assert status == 0 and not err and take(out) == "Hello 🌍!"
        snapshot = next((item["content"] for item in requests[-1]["input"]
                         if str(item.get("content")).startswith("Current workspace snapshot")), "")
        if question == b"List my ideas":
            for value in ("Collision test", "product_idea_ratings", '"votes.count": 2', '"price": 42'):
                assert value in snapshot, snapshot
        for term in expected:
            assert term in snapshot, (term, snapshot)
        assert excluded not in snapshot and "private recipe text" not in snapshot
        assert "data:image" not in json.dumps(requests[-1])
    writes.append("UPDATE product_idea_ratings SET stupidity_level=3 WHERE idea_id=1")
    p = new()
    out, err = P(), P()
    status = chat(p, path, b"ideas", b"Set Lemonade stand stupidity score to 3",
                  b"test", None, c.byref(out), c.byref(err))
    release(p)
    assert status == 0 and not err and take(out) == "Hello 🌍!"
    for request, score in zip(requests[-2:], (7, 3)):
        snapshot = next(item["content"] for item in request["input"]
                        if str(item.get("content")).startswith("Current workspace snapshot"))
        assert f'"stupidity_level": {score}' in snapshot, snapshot
    with sqlite3.connect(path.decode()) as db:
        assert db.execute("SELECT stupidity_level FROM product_idea_ratings").fetchall() == [(3,)]
        assert "stupidity_score" not in [row[1] for row in db.execute("PRAGMA table_info(product_ideas)")]
        db.execute("INSERT OR REPLACE INTO _config(k,v) VALUES('recall','0')")
    db.close()
    p = new()
    out, err = P(), P()
    status = chat(p, path, b"private", b"List my ideas", b"test", None, c.byref(out), c.byref(err))
    release(p)
    assert status == 0 and not err and take(out) == "Hello 🌍!"
    assert "Lemonade stand" not in json.dumps(requests[-1])
server.shutdown()
