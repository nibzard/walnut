import json
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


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

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        request = json.loads(data or b"{}")
        server = self.server
        if self.path == "/decisions":
            with server.lock:
                server.request_bytes += len(data)
                server.requests.append(dict(path=self.path, body=request))
                reply = server.replies.pop(0) if server.replies else dict(answers={})
            if reply.get("pause"):
                server.paused.set()
                server.release.wait(reply["pause"])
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
            self.send_error(reply["status"])
            return
        self.send(dict(output=[item(reply)], usage=reply.get("usage", dict(input_tokens=100, output_tokens=10))))


@contextmanager
def serve(replies=(), final="done", hook=None):
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.replies = list(replies)
        server.final = final
        server.hook = hook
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
