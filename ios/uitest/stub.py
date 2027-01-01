import json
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
            reply, delay = "Done. The dragon is called Fig.", 0.05
        if "basque" in low:
            reply, delay = BASQUE, 0.15
        call = None
        if "scale" in low:
            reply = "For a 28 cm pan, use 1,333 g of cream cheese."
            if not any(item.get("type") == "function_call_output" for item in body["input"]):
                code = json.dumps({"language": "skill", "code": "cake_scaler 28"})
                call = {"type": "function_call", "name": "exec", "call_id": "scale", "arguments": code}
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
