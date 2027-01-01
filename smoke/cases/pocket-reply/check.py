import ctypes as c
import json
import sqlite3
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

lib = c.CDLL(sys.argv[1])
P = c.c_void_p
lib.walnut_string_free.argtypes = [P]
for name in ("progress_new", "progress_photos", "progress_text"):
    getattr(lib, "walnut_" + name).restype = P
lib.walnut_calculate.argtypes = [c.c_char_p, c.c_char_p, c.c_int64, P, P]

script, requests, questions = [], [], []
luna = {"status": 200, "wait": 0}
hold = threading.Event()
hold.set()

RECIPE = """## Basque cheesecake

**Ingredients**
- 680 g cream cheese
- 200 g sugar
- 4 eggs

**Method**
1. Mix.
2. Bake.

**Good to know**
- It sinks
- It browns
- It keeps"""


class Server(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if self.path.endswith("/decisions"):
            questions.append(body)
            time.sleep(luna["wait"])
            self.send_response(luna["status"])
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            answers = [{"name": q["name"], "type": "predicate",
                        "probability": 0.9 if "Ingredients" in q["instructions"] else 0.1}
                       for q in body["questions"]]
            try:
                self.wfile.write(json.dumps({"answers": answers}).encode())
            except (BrokenPipeError, ConnectionResetError):
                pass
            return
        requests.append(body)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        item = script.pop(0)
        if isinstance(item, str):
            event = {"type": "response.output_text.delta", "delta": item[:5]}
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())
            self.wfile.flush()
            hold.wait(5)
            output = {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": item}]}
        else:
            output = {"type": "function_call", "name": "exec", "call_id": f"c{len(requests)}",
                      "arguments": json.dumps({"language": item[0], "code": item[1]})}
        event = {"type": "response.completed", "response": {"status": "completed", "output": [output]}}
        self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


def take(pointer):
    value = pointer.value if isinstance(pointer, P) else pointer
    if not value:
        return ""
    text = c.string_at(value).decode()
    lib.walnut_string_free(value)
    return text


def view(session):
    out, err = P(), P()
    lib.walnut_inspect_session_json(path.encode(), session.encode(), c.byref(out), c.byref(err))
    error = take(err)
    assert not error, error
    return json.loads(take(out))["messages"]


def chat(text, *steps, session="cake", photos=None):
    script.extend(steps)
    progress = P(lib.walnut_progress_new())
    out, err = P(), P()
    hold.clear()
    thread = threading.Thread(target=lib.walnut_chat_live, args=(
        progress, path.encode(), session.encode(), text.encode(), b"test",
        photos and json.dumps(photos).encode(), c.byref(out), c.byref(err)))
    thread.start()
    early = ""
    while thread.is_alive() and not take(lib.walnut_progress_text(progress)):
        time.sleep(0.005)
    early = take(lib.walnut_progress_photos(progress))
    hold.set()
    thread.join()
    error = take(err)
    assert not error and not script, (error, script)
    assert take(out) == steps[-1]
    layout = view(session)[-1]["layout"] or {"photos": [], "checklists": [], "calculator": None}
    assert json.loads(early or "[]") == layout["photos"], (text, early, layout)
    return layout


def calculate(skill, value):
    out, err = P(), P()
    lib.walnut_calculate(path.encode(), skill.encode(), value, c.byref(out), c.byref(err))
    return take(err) or json.loads(take(out))


def snapshot():
    return next((i["content"] for i in requests[-1]["input"]
                 if str(i.get("content")).startswith("Current workspace snapshot")), "")


server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory() as folder:
    path = folder + "/Pig.nut"
    assert lib.walnut_hatch(path.encode(), None) == 0
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO _providers(name,url) VALUES('',?)", (f"http://127.0.0.1:{server.server_port}",))
        db.executemany("INSERT OR REPLACE INTO _config(k,v) VALUES(?,?)",
                       [("model", "/test"), ("luna", "/luna"), ("route", "0"), ("luna_review", "0")])
        db.executescript("""
            CREATE TABLE recipes(title TEXT NOT NULL,pan_cm INTEGER NOT NULL,recipe TEXT NOT NULL,PRIMARY KEY(title,pan_cm));
            INSERT INTO recipes VALUES('Basque cheesecake',20,'Mix. Bake.'),('New York cheesecake',26,'Crust.'),
              ('New York cheesecake',20,'Crust.'),('Lemon ricotta cake',26,'Zest.');
            INSERT INTO skills VALUES('cake_scaler','description','Scale by round pan diameter in cm'),
              ('cake_scaler','reads','SELECT :value AS pan_cm,round(680*:value*:value/400.0) AS cream_cheese_g');
        """)
    db.close()
    photo = folder + "/photo.jpg"
    with open(photo, "wb") as file:
        file.write(bytes.fromhex("ffd8ffd9"))
    read = ("reads", "SELECT * FROM recipes WHERE title='Basque cheesecake'")
    everything = ("reads", "SELECT title,pan_cm FROM recipes")
    cake = [{"id": 1, "label": "Basque cheesecake"}]

    assert chat("Show basque recipe", read, "Here it is.")["photos"] == []
    added = chat("Add this pic to basque recipe",
                 ("sql", "ALTER TABLE recipes ADD COLUMN photo_artifact_id INTEGER;"
                         "UPDATE recipes SET photo_artifact_id=1 WHERE title='Basque cheesecake'"),
                 "Added.", photos=[photo])
    assert added["photos"] == []
    shown = chat("Show basque recipe", read, RECIPE, session="fresh")
    assert shown == {"photos": cake, "checklists": [0], "calculator": None}, shown
    assert "photos shown above this reply" in snapshot() and '"label": "Basque cheesecake"' in snapshot()
    assert [q["name"] for q in questions[-1]["questions"]] == ["list0", "list1"]
    asked = len(questions)
    for text, steps, expected in [
        ("Show me basque cake pic", ["Here."], cake),
        ("Where is pic", ["It is attached to the **20 cm Basque cheesecake**."], cake),
        ("Show it", ["Here."], cake),
        ("Show New York cheesecake", ["Crust."], []),
        ("How much cheese for basque cake", ["680 g."], []),
        ("List my recipes", [everything, "Four."], []),
        ("Show it", ["Four."], []),
        ("Show my recipes", [everything, "Four."], []),
        ("Show photos of my recipes", [everything, "One has a photo."], cake),
        ("Don't show the basque photo", ["Fine."], []),
        ("Show basque recipe", ["- [ ] Cheese\n- [ ] Sugar\n- [ ] Eggs"], cake),
        ("Show basque recipe", ["```\n- a\n- b\n- c\n```\n- one\n- two"], cake),
    ]:
        layout = chat(text, *steps, session="fresh")
        assert layout["photos"] == expected and layout["checklists"] == [], (text, layout)
    assert len(questions) == asked
    chat("Hello", "Hi.", session="empty")
    assert chat("Show it", "What?", session="empty")["photos"] == []

    scaled = chat("Scale basque to 28", ("skill", "cake_scaler 28"), "1333 g of cheese.")
    assert scaled["calculator"] == {"skill": "cake_scaler", "value": 28,
                                    "description": "Scale by round pan diameter in cm"}, scaled
    assert calculate("cake_scaler", 28) == [["pan_cm", "28"], ["cream_cheese_g", "1333"]]
    assert calculate("gone", 28) == "this calculator is no longer saved"
    with sqlite3.connect(path) as db:
        db.executescript("""
            INSERT INTO skills VALUES('bad','reads','UPDATE recipes SET pan_cm=:value'),
              ('spy','reads','SELECT value FROM _secrets WHERE :value'),
              ('many','reads','SELECT title FROM recipes WHERE pan_cm<:value');
        """)
    db.close()
    for skill in ("bad", "spy", "many"):
        assert isinstance(calculate(skill, 99), str), skill

    denied = chat("Show basque photo", ("reads", "SELECT id FROM _artifacts"), "Here.", session="fresh")
    assert denied["photos"] == cake and "app shows the photo" in json.dumps(requests[-1])
    for status, wait in ((500, 0), (200, 4)):
        luna.update(status=status, wait=wait)
        start = time.monotonic()
        plain = chat(f"Show basque recipe {status}", read, RECIPE, session=f"luna{status}")
        assert plain["photos"] == cake and plain["checklists"] == [], plain
        assert time.monotonic() - start < 3.9
    luna.update(status=200, wait=0)
    with sqlite3.connect(path) as db:
        db.execute("UPDATE _log SET body='{\"photos\":5}' WHERE kind='layout'")
        kinds = [k for k, in db.execute("SELECT kind FROM _log WHERE session='fresh' ORDER BY id")]
    db.close()
    assert all(kinds[i + 1] == "end" for i, kind in enumerate(kinds) if kind == "layout")
    assert all(m["layout"] is None for m in view("fresh"))
server.shutdown()
print("ok")
