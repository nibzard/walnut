import argparse
import json
import re
import sys
import uuid
from contextlib import closing
from pathlib import Path

from . import insights
from .agent import Agent, LeaseLost
from .db import Store


class Arguments(argparse.ArgumentParser):
    def error(self, message):
        raise ValueError(message)


def run(args, path, permissions):
    parser = Arguments(
        prog="walnut run",
        allow_abbrev=False,
        description="Run one turn without a terminal. Write one JSON object to stdout.",
    )
    parser.add_argument("--session", metavar="ID", help="create or continue a named agent conversation")
    parser.add_argument("--resume", action="store_true", help="resume the open turn in --session without new input")
    parser.add_argument("--db", default=path, help="use a separate SQLite workspace")
    formats = parser.add_mutually_exclusive_group()
    formats.add_argument("--text", action="store_true", help="write only the answer and send diagnostics to stderr")
    formats.add_argument("--json", action="store_true", help="return JSON (default)")
    parser.add_argument(
        "--yolo", action="store_true", help="auto-approve local actions, scheduling and destructive SQL for a new turn"
    )
    permission_names = ("destructive", "delivery", "local")
    for permission in permission_names:
        parser.add_argument("--allow-" + permission, action="store_true")
    parser.add_argument("prompt", nargs="?", help="quoted prompt or - for stdin. Omit to read a pipe")
    reply = dict(status="error", session=None, turn=None, answer=None, artifacts=[], error=None)
    text = "--text" in args and "--json" not in args
    code = 2
    try:
        options = parser.parse_args(args)
        text = options.text
        session = options.session if options.session is not None else uuid.uuid4().hex
        if re.fullmatch(r"team-[0-9]+(?:-[a-f0-9]{32})?", session):
            parser.error("this session ID is reserved for delegated tasks")
        if not re.fullmatch(r"[a-zA-Z0-9._-]{1,56}", session):
            parser.error("use 1–56 letters, digits, dots, underscores or hyphens for the session ID")
        reply["session"] = session
        if options.yolo:
            permissions.add("yolo")
        if options.resume:
            if "yolo" in permissions:
                parser.error("--yolo applies only to new requests")
            if not options.session or options.prompt is not None:
                parser.error("--resume requires --session ID and no prompt")
        else:
            prompt = options.prompt
            if prompt in (None, "-"):
                if sys.stdin.isatty():
                    parser.error("provide a quoted prompt or pipe text to walnut run")
                prompt = sys.stdin.read()
            if not prompt.strip():
                parser.error("the prompt is empty")
        permissions.update(p for p in permission_names if getattr(options, "allow_" + p))
        code = 1
        store = Store(Path(options.db).expanduser())
        with closing(store.db) as db:
            agent = Agent(store, "agent-" + session, say=lambda _: None, permissions=permissions)
            if options.resume:
                turn = store.open_turn(agent.session)
                if turn is None:
                    code = 2
                    parser.error("no open turn for this session")
            else:
                turn = agent.start(prompt)
            reply["turn"] = turn
            answer = agent.run(turn)
            reply["artifacts"] = [
                dict(id=i, name=n, format=f)
                for i, n, f in db.execute("SELECT id,name,format FROM _artifacts WHERE turn_id=? ORDER BY id", (turn,))
            ]
            reply["usage"] = insights.stats(db, turn)[0]
            reply.update(status="paused" if answer is None else "ok", answer=answer)
            code = 3 if answer is None else 0
    except KeyboardInterrupt:
        reply["error"], code = "interrupted", 130
    except LeaseLost:
        reply["error"], code = (
            f"Session {session} is busy or unfinished. Use --session {session} --resume to recover it.",
            4,
        )
    except Exception as error:
        reply["error"] = str(error) or type(error).__name__
    if text:
        if code:
            print(reply["error"] or f"Paused session {reply['session']}", file=sys.stderr)
        else:
            print(reply["answer"])
    else:
        print(json.dumps(reply, ensure_ascii=False))
    return code
