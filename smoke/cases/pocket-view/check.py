import ctypes as c
import json
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

lib = c.CDLL(sys.argv[1])
P = c.c_void_p
lib.walnut_string_free.argtypes = [P]
lib.walnut_progress_new.restype = P
lib.walnut_redraw.argtypes = [c.c_char_p, c.c_int64, c.c_char_p, P, P]

script, requests = [], []

CHART = """local i = INPUT or {}
local rows = walnut.sql_query("SELECT id, mass, note FROM shells WHERE mass >= ? ORDER BY id", {i.least or 0})
return {view = {
  {input = "least", label = "At least", min = 0, max = 200, value = i.least or 0},
  {chart = "bar", data = rows, x = "id", y = "%s"}, {table = rows}}}"""


class Server(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        requests.append(json.loads(self.rfile.read(int(self.headers["content-length"]))))
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        item = script.pop(0)
        if isinstance(item, str):
            output = {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": item}]}
        else:
            output = {"type": "function_call", "name": "exec", "call_id": f"c{len(requests)}",
                      "arguments": json.dumps({"language": item[0], "code": item[1]})}
        event = {"type": "response.completed", "response": {"status": "completed", "output": [output]}}
        self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


def take(pointer):
    if not pointer.value:
        return ""
    text = c.string_at(pointer.value).decode()
    lib.walnut_string_free(pointer.value)
    return text


def chat(text, *steps, session="shells"):
    script.extend(steps)
    out, err = P(), P()
    lib.walnut_chat_live(P(lib.walnut_progress_new()), path.encode(), session.encode(), text.encode(), b"test",
                         None, c.byref(out), c.byref(err))
    take(out)
    error = take(err)
    if error:
        script.clear()
        return error
    assert not script, script
    lib.walnut_inspect_session_json(path.encode(), session.encode(), c.byref(out), c.byref(err))
    assert not take(err)
    return json.loads(take(out))["messages"][-1]


def results():
    return [i["output"] for i in requests[-1]["input"] if i.get("type") == "function_call_output"]


def redraw(view, **values):
    out, err = P(), P()
    lib.walnut_redraw(path.encode(), view, json.dumps(values).encode(), c.byref(out), c.byref(err))
    return take(err) or json.loads(take(out))


def sent():
    return json.dumps(requests[-1]["input"])


server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory() as folder:
    path = folder + "/Pig.nut"
    assert lib.walnut_hatch(path.encode(), None) == 0
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO _providers(name,url) VALUES('',?)", (f"http://127.0.0.1:{server.server_port}",))
        db.executemany("INSERT OR REPLACE INTO _config(k,v) VALUES(?,?)",
                       [("model", "/test"), ("luna", "/luna"), ("route", "0"), ("luna_review", "0")])
        db.execute("CREATE TABLE shells(id INTEGER PRIMARY KEY, mass REAL, note TEXT)")
        db.executemany("INSERT INTO shells(mass) VALUES(?)", [(n,) for n in range(1, 151)])
    db.close()

    plain = chat("Hi", "Hello.")
    assert plain["view"] is None and plain["text"] == "Hello."

    shown = chat("Chart the shells", ("lua", CHART % "weight"), ("lua", CHART % "mass"), "Here they are.")
    bad, good = results()
    assert bad == "error: view block 2: the data has no column weight. It has id,mass", bad
    assert good.startswith("The app draws this view under your reply (input, chart of 150 rows, table of 150 rows): ")
    assert len(good) < 1700, len(good)
    blocks = json.loads(shown["view"]["blocks"])
    assert len(blocks[2]["table"]) == 150 and blocks[0]["max"] == 200

    view = shown["view"]["id"]
    first = redraw(view, least=149)
    assert isinstance(first, list), first
    assert [row["id"] for row in redraw(view, least=149)[1]["data"]] == [149, 150]
    assert redraw(view, least=999)[2]["table"] in ([], {})
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM shells WHERE id > 3")
    db.close()
    assert len(redraw(view)[1]["data"]) == 3
    assert redraw(1) == "this view is no longer saved"

    silent = chat("Make it a line", ("lua", (CHART % "mass").replace('"bar"', '"line"')), "")
    assert silent["text"] == "" and json.loads(silent["view"]["blocks"])[1]["chart"] == "line"
    assert "To change the view, change the code and run it" in sent() and "chart = \\\"bar\\\"" in sent()
    assert chat("Thanks", "Sure.")["view"] is None
    assert "(The app showed a view.)" in sent() and "chart = \\\"line\\\"" in sent()
    assert chat("Hi", "Hello.", session="other")["view"] is None and "last view in this chat" not in sent()
    assert "no answer or tool call" in chat("Hello?", "", session="empty")

    out, err = P(), P()
    lib.walnut_inspect_session_json(path.encode(), b"shells", c.byref(out), c.byref(err))
    assert not take(err)
    before = json.loads(take(out))["messages"]
    edit = {"op": "retry_message", "chat": "shells", "message": str(before[-1]["id"]), "target": "pocket-retry"}
    lib.walnut_edit(path.encode(), json.dumps(edit).encode(), c.byref(err))
    assert not take(err)
    assert chat("Thanks", "Sure.", session="pocket-retry")["view"] is None
    lib.walnut_inspect_session_json(path.encode(), b"pocket-retry", c.byref(out), c.byref(err))
    after = json.loads(take(out))["messages"]
    assert [m["view"] and m["view"]["blocks"] for m in after] == [m["view"] and m["view"]["blocks"] for m in before]
    copy = next(m["view"]["id"] for m in after if m["view"])
    assert copy != view and len(redraw(copy)[1]["data"]) == 3
    assert "chart = \\\"line\\\"" in sent()

    rows = 'walnut.sql_query("SELECT id, note FROM shells")'
    for code, kinds in [
        ("{view = {table = " + rows + "}}", ["table"]),
        ("{{table = " + rows + "}}", ["table"]),
        ('{{text = "Shells"}, {chart = "bar", data = ' + rows + ', x = "id", y = "id"}}', ["text", "chart"]),
        ('{table = "shells", text = "x"}', None),
        ('{{text = "a"}, {text = "b"}}', None),
        (rows, None),
    ]:
        view = chat("Show", ("lua", "return " + code), "Here.", session="loose")["view"]
        found = view and [next(k for k in ("chart", "table", "text") if k in b) for b in json.loads(view["blocks"])]
        assert found == kinds, (code, found)

    with sqlite3.connect(path) as db:
        db.execute("CREATE TABLE samples(id INTEGER PRIMARY KEY, photo_artifact_id INTEGER)")
        db.execute("INSERT INTO samples VALUES(1, 42)")
        db.executemany("INSERT INTO _artifacts(id,name,format,content,digest) VALUES(?,?,?,x'01',?)",
                       [(42, "a.jpg", "jpg", "a"), (43, "b.txt", "txt", "b")])
    db.close()
    photo = 'local rows = walnut.sql_query("SELECT * FROM samples WHERE id=1") return {view={{image=rows[1].photo_artifact_id},{table=rows}}}'
    shown = chat("Show sample 1", ("lua", photo), "Here.", session="images")
    expected = [{"image": 42}, {"table": [{"id": 1, "photo_artifact_id": 42}]}]
    assert json.loads(shown["view"]["blocks"]) == expected
    assert redraw(shown["view"]["id"]) == expected

    with sqlite3.connect(path) as db:
        db.execute("CREATE TABLE receipts(id INTEGER PRIMARY KEY, title TEXT, photo_artifact_id INTEGER)")
        db.execute("INSERT INTO receipts VALUES(1,'Basque cheesecake',42)")
        db.execute("INSERT INTO skills VALUES('score','lua','return math.min(10,10*INPUT.mass/(INPUT.width*INPUT.height))')")
    db.close()
    write = 'walnut.sql_exec("INSERT INTO receipts(title) VALUES(\'Gift\')") '
    bad = 'return {view={{image=99}}}'
    good = 'return {view={{image=42}}}'
    fixed = chat("Save and show", ("lua", write + bad), ("lua", write + good), ("lua", good), "Saved.", session="repair")
    failed, repeated, repaired = results()
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT count(*) FROM receipts WHERE title='Gift'").fetchone() == (1,)
    db.close()
    assert "committed" in failed and "image needs" in failed, failed
    assert "already committed" in repeated, repeated
    assert fixed["view"] and "draws this view" in repaired
    chat("Save another", ("lua", write + good), "Saved.", session="repair")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT count(*) FROM receipts WHERE title='Gift'").fetchone() == (2,)
    db.close()
    named = chat("Show Basque cheesecake photo", ("lua", good), "Here.", session="named")
    assert named["view"] and not (named["layout"] or {}).get("photos")
    for mass, expected in [(100, 5), (2000, 10)]:
        args = json.dumps({"mass": mass, "width": 20, "height": 10})
        chat("Score", ("skill", "score " + args), "Done.", session="scores")
        assert float(results()[-1]) == expected, results()
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO skills VALUES('scale','lua',?)",
                   ('return {view={{text=tostring(INPUT.mass * (INPUT.factor or 1))}}}',))
    db.close()
    scale = chat("Scale", ("skill", 'scale {"mass":42}'), "Done.", session="scale")
    assert redraw(scale["view"]["id"], factor=2) == [{"text": "84"}]
    chat("Inspect", ("reads", "SELECT name,sql FROM sqlite_master WHERE type='table' ORDER BY name"), "Done.", session="schema")
    schema = results()[-1]
    assert schema.startswith("[1] name") and "cut at" in schema and len(schema) <= 8000, schema[-140:]

    writes = 'walnut.sql_exec("INSERT INTO shells(mass) VALUES(9)") return {view = {{text = "Saved"}}}'
    saved = chat("Add one", ("lua", writes), "Added.", session="write")
    assert "only walnut.sql_query()" in redraw(saved["view"]["id"])
    clock = "return {view = {{text = tostring(walnut.clock_now() > 1e12)}}}"
    assert redraw(chat("Time", ("lua", clock), "Now.", session="clock")["view"]["id"]) == [{"text": "true"}]
    for code, problem in [
        ("{}", "view needs a list of 1 to 20 blocks"),
        ("{stats = {}, table = {}}", "view needs a list"),
        ("{{image = 43}}", "image needs an existing image artifact ID"),
        ("{{image = 99}}", "image needs an existing image artifact ID"),
        ('{{image = "42"}}', "image needs an existing image artifact ID"),
        ("{{video = 1}}", "view block 1: each block needs one of stats"),
        ('{{chart = "radar", data = {}, x = "a", y = "b"}}', "chart must be bar"),
        ('{{chart = "pie", data = {{a = "x", b = "y"}}, x = "a", y = "b"}}', "y must be a number"),
        ('{{input = "a", min = 5, max = 5}}', "input needs choices"),
        ('{{draw = {width = 9, height = 9, shapes = {{"rect", 1, 2}}}}}', "each shape needs"),
        ('{{button = "Go"}}', "button needs a label"),
    ]:
        reply = chat("Draw", ("lua", "return {view = " + code + "}"), "No.", session="bad")
        assert reply["view"] is None and problem in results()[-1], (code, results()[-1])
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT count(*) FROM shells").fetchone() == (4,)
    db.close()
server.shutdown()
print("ok")
