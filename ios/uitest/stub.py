import base64
import hashlib
import json
import struct
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HI = (
    "Hi! I can **remember** what you tell me, read photos, and keep small tables "
    "such as receipts.\n\nTry: *Remember I sort bakery receipts under groceries*."
)
RECIPE = """## Fluffy pancakes

Makes **8 pancakes** in about 20 minutes.

### Ingredients

| Item | Amount |
| --- | --- |
| Flour | 200 g |
| Milk | 300 ml |
| Eggs | 2 |

### Steps

1. Whisk the flour, milk and eggs.
2. Rest the batter for 10 minutes.
   - Keep it at room temperature.
   - Do not overmix.
3. Fry each pancake for 2 minutes per side.

> Tip: the first pancake is always a test.

```lua
local per_person = 8 / 4
return per_person
```

See [the source](https://example.com/pancakes) for a vegan version."""
SPOKEN = "Remember that I sort bakery receipts under groceries."
BASQUE = """## Basque cheesecake

**Ingredients**
- 680 g full-fat cream cheese
- 200 g sugar
- 4 large eggs
- 240 ml heavy cream

**Method**
1. Heat the oven to 220°C.
2. Mix everything and bake for 35 to 45 minutes.

**Good to know**
- It sinks when it cools
- It tastes best the next day
- It keeps for three days"""
SHELLS = """local i = INPUT or {}
local rows = {}
for n = 1, 14 do
  local mass = n * 20
  if mass >= (i.mass or 0) then rows[#rows + 1] = {id = n, mass = mass, beach = n % 2 == 0 and "Brela" or "Saharun"} end
end
return {view = {
  {stats = {{label = "Shells", value = #rows}, {label = "Heaviest", value = "280 g", note = "Shell 14"}}},
  {input = "mass", label = "Minimum mass (g)", min = 0, max = 280, step = 20, value = i.mass or 0},
  {chart = "bar", title = "Mass (g)", data = rows, x = "id", y = "mass", by = "beach"},
  {table = rows, columns = {{"id", "Shell"}, {"mass", "Mass (g)"}, {"beach", "Beach"}}},
  {draw = {width = 120, height = 80, shapes = {{shape = "rect", x = 2, y = 2, w = 116, h = 76, color = "tan"},
    {shape = "ellipse", x = 40, y = 40, rx = 20, ry = 12, color = "teal"}, {shape = "text", x = 30, y = 66, text = "Shell 14"}}}},
  {button = "Add a shell", say = "Add a new shell for me"}}}"""
STORY = " ".join(
    f"Paragraph {n}. The walnut rolled down the hill and met another small adventure on the way.\n\n"
    for n in range(1, 40)
)


