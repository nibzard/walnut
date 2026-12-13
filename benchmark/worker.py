import json
import os
import socket
import sqlite3
import subprocess
import sys
import threading
import time
from concurrent.futures import Future
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from isolation import restrict

channel = socket.socket(fileno=int(sys.argv[1]))
state = Path.home()
source = Path.cwd()
binary = sys.argv[4] if len(sys.argv) > 4 else None
restrict(source, state, binary)
for attempt in (
    lambda: Path("/etc/passwd").read_bytes(),
    lambda: (source / "blocked").write_text("x"),
    socket.socket,
):
    try:
        attempt()
    except PermissionError:
        continue
    raise RuntimeError("sandbox probe failed")
if "OPENAI_API_KEY" in os.environ:
    raise RuntimeError("credential leakage")

sys.path.insert(0, str(source))
from walnut import insights
from walnut.agent import Agent
from walnut.db import Store
from walnut.exec_runtime import run_lua
from walnut.openai import API, APIError


class Relay(API):
    def __init__(self):
        self.lock = threading.Lock()
        self.pending = {}
        self.sequence = 0
        threading.Thread(target=self.receive, daemon=True).start()

    def receive(self):
        for line in channel.makefile("rb"):
            number, response, error = json.loads(line)
            with self.lock:
                pending = self.pending.pop(number)
            if error:
                pending.set_exception(APIError(error))
            else:
                pending.set_result(response)

        os._exit(3)

    def post(self, path, body, **kwargs):
        result = Future()
        with self.lock:
            self.sequence += 1
            self.pending[self.sequence] = result
            channel.sendall(json.dumps([self.sequence, path, body]).encode() + b"\n")
        return result.result(timeout=240)


def python_turn(mode, prompt):
    if run_lua("return 3+4") != 7:
        raise RuntimeError("Lua probe failed")
    store = Store(state / "trial.db")
    db = store.db
    if (
        db.execute("SELECT count(*) FROM _log").fetchone()[0]
        or db.execute("SELECT count(*) FROM walnut_memory").fetchone()[0]
    ):
        raise RuntimeError("nonempty workspace")
    db.executemany(
        "INSERT INTO _config VALUES (?,?)",
        [("recall", 0), ("team_max_agents", 0 if mode == "solo" else 5)],
    )
    agent = Agent(store, "trial", api=Relay(), permissions=("local",), say=lambda message: None)
    started = time.monotonic()
    turn = agent.start(prompt)
    answer = agent.run(turn)
    return db, turn, answer, time.monotonic() - started


def main():
    mode, prompt = sys.argv[2:4]
    if binary:
        proc = subprocess.run(
            [binary, "--benchmark", mode, prompt],
            stdin=channel,
            stdout=subprocess.PIPE,
            env=dict(os.environ, WALNUT_DB=str(state / "trial.db")),
        )
        if proc.returncode:
            sys.exit(proc.returncode)
        if mode in ("local-full", "local-preview"):
            answers, seconds = json.loads(proc.stdout)
            print(json.dumps(dict(mode=mode, valid=True, answers=answers, seconds=seconds)))
            return
        turn, answer, seconds = json.loads(proc.stdout)
        db = sqlite3.connect((state / "trial.db").as_uri() + "?mode=ro", uri=True)
    else:
        db, turn, answer, seconds = python_turn(mode, prompt)
    stats, tasks = insights.stats(db, turn)
    agents = []
    for number, name, status, task, child in tasks:
        evidence = db.execute("SELECT DISTINCT source FROM _team_evidence WHERE turn=?", (child,)).fetchall()
        agents.append(
            dict(
                id=number,
                agent=name,
                status=status,
                task=task,
                answer=db.execute("SELECT result FROM _team_tasks WHERE id=?", (number,)).fetchone()[0],
                tokens=db.execute(
                    "SELECT coalesce(sum(tok_in+tok_out),0) FROM _usage u JOIN _usage_turns m ON m.usage=u.id WHERE m.turn=?",
                    (child,),
                ).fetchone()[0],
                sources=[json.loads(r[0]) for r in evidence],
                depends_on=[r[0] for r in db.execute("SELECT needs FROM _team_dependencies WHERE task=?", (number,))],
            )
        )

    def inspected(sources):
        return any(
            (name in ("read_local", "read_bytes") and (source / args["path"]).is_file())
            or (name == "search_local" and args.get("query"))
            for name, args in sources
        )

    verified = any(t["depends_on"] and t["status"] == "done" and t["sources"] for t in agents)
    parent_sources = [
        json.loads(r[0]) for r in db.execute("SELECT DISTINCT source FROM _team_evidence WHERE turn=?", (turn,))
    ]
    inspected_any = inspected(parent_sources) or any(inspected(t["sources"]) for t in agents)
    valid = bool(answer) and inspected_any and stats["completed"] == len(tasks)
    if mode in ("solo", "learning", "discovery"):
        valid &= not tasks
    elif mode != "natural":
        valid &= bool(tasks)
    if mode == "independent":
        valid &= verified and all(inspected(t["sources"]) for t in agents)
    transfer = {}
    if mode == "discovery":
        transfer["candidates"] = [
            item
            for (body,) in db.execute("SELECT body FROM _log WHERE turn=? AND kind='context'", (turn,))
            for item in json.loads(body).get("matching skills", [])
        ]
        transfer["selected"] = db.execute(
            """SELECT json_extract(body,'$.context."executable skill".code') FROM _log
               WHERE turn=? AND kind='route' ORDER BY id DESC LIMIT 1""",
            (turn,),
        ).fetchone()[0]
        transfer["descriptions"] = db.execute(
            "SELECT skill,body FROM skills WHERE section='description' AND length(body)<=512"
        ).fetchall()
    if mode in ("learning", "discovery"):
        transfer["learned"] = db.execute(
            "SELECT skill,body FROM skills WHERE section='python' AND length(body)<=8000"
        ).fetchall()
        transfer["used"] = db.execute(
            "SELECT skill,code FROM _skill_runs WHERE turn=? AND language='python' AND ok=1", (turn,)
        ).fetchall()
    print(
        json.dumps(
            dict(
                mode=mode,
                valid=valid,
                seconds=round(seconds, 3),
                usage=stats,
                uncached_input=stats["tokens"] - stats["cached"] - stats["output"],
                parent_sources=parent_sources,
                assignments=agents,
                answer=answer,
                **transfer,
            )
        )
    )


main()
