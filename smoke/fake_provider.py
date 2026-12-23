import json
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SKIP = ("host", "content-length")


def item(reply):
    if "text" in reply:
        return dict(type="message", role="assistant", content=[dict(type="output_text", text=reply["text"])])
    if "exec" in reply:
        return dict(type="function_call", name="exec", call_id=reply.get("id", "step"), arguments=json.dumps(reply["exec"]))
    if "tool" in reply:
        return dict(type="function_call", name=reply["tool"], call_id=reply.get("id", "step"),
                    arguments=json.dumps(reply.get("arguments", {})))
    raise ValueError(f"reply needs text, exec or tool: {reply}")


def decision(name, answer):
    if isinstance(answer, (int, float)):
        return dict(type="predicate", name=name, probability=answer)
    return dict(type="choice", name=name, choice=answer["choice"], confidence=answer["probability"],
                probabilities=[dict(value=answer["choice"], probability=answer["probability"])])


def masked(text, keys):
    return "&".join(f"{k}=..." if k in keys else part for part in text.split("&") for k in [part.partition("=")[0]])


def rpc(entry, request):
    reply = dict(jsonrpc="2.0", **{k: entry[k] for k in ("result", "error", "method", "params") if k in entry})
    if "method" not in entry or "id" in entry:
        reply["id"] = entry.get("id", request.get("id"))
    return reply


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, data):
        body = json.dumps(data).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        try:
            self.wfile.write(body)
        except BrokenPipeError:
            pass

    def route(self, data=b""):
        server = self.server
        path, _, query = self.path.partition("?")
        with server.lock:
            script = server.routes.get(path)
            try:
                body = json.loads(data or b"")
            except ValueError:
                body = masked(data.decode(), server.mask)
            server.visits.append(dict(method=self.command, path=path, query=masked(query, server.mask), body=body,
                                      headers={k: v for k, v in self.headers.items() if k.lower() not in SKIP}))
        if not script or script[0] is None:
            self.close_connection = True
            return
        entry = script.pop(0) if len(script) > 1 else script[0]
        request = body if isinstance(body, dict) else {}
        headers = dict(entry.get("headers") or {})
        if "sse" in entry:
            text = "".join(f"data: {json.dumps(rpc(event, request))}\n\n" for event in entry["sse"])
            headers.setdefault("Content-Type", "text/event-stream")
        elif "result" in entry or "error" in entry:
            text = json.dumps(rpc(entry, request))
        else:
            text = entry.get("text", json.dumps(entry.get("body")))
        raw = text.encode()
        self.send_response(entry.get("status", 200))
        for key, value in {**headers, "Content-Length": str(len(raw))}.items():
            self.send_header(key, value)
        self.end_headers()
        try:
            self.wfile.write(raw)
        except BrokenPipeError:
            pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path.partition("?")[0] in getattr(self.server, "routes", {}):
            self.route(data)
            return
        request = json.loads(data or b"{}")
        server = self.server
        if self.path == "/decisions":
            with server.lock:
                server.request_bytes += len(data)
                server.requests.append(dict(path=self.path, body=request))
                reply = server.decide(request) if server.decide else None
                if reply is None:
                    reply = server.replies.pop(0) if server.replies else dict(answers={})
            if reply.get("pause"):
                server.paused.set()
                server.release.wait(reply["pause"])
            if "raw" in reply:
                self.send(reply["raw"])
                return
            self.send(dict(answers=[decision(name, answer) for name, answer in reply.get("answers", {}).items()],
                           usage=dict(input_tokens=10, output_tokens=1)))
            return
        if self.path != "/responses":
            self.send_error(400)
            return
        with server.lock:
            server.request_bytes += len(data)
            server.requests.append(dict(path=self.path, body=request))
            hook = server.hook
            reply = hook(request) if hook else None
            if reply is None:
                key = request.get("prompt_cache_key")
                reply = next((r for r in server.replies if r.get("for") in (None, key)), None)
                if reply is not None:
                    server.replies.remove(reply)
            if reply is None:
                reply = dict(text=server.final)
        if reply.get("pause"):
            server.paused.set()
            server.release.wait(reply["pause"])
            return
        if reply.get("status"):
            if "body" in reply:
                raw = json.dumps(reply["body"]).encode()
                self.send_response(reply["status"])
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                try:
                    self.wfile.write(raw)
                except BrokenPipeError:
                    pass
                return
            self.send_error(reply["status"])
            return
        self.send(dict(output=[item(reply)], usage=reply.get("usage", dict(input_tokens=100, output_tokens=10))))

    def do_GET(self):
        reply = getattr(self.server, "gets", {}).get(self.path)
        if reply is None and self.path.partition("?")[0] in getattr(self.server, "routes", {}):
            self.route()
        elif reply == "reset":
            self.close_connection = True
        elif reply is None:
            self.send_error(404)
        else:
            self.send(reply)

    def do_DELETE(self):
        self.route()

    def do_PUT(self):
        self.route(self.rfile.read(int(self.headers.get("Content-Length", 0))))


@contextmanager
def serve(replies=(), final="done", hook=None, gets=None, routes=None, mask=()):
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.replies = list(replies)
        server.final = final
        server.gets = dict(gets or {})
        server.routes = dict(routes or {})
        server.mask = set(mask)
        server.visits = []
        server.hook = hook
        server.decide = None
        server.requests = []
        server.request_bytes = 0
        server.lock = threading.Lock()
        server.paused = threading.Event()
        server.release = threading.Event()
        server.url = f"http://127.0.0.1:{server.server_port}"
        server.env = dict(OPENAI_API_KEY="offline", OPENAI_BASE_URL=server.url)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server
        finally:
            server.release.set()
            server.shutdown()
