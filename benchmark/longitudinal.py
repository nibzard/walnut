import argparse
import json
import os
import sqlite3
import subprocess
import tempfile
import threading
import time
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from provider import API


def propose(db, language, cases):
    procedure = db.execute("SELECT body FROM skills WHERE skill='specialize'").fetchone()[0]
    examples = [
        dict(value=value, code=db.execute("SELECT code FROM _replay_examples WHERE id=?", [result]).fetchone()[0])
        for result, value in cases
    ]
    prompt = (
        f"Write one reusable Walnut {language} procedure. Return only its source without fences or a request wrapper. "
        "Preserve the examples' output and computation. Read current rows. "
        "In reads use json_extract(:input,'$') for an integer or json_extract(:input,'$[0]') for the first item. "
        "In Python the variable value already holds the argument. Do not assign to it."
    )
    start = time.monotonic()
    response = API().post("/responses", {
        "model": "gpt-6.2-sol", "store": False, "instructions": prompt,
        "input": json.dumps(dict(procedure=procedure, examples=examples)),
        "reasoning": {"effort": "low"}, "max_output_tokens": 1500,
    }, tries=1, timeout=90)
    code = "".join(
        part["text"] for item in response["output"] if item["type"] == "message"
        for part in item["content"] if part["type"] == "output_text"
    ).strip()
    if not code:
        raise RuntimeError("model returned no procedure")
    return code, dict(seconds=time.monotonic() - start, usage=response["usage"])


