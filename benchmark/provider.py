import json
import os
import random
import time
import urllib.error
import urllib.request


class APIError(Exception):
    pass


class API:
    def __init__(self, key=None, base=None):
        self.key = key or os.environ.get("OPENAI_API_KEY", "")
        self.base = (base or os.environ.get("OPENAI_BASE_URL") or "https://api.openai.com/v1").rstrip("/")

    def post(self, path, body, timeout=600, tries=6):
        return self.request(path, body, timeout, tries)

    def request(self, path, body=None, timeout=600, tries=6):
        if not self.key:
            raise APIError("OPENAI_API_KEY is not set")
        data = json.dumps(body).encode() if body is not None else None
        for attempt in range(tries):
            req = urllib.request.Request(
                self.base + path, data, {"Authorization": f"Bearer {self.key}", "Content-Type": "application/json"}
            )
            try:
                with urllib.request.urlopen(req, timeout=timeout) as r:
                    return json.load(r)
            except urllib.error.HTTPError as e:
                text = e.read().decode(errors="replace")
                if e.code not in (408, 409, 429) and e.code < 500 or attempt == tries - 1:
                    raise APIError(f"{e.code} {text[:500]}") from None
            except (urllib.error.URLError, TimeoutError, ConnectionError) as e:
                if attempt == tries - 1:
                    raise APIError(str(e)) from None
            time.sleep(min(30, 2**attempt) * (0.5 + random.random()))

    def models(self):
        result = self.request("/models", timeout=10, tries=1)
        return sorted({item["id"] for item in result["data"] if item.get("id")})

    def respond(self, model, instructions, input, tools, effort, cache_key, tool_choice="auto"):
        return self.post(
            "/responses",
            {
                "model": model,
                "instructions": instructions,
                "input": input,
                "tools": tools,
                "tool_choice": tool_choice,
                "reasoning": {"effort": effort},
                "store": False,
                "include": ["reasoning.encrypted_content"],
                "prompt_cache_key": cache_key,
            },
        )

    def search(self, model, query):
        return self.post(
            "/responses",
            {
                "model": model,
                "input": query,
                "store": False,
                "instructions": "Search the web for relevant primary sources. Prefer official and original sources.",
                "tools": [{"type": "web_search"}],
                "tool_choice": {"type": "web_search"},
                "include": ["web_search_call.action.sources"],
                "reasoning": {"effort": "low"},
                "max_tool_calls": 3,
            },
        )

    def decide(self, model, input, questions):
        r = self.post("/decisions", {"model": model, "input": input, "questions": questions}, timeout=60, tries=3)
        return {a["name"]: a for a in r["answers"]}, r.get("usage", {})
