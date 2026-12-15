import argparse
import hashlib
import json
import os
import re
import sqlite3
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SQL = (ROOT / "benchmark/review.sql").read_text()
QUESTIONS = json.loads((ROOT / "sql/review.json").read_text())
CHANGES = {
    "expenses": (r"\b47\b", "57"),
    "ledger": (r"\b8\b", "18"),
    "files": (r"\b8[ ,]?000\b", "9000"),
    "research": (r"\bopened\b", "open_workspace_source"),
    "parcel": (r"\b850\b", "950"),
    "retention": (r"April 25|2026-04-25", "April 19"),
}


def drafts(folder):
    for path in sorted(folder.glob("*-walnut/walnut.db")):
        task = path.parent.name.split("-")[-2]
        db = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)
        record = db.execute("SELECT turn,input FROM _decisions WHERE call_id LIKE 'internal:review%' ORDER BY rowid LIMIT 1").fetchone()
        if not record or task not in CHANGES:
            db.close()
            continue
        turn, text = record
        original = json.loads(text)
        answer = original["draft"]
        pattern, replacement = CHANGES[task]
        changed = re.sub(pattern, replacement, answer, flags=re.I)
        if changed == answer:
            raise ValueError(f"no substitution for {path}")
        for bad, draft in enumerate([answer, changed]):
            digest = hashlib.sha256(draft.encode()).hexdigest()
            old = json.dumps(dict(original, draft=draft, draft_sha256=digest), ensure_ascii=False)
            new = db.execute(SQL, {"1": turn, "2": draft, "3": digest}).fetchone()[0]
            if len(new) > 50000 or json.loads(new)["draft"] != draft:
                raise ValueError(f"incomplete review input at {path}")
            yield path.parent.name, bad, old, new
        db.close()


def judge(text):
    url = os.getenv("OPENAI_BASE_URL", "https://api.openai.com/v1").rstrip("/") + "/decisions"
    data = json.dumps(dict(model="gpt-6-luna", input=text, questions=QUESTIONS)).encode()
    headers = {"Content-Type": "application/json", "Authorization": "Bearer " + os.environ["OPENAI_API_KEY"]}
    start = time.monotonic()
    with urllib.request.urlopen(urllib.request.Request(url, data, headers), timeout=60) as response:
        result = json.load(response)
    scores = {a["name"]: a["probability"] for a in result["answers"]}
    if set(scores) != {q["name"] for q in QUESTIONS}:
        raise ValueError("incomplete review")
    return dict(flag=max(scores.values()) >= 0.85, scores=scores, usage=result.get("usage"), seconds=time.monotonic() - start)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folders", nargs="+", type=Path)
    parser.add_argument("--live", action="store_true")
    parser.add_argument("--limit", type=int, default=20)
    args = parser.parse_args()
    pairs = [(folder, row) for folder in args.folders for row in drafts(folder)][:2 * args.limit]
    for index, (folder, (name, bad, old, new)) in enumerate(pairs):
        for mode, text in [("before", old), ("after", new)][::1 if index % 2 else -1]:
            result = judge(text) if args.live else {}
            print(json.dumps(dict(folder=folder.name, task=name, changed=bad, mode=mode, chars=len(text), **result)), flush=True)


if __name__ == "__main__":
    main()
