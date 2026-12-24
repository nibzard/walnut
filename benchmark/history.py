import argparse
import json
import os
import sqlite3
import time
import urllib.request
import uuid
from pathlib import Path

from agents import PRICES

SQL = (Path(__file__).resolve().parents[1] / "sql/history.sql").read_text()


def histories(full):
    db = sqlite3.connect(":memory:")
    db.create_function("py_json", 2, lambda value, _: value)
    db.create_function("py_repr", 1, repr)
    db.execute("CREATE TABLE _log(id INTEGER PRIMARY KEY, session, turn, kind, body)")
    db.executescript("CREATE TABLE _usage(id INTEGER PRIMARY KEY, kind, model); CREATE TABLE _usage_turns(usage, turn);"
                     "CREATE TABLE _providers(name)")

    def add(kind, body):
        db.execute("INSERT INTO _log(session,turn,kind,body) VALUES('sample',1,?,?)", [kind, json.dumps(body)])

    sql = SQL.replace("length(body->>'output')>2000", "0") if full else SQL
    add("user", "Read the archive records.")
    for i in range(20):
        data = db.execute(sql, {"1": "sample", "2": 1, "3": ""}).fetchone()[0]
        yield json.loads(data)
        key = f"archive_{i}"
        add("model", [dict(type="function_call", call_id=key, name="archive", arguments=json.dumps(dict(index=i)))])
        text = f"Batch {i} code: FOX-{101+i}. " + "".join(
            f"Record {j} received at warehouse {i}, checked and filed. " for j in range(60 + 10 * (i % 5))
        )
        add("result", dict(type="function_call_output", call_id=key, output=text))
    db.close()


def measure(full, live):
    key = uuid.uuid4().hex
    previous = b""
    for i, history in enumerate(histories(full)):
        content = json.dumps(history, separators=(",", ":")).encode()
        query = "Give only the batch 0 code." if i == 19 else "Reply only OK."
        payload = dict(model="gpt-6.2-sol", store=False, prompt_cache_key=key,
                       input=history + [dict(role="user", content=query)],
                       tools=[dict(type="function", name="archive", parameters=dict(type="object"))],
                       tool_choice="none", reasoning=dict(effort="low"))
        row = dict(full=full, call=i+1, size=len(content), prefix=len(os.path.commonprefix([previous, content])))
        previous = content
        if live:
            url = os.getenv("OPENAI_BASE_URL", "https://api.openai.com/v1").rstrip("/") + "/responses"
            headers = {"Content-Type": "application/json", "Authorization": "Bearer " + os.environ["OPENAI_API_KEY"]}
            start = time.monotonic()
            with urllib.request.urlopen(urllib.request.Request(url, json.dumps(payload).encode(), headers), timeout=90) as response:
                result = json.load(response)
            usage = result["usage"]
            tokens, cached = usage["input_tokens"], usage["input_tokens_details"]["cached_tokens"]
            out = usage["output_tokens"]
            a, b, c = PRICES["model"]
            row.update(seconds=time.monotonic()-start, tokens=tokens, cached=cached, output=out,
                       cost=(tokens-cached)*a+cached*b+out*c,
                       answer="".join(part.get("text", "") for item in result["output"] for part in item.get("content", [])))
        print(json.dumps(row), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", action="store_true")
    args = parser.parse_args()
    for full in (False, True):
        measure(full, args.live)