def last_user(body):
    items = body.get("input")
    if isinstance(items, str):
        return items
    for item in reversed(items or []):
        if item.get("role") == "user":
            content = item.get("content")
            if isinstance(content, str):
                return content
            return " ".join(c.get("text", "") for c in content)
    return ""


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def read_event(self):
        head = self.rfile.read(2)
        if len(head) < 2:
            return None
        kind, size = head[0], head[1] & 127
        if size == 126:
            size = struct.unpack(">H", self.rfile.read(2))[0]
        elif size == 127:
            size = struct.unpack(">Q", self.rfile.read(8))[0]
        mask = self.rfile.read(4)
        data = bytes(b ^ mask[i % 4] for i, b in enumerate(self.rfile.read(size)))
        return json.loads(data) if kind & 15 == 1 else None

    def send_event(self, kind, **fields):
        data = json.dumps(dict(type=kind, **fields)).encode()
        size = struct.pack(">B", len(data)) if len(data) < 126 else struct.pack(">BH", 126, len(data))
        self.wfile.write(b"\x81" + size + data)
        self.wfile.flush()

    def do_GET(self):
        accept = hashlib.sha1((self.headers["Sec-WebSocket-Key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode())
        self.close_connection = True
        self.protocol_version = "HTTP/1.1"
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(accept.digest()).decode())
        self.end_headers()
        text = "conversation.item.input_audio_transcription."
        words = SPOKEN.split()
        heard = audio = 0
        while event := self.read_event():
            if event["type"] == "session.update":
                session = event["session"]["audio"]["input"]
                ready = (
                    event["session"]["type"] == "transcription"
                    and session["format"] == {"type": "audio/pcm", "rate": 24000}
                    and session["transcription"]["model"] == "gpt-live-transcribe"
                    and session["transcription"].get("languages") == ["en", "hr", "no"]
                    and session["turn_detection"] is None
                    and self.headers["Authorization"].startswith("Bearer sk-")
                )
                if not ready:
                    self.send_event("error", error={"code": "stub", "message": "The stub refused the session"})
                    return
                self.send_event("session.updated")
            elif event["type"] == "input_audio_buffer.append":
                audio += len(base64.b64decode(event["audio"], validate=True))
                while heard < len(words) and audio > 9600 * (heard + 1):
                    self.send_event(text + "delta", item_id="item_1", delta=" " + words[heard])
                    heard += 1
                if "/drop/" in self.path and heard == 4:
                    return
            elif event["type"] == "input_audio_buffer.commit":
                if audio < 4800:
                    self.send_event("error", error={"code": "input_audio_buffer_commit_empty", "message": "Too short"})
                    return
                self.send_event("input_audio_buffer.committed", item_id="item_1")
                self.send_event(text + "completed", item_id="item_1", transcript=" ".join(words[:heard]))

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if self.path.endswith("/decisions"):
            time.sleep(0.3)
            answers = [
                {"name": q["name"], "type": "predicate", "probability": 0.9 if "Ingredients" in q["instructions"] else 0.1}
                for q in body["questions"]
            ]
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps({"answers": answers}).encode())
            return
        text = last_user(body)
        low = text.lower()
        reply, delay = HI, 0.03
        if "pancake" in low:
            reply, delay = RECIPE, 0.05
        if "story" in low:
            reply, delay = STORY, 0.06
        if "dragon" in low:
            reply, delay = "Done. The dragon is called Fig.", 1.5
        if "basque" in low:
            reply, delay = BASQUE, 0.15
        call = None
        if "scale" in low:
            reply = "For a 28 cm pan, use 1,333 g of cream cheese."
            if not any(item.get("type") == "function_call_output" for item in body["input"]):
                code = json.dumps({"language": "skill", "code": "cake_scaler 28"})
                call = {"type": "function_call", "name": "exec", "call_id": "scale", "arguments": code}
        if "shells" in low:
            reply = "Move the slider to hide the light ones."
            if not any(item.get("type") == "function_call_output" for item in body["input"]):
                code = json.dumps({"language": "lua", "code": SHELLS})
                call = {"type": "function_call", "name": "exec", "call_id": "shells", "arguments": code}
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        if "unlucky" in low:
            return

        def event(kind, **kw):
            self.wfile.write(("data: " + json.dumps(dict(type=kind, **kw)) + "\n\n").encode())
            self.wfile.flush()

        try:
            time.sleep(1.2)
            if call:
                event("response.completed", response={"status": "completed", "output": [call]})
                return
            event("response.output_item.added", item={"type": "message"})
            for i in range(0, len(reply), 12):
                event("response.output_text.delta", delta=reply[i : i + 12])
                time.sleep(delay)
            event(
                "response.completed",
                response={
                    "status": "completed",
                    "output": [
                        {
                            "type": "message",
                            "role": "assistant",
                            "content": [{"type": "output_text", "text": reply}],
                        }
                    ],
                },
            )
        except (BrokenPipeError, ConnectionResetError):
            pass


ThreadingHTTPServer(("127.0.0.1", 38720), Handler).serve_forever()
