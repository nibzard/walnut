import ctypes as c
import json
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

lib = c.CDLL(sys.argv[1])
lib.walnut_string_free.argtypes = [c.c_void_p]
requests = []
broken = []


class Server(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        requests.append(self.rfile.read(int(self.headers["content-length"])).decode())
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        if broken:
            broken.pop()
            return
        output = [{"type": "message", "role": "assistant",
                   "content": [{"type": "output_text", "text": "Noted."}]}]
        event = {"type": "response.completed", "response": {"status": "completed", "output": output}}
        self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


def take(pointer):
    if not pointer.value:
        return ""
    text = c.string_at(pointer.value).decode()
    lib.walnut_string_free(pointer)
    return text


def call(name, *args, result=True):
    out, err = c.c_void_p(), c.c_void_p()
    slots = [c.byref(out)] * result + [c.byref(err)]
    status = getattr(lib, "walnut_" + name)(*[a and a.encode() for a in args], *slots)
    return status, take(out), take(err)


def chat(session, text, photos=None):
    lib.walnut_progress_new.restype = c.c_void_p
    out, err = c.c_void_p(), c.c_void_p()
    lib.walnut_chat_live(c.c_void_p(lib.walnut_progress_new()), path.encode(), session.encode(), text.encode(),
                         b"test", photos and json.dumps(photos).encode(), c.byref(out), c.byref(err))
    return take(out), take(err)


def edit(op, **values):
    return call("edit", path, json.dumps({"op": op, **values}), result=False)[2]


def view(session=None):
    status, text, error = call("inspect_session_json", path, session)
    assert status == 0, error
    return json.loads(text)


def sql(query, *args):
    with sqlite3.connect(path) as db:
        rows = db.execute(query, args).fetchall()
    db.close()
    return rows


server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
with tempfile.TemporaryDirectory() as folder:
    path = folder + "/Probe.nut"
    assert call("hatch", path, result=False)[0] == 0
    sql("INSERT INTO _providers(name,url) VALUES('',?)", f"http://127.0.0.1:{server.server_port}")
    sql("INSERT OR REPLACE INTO _config(k,v) VALUES('model','/test'),('route','0'),('luna_review','0'),('recall','0')")

    broken.append(True)
    assert chat("trip", "Book the zeppelin")[1] == "response stream ended before completion"
    trip = view("trip")
    assert trip["unfinished"] and trip["messages"][-1]["text"] == "Book the zeppelin"
    count = len(requests)
    assert chat("trip", "What is the weather") == ("Noted.", "")
    assert len(requests) == count + 1
    assert [m["text"] for m in view("trip")["messages"]] == [
        "Book the zeppelin", "Stopped.", "What is the weather", "Noted."]
    assert not view("trip")["unfinished"]

    broken.append(True)
    chat("trip", "Second failure")
    assert view("trip")["unfinished"] and edit("end_turn", chat="trip") == ""
    assert not view("trip")["unfinished"] and len(requests) == count + 2
    broken.append(True)
    chat("trip", "Third failure")
    assert chat("trip", "Third failure") == ("Noted.", "")
    assert [m["text"] for m in view("trip")["messages"]].count("Third failure") == 1

    broken.append(True)
    chat("color", "Paint the door")
    turn, = sql("SELECT max(turn) FROM _log WHERE session='color'")[0]
    sql("INSERT INTO _log(session,turn,kind,body,at) VALUES('color',?,'question','\"Which color?\"',unixepoch())", turn)
    sql("INSERT INTO _wakeups VALUES(?,9223372036854775807)", turn)
    color = view("color")
    assert not color["unfinished"] and color["messages"][-1] | {"id": 0, "at": 0} == {
        "id": 0, "at": 0, "role": "assistant", "text": "Which color?", "image_ids": [], "layout": None, "view": None}
    broken.append(True)
    assert chat("color", "Blue")[1] and view("color")["unfinished"]
    assert chat("color", "Blue") == ("Noted.", "")
    assert [m["text"] for m in view("color")["messages"]] == ["Paint the door", "Which color?", "Blue", "Noted."]
    assert "Blue" in requests[-1] and sql("SELECT count(*) FROM _log WHERE session='color' AND kind='user'") == [(1,)]

    assert edit("rename_chat", chat="trip", title="  Airships ") == ""
    assert {s["id"]: s["title"] for s in view()["sessions"]} == {"trip": "Airships", "color": "Paint the door"}
    assert chat("trip", "Still works after a rename") == ("Noted.", "")
    assert edit("rename_chat", chat="trip", title="") == "" and view("trip")["sessions"][0]["title"] == "Book the zeppelin"

    photos = []
    for name in ("used", "unused"):
        photos.append(f"{folder}/{name}.jpg")
        with open(photos[-1], "wb") as file:
            file.write(bytes.fromhex("ffd8ffd9") + name.encode())
    assert chat("secret", "My heliotrope password", photos) == ("Noted.", "")
    used, unused = (row[0] for row in sql("SELECT id FROM _artifacts ORDER BY id"))
    sql("CREATE TABLE recipes(title TEXT, photo_artifact_id INTEGER)")
    sql("INSERT INTO recipes VALUES('Pie',?)", used)
    edit("rename_chat", chat="secret", title="Vermilion")
    sql("UPDATE _runs SET until=unixepoch()+60 WHERE session='secret'")
    assert edit("delete_chat", chat="secret") == "wait for the reply to finish first"
    sql("UPDATE _runs SET until=0")
    assert edit("delete_chat", chat="secret") == ""
    assert "secret" not in [s["id"] for s in view()["sessions"]]
    assert sql("SELECT id,session,turn_id FROM _artifacts") == [(used, None, None)]
    assert sql("PRAGMA foreign_key_check") == [] and sql("PRAGMA integrity_check") == [("ok",)]
    with open(path, "rb") as file:
        data = file.read().lower()
    for term in (b"heliotrop", b"vermilion"):
        assert term not in data, term
    assert len(view("trip")["messages"]) == 10

    original = view("trip")["messages"]
    target = "pocket-retry"
    selected = str(original[3]["id"])
    assert edit("retry_message", chat="trip", message=selected, target=target) == ""
    assert edit("retry_message", chat="trip", message=selected, target=target)
    assert edit("retry_message", chat="color", message=selected, target="pocket-invalid")
    retry = view(target)
    assert retry["unfinished"] and [m["text"] for m in retry["messages"]] == [m["text"] for m in original[:3]]
    count = len(requests)
    assert chat(target, original[2]["text"]) == ("Noted.", "")
    assert len(requests) == count + 1
    assert "Book the zeppelin" in requests[-1] and "Second failure" not in requests[-1]
    assert len(view(target)["messages"]) == 4 and view("trip")["messages"] == original
    assert chat(target, "Continue here") == ("Noted.", "")
    assert len(view(target)["messages"]) == 6 and view("trip")["messages"] == original

    edited = "pocket-edited"
    assert edit("retry_message", chat="trip", message=selected, target=edited, text="Change a reply")
    user = str(original[2]["id"])
    assert edit("retry_message", chat="trip", message=user, target=edited, text="   ")
    assert edit("retry_message", chat="trip", message=user, target=edited, text="  Bring an umbrella  ") == ""
    assert view(edited)["sessions"][0]["title"] == "Edited · Bring an umbrella"
    assert chat(edited, "Bring an umbrella") == ("Noted.", "")
    assert "Bring an umbrella" in requests[-1] and "What is the weather" not in requests[-1]
    assert [m["text"] for m in view(edited)["messages"]] == [
        "Book the zeppelin", "Stopped.", "Bring an umbrella", "Noted."]
    assert view("trip")["messages"] == original

    blue = view("color")["messages"][2]
    assert edit("retry_message", chat="color", message=str(blue["id"]), target="pocket-blue") == ""
    assert chat("pocket-blue", "Blue") == ("Noted.", "")
    assert "Which color?" in requests[-1] and "Blue" in requests[-1]

    assert chat("pictures", "Look here", photos) == ("Noted.", "")
    photo = view("pictures")["messages"][0]
    assert edit("retry_message", chat="pictures", message=str(photo["id"]), target="pocket-photo") == ""
    assert edit("retry_message", chat="pictures", message=str(photo["id"]), target="pocket-caption", text="New caption") == ""
    assert edit("delete_chat", chat="pictures") == ""
    assert chat("pocket-photo", "Look here") == ("Noted.", "")
    assert requests[-1].count("input_image") == 2
    assert len(view("pocket-photo")["messages"]) == 2
    assert chat("pocket-caption", "New caption") == ("Noted.", "")
    assert requests[-1].count("input_image") == 2 and "New caption" in requests[-1]
    assert sql("PRAGMA foreign_key_check") == []

    sql("INSERT INTO walnut_memory(fact) VALUES('Likes figs'),('Likes plums')")
    assert edit("edit_fact", fact="Likes figs", text="Likes plums") == "this is already saved"
    assert edit("edit_fact", fact="Likes figs", text=" ") == "write something to remember"
    assert edit("edit_fact", fact="Likes figs", text="Loves figs") == ""
    assert edit("forget_fact", fact="Likes plums") == "" and view()["memories"] == ["Loves figs"]
    assert edit("forget_fact", fact="Likes plums") == "this is no longer saved"

    assert edit("set_appearance", value="zz") == "invalid appearance"
    assert edit("set_appearance", value="0A" * 16) == "" and view()["appearance"] == "0a" * 16
    before = view()
    shared, plain = path + ".shared.nut", path + ".plain.nut"
    assert call("share", path, shared, result=False) == (0, "", "")
    assert edit("separate", name="Probe 2") == ""
    assert view()["id"] != before["id"] and view()["name"] == "Probe 2"
    assert call("export", shared, plain, result=False) == (0, "", "")
    bases = [sqlite3.connect(file).execute("SELECT id FROM _nut_shares").fetchall() for file in (path, shared, plain)]
    assert len(bases[0]) == 1 and bases[0] == bases[1] == bases[2]
    assert sql("SELECT instr(text,'You are Probe 2,') FROM soul") == [(1,)]

    sql("""WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1500)
        INSERT INTO _log(session,turn,kind,body,at) SELECT 'long',100000+i,'user',json_quote('Line '||i),i FROM n""")
    lines = view("long")["messages"]
    assert (len(lines), lines[0]["text"], lines[-1]["text"]) == (1000, "Line 501", "Line 1500")

    broken.append(True)
    chat("replace", "Look", photos[:1])
    assert chat("replace", "Look", photos[1:]) == ("Noted.", "")
    replacement = view("replace")["messages"][-2]["image_ids"]
    assert replacement and sql("SELECT name FROM _artifacts WHERE id=?", replacement[0]) == [("unused.jpg",)]

    broken.append(True)
    chat("follow", "First", photos[:1])
    turn, = sql("SELECT max(turn) FROM _log WHERE session='follow'")[0]
    sql("INSERT INTO _log(session,turn,kind,body,at) VALUES('follow',?,'question','\"Which?\"',unixepoch())", turn)
    sql("INSERT INTO _wakeups VALUES(?,9223372036854775807)", turn)
    assert view("follow")["pending_question"]
    assert chat("follow", "Second", photos[1:]) == ("Noted.", "")
    follow = view("follow")
    assert not follow["pending_question"]
    first, _, second, _ = follow["messages"]
    assert len(first["image_ids"]) == len(second["image_ids"]) == 1
    assert first["image_ids"] != second["image_ids"]
    assert requests[-1].index("Second") < requests[-1].rindex("input_image")

    assert chat("follow", "Again") == ("Noted.", "")
    assert requests[-1].count("input_image") == 2
    assert edit("retry_message", chat="follow", message=str(second["id"]), target="pocket-follow") == ""
    assert [len(m["image_ids"]) for m in view("pocket-follow")["messages"]] == [1, 0, 1]

    server.shutdown()
    server.server_close()
    assert "connection refused" in chat("offline", "Hello")[1].lower()