class Replies(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.request_bytes += len(data)
        if self.path != "/responses":
            self.send_error(400)
            return
        if self.server.action:
            item = dict(type="function_call", name="exec", call_id="step", arguments=json.dumps(self.server.action))
            self.server.action = None
        else:
            item = dict(type="message", role="assistant", content=[dict(type="output_text", text="done")])
        body = json.dumps(dict(output=[item], usage=dict(input_tokens=100, output_tokens=10))).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class Trial:
    def __init__(self, binary, mode, server, path):
        self.binary = binary
        self.server = server
        self.mode = mode
        self.env = dict(os.environ, WALNUT_DB=str(path), OPENAI_API_KEY="offline",
                        OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}")
        self.steps = []
        self.command("config", "auto_skills", str(mode))
        self.command("config", "route", "0")
        self.command("config", "luna_review", "0")
        self.db = sqlite3.connect(path)
        self.db.execute("CREATE TABLE claims(region TEXT, cents INTEGER)")
        self.rows = []
        self.add([("west", 10), ("east", 25), ("west", 40), ("west", 60), ("east", 80)])

    def add(self, rows):
        self.rows.extend(rows)
        with self.db:
            self.db.executemany("INSERT INTO claims VALUES(?,?)", rows)

    def command(self, *args):
        result = subprocess.run([self.binary, *args], env=self.env, text=True, capture_output=True, timeout=30)
        if result.returncode:
            raise RuntimeError(result.stdout + result.stderr)
        return result.stdout

    def step(self, phase, language, code, expected, prompt="Review recurring claims calculations"):
        self.server.action = dict(language=language, code=code)
        self.server.request_bytes = 0
        start = time.monotonic()
        result = json.loads(self.command("run", prompt))
        elapsed = time.monotonic() - start
        row = self.db.execute(
            "SELECT id,body->>'output' FROM _log WHERE turn=? AND kind='result'", [result["turn"]]
        ).fetchone()
        if not row or not (row[1].startswith(expected) if expected.startswith("error:") else row[1] == expected):
            raise RuntimeError(f"{phase} expected {expected!r}, got {row!r}")
        self.steps.append(dict(phase=phase, language=language, seconds=elapsed, calls=result["usage"]["calls"],
                               synthetic_tokens=result["usage"]["tokens"], request_bytes=self.server.request_bytes))
        return row[0]

    def replay(self, args, expected):
        return self.step("training", "python", f"request('replay', {args!r})", expected)

    def rejection(self):
        def count(n, expected):
            return self.step("evidence", "reads", f"SELECT count(*) AS n FROM claims WHERE cents > {n}",
                             f"[1] n\n{expected}")

        cases = [[count(10, 4), 10], [count(55, 2), 55]]
        earlier = count(30, 3)
        candidate = dict(skill="claims-overfit", language="reads", description="Append a threshold",
                         code="SELECT CASE json_extract(:input,'$') WHEN 10 THEN 4 ELSE 2 END AS n", cases=cases)
        self.replay(candidate, "Proposal 1 saved. Verify on a later completed turn.")
        self.replay(dict(proposal=1, cases=[[earlier, 30]]), "error: use a turn started after")
        later = count(30, 3)
        self.replay(dict(proposal=1, cases=[[later, 30]]), "error: replay mismatch")
        if self.db.execute("SELECT 1 FROM skills WHERE skill='claims-overfit'").fetchone():
            raise RuntimeError("mismatched candidate published")
        count(25, 3)
        return dict(case="rejection", mode="general", steps=self.steps, published=False)

    def run(self, case, repeats, live):
        language = "python" if case == "squares" else "reads"
        source = "host('reads', {'code':'SELECT cents FROM claims ORDER BY rowid'}).splitlines()[1:]"
        templates = {
            "filter": "SELECT count(*) AS n FROM claims WHERE cents > json_extract(:input,'$')",
            "regional": "SELECT coalesce(sum(cents),0) AS n FROM claims WHERE region=json_extract(:input,'$[0]') AND cents>=json_extract(:input,'$[1]')",
            "squares": f"sum(int(x)**2 for x in {source} if int(x)>value)",
        }

        def task(n, phase, skill=None):
            region = "east" if n % 2 else "west"
            arg = [region, n] if case == "regional" else n
            if case == "filter":
                code = f"SELECT count(*) AS n FROM claims WHERE cents > {n}"
                expected = sum(c > n for _, c in self.rows)
            elif case == "regional":
                code = f"SELECT coalesce(sum(cents),0) AS n FROM claims WHERE region='{region}' AND cents>={n}"
                expected = sum(c for r, c in self.rows if r == region and c >= n)
            else:
                code = f"sum(int(x)**2 for x in {source} if int(x)>{n})"
                expected = sum(c * c for _, c in self.rows if c > n)
            output = str(expected) if case == "squares" else f"[1] n\n{expected}"
            prompt = f"Compute claims {case} for {arg}"
            if skill:
                return self.step(phase, "skill", skill + " " + json.dumps(arg), output, prompt)
            return [self.step(phase, language, code, output, prompt), arg]

        examples = [task(n, "initial") for n in (10, 55)]
        general = self.mode == 2
        proposal_cost = None
        if general:
            code = templates[case]
            if live:
                code, proposal_cost = propose(self.db, language, examples)
            candidate = dict(skill="claims-" + case, language=language, code=code,
                             description="Compute claims " + case + ". Append JSON.", cases=examples)
            self.replay(candidate, "Proposal 1 saved. Verify on a later completed turn.")
        learned = self.db.execute("SELECT skill FROM skills WHERE skill LIKE 'claims-filter-%'").fetchone()
        skill = learned[0] if learned and not general else None
        unseen = task(40, "unseen", skill)
        if general:
            self.replay(dict(proposal=1, cases=[unseen]), "Verified skill " + candidate["skill"])
            skill = candidate["skill"]
        self.add([("west", 35), ("east", 100)])
        for i in range(repeats):
            task((i * 13 + 25) % 95, "reuse", skill)
        self.db.execute("ALTER TABLE claims ADD COLUMN note TEXT")
        if skill:
            self.step("drift", "skill", skill + " 20", "error: stale")
        task(20, "fallback")
        summary = dict(case=case, mode=["off", "original", "general"][self.mode], learned=skill,
                       reuse=sum(s["phase"] == "reuse" and s["language"] == "skill" for s in self.steps))
        for key in ("seconds", "calls", "synthetic_tokens", "request_bytes"):
            summary[key] = sum(s[key] for s in self.steps)
            summary["training_" + key] = sum(s[key] for s in self.steps if s["phase"] == "training")
        if proposal_cost:
            summary["live_proposal"] = proposal_cost
            summary["calls"] += 1
            summary["training_calls"] += 1
            summary["seconds"] += proposal_cost["seconds"]
            summary["training_seconds"] += proposal_cost["seconds"]
        summary["binary_sha256"] = sha256(Path(self.binary).read_bytes()).hexdigest()
        summary["automatic_check_seconds"] = self.db.execute(
            "SELECT coalesce(sum(seconds),0) FROM _specializations"
        ).fetchone()[0]
        if general:
            summary["proposal_check_seconds"] = self.db.execute(
                "SELECT seconds+verification_seconds FROM _proposals WHERE id=1"
            ).fetchone()[0]
        summary["steps"] = self.steps
        return summary


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--native", default="target/release/walnut")
    parser.add_argument("--baseline")
    parser.add_argument("--repeats", type=int, default=12)
    parser.add_argument("--live-proposals", action="store_true",
                        help="send the editable procedure and synthetic examples to the provider once per case")
    args = parser.parse_args()
    if args.live_proposals and not API().key:
        parser.error("--live-proposals requires OPENAI_API_KEY")
    if args.repeats < 1:
        parser.error("use a positive repeat count")
    with HTTPServer(("127.0.0.1", 0), Replies) as server, tempfile.TemporaryDirectory() as root:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        for case in ("filter", "regional", "squares"):
            for mode in range(3):
                binary = args.baseline if mode == 1 and args.baseline else args.native
                trial = Trial(binary, mode, server, Path(root) / f"{case}-{mode}.db")
                try:
                    print(json.dumps(trial.run(case, args.repeats, args.live_proposals)), flush=True)
                finally:
                    trial.db.close()
        trial = Trial(args.native, 2, server, Path(root) / "rejection.db")
        try:
            print(json.dumps(trial.rejection()), flush=True)
        finally:
            trial.db.close()
            server.shutdown()


if __name__ == "__main__":
    main()
