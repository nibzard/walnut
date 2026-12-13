import argparse
import json
import os
import sys
import time
from pathlib import Path
from zoneinfo import ZoneInfoNotFoundError

from . import peers, team
from .db import CHAT_USER, DEFAULTS, Store
from .outbox import deliver
from .schedule import Schedule, calendar_schedule, parse_due
from .schedule_sqlite import ScheduleStore
from .workspace import Workspace


def last_session(store):
    row = store.db.execute(f"SELECT session FROM _log WHERE {CHAT_USER} ORDER BY id DESC LIMIT 1").fetchone()
    return row and row[0]


def show(store, session):
    for _, turn, kind, body in store.rows(session):
        if kind in ("user", "reflect"):
            print(f"\n[{turn}] › {body}")
        elif kind == "model":
            for item in body:
                if item["type"] == "function_call":
                    name = item.get("name", "sql")
                    args = json.loads(item["arguments"])
                    code = args.get("code", args.get("query"))
                    print(f"  {name}: {code}" if isinstance(code, str) else f"  {name}")
                elif item["type"] == "message":
                    print("".join(c.get("text", "") for c in item["content"]))
        elif kind == "result":
            out = body["output"]
            print("    " + out[:300].replace("\n", "\n    ") + ("…" if len(out) > 300 else ""))
        elif kind in ("route", "summary"):
            print(f"  ({kind}: {body.get('effort') or body.get('text', '')[:200]})")


def run_turns(store, turns):
    from .agent import Agent, LeaseLost

    failed = False
    for session, turn in turns:
        if session.startswith(team.PREFIX) and team.parent_task(store.db, session):
            continue
        try:
            answer = Agent(store, session).run(turn)
            if answer is not None:
                print(answer)
        except LeaseLost:
            continue
        except Exception as error:
            print(f"{session}: {error}", file=sys.stderr)
            failed = True
    return int(failed)


def require_args(args, size):
    if len(args) != size:
        raise SystemExit(f"incorrect number of arguments for walnut {args[0]}")


def dispatch(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    path = os.environ.get("WALNUT_DB", "~/.walnut.db")
    permissions = set()
    while args and args[0] in {"--allow-destructive", "--allow-delivery", "--allow-local", "--review", "--yolo"}:
        flag = args.pop(0)
        if flag == "--yolo":
            permissions.add("yolo")
        elif flag == "--review":
            permissions.update(("local", "review"))
        else:
            permissions.add(flag.removeprefix("--allow-"))
    cmd = args[0] if args else None

    if "yolo" in permissions and "review" in permissions:
        raise SystemExit("choose either --review or --yolo")
    if "yolo" in permissions and cmd in ("worker", "tick", "resume"):
        raise SystemExit("--yolo applies only to new requests")
    if "review" in permissions and (
        args not in ([], ["--new"], ["-c"]) or not sys.stdin.isatty() or not sys.stdout.isatty()
    ):
        raise SystemExit("--review requires interactive chat without a prompt")
    if cmd in ("run", "--non-interactive", "--json"):
        from .run import run

        return run(args[1:], path, permissions)
    from .terminal import chat, help_page, sessions
    from .terminal import rows as print_rows

    if cmd in ("-h", "--help"):
        return help_page()
    store = Store(Path(path).expanduser())
    if cmd == "team":
        output = team.command(store, args[1:])
        print(output if isinstance(output, str) else json.dumps(output, ensure_ascii=False, indent=2))
    elif cmd == "sessions":
        require_args(args, 1)
        sessions(store)
    elif cmd == "import":
        require_args(args, 2)
        artifact, tables = Workspace(store).ingest(Path(args[1]))
        print_rows([(artifact, *tables)])
    elif cmd == "artifacts":
        workspace = Workspace(store)
        if len(args) == 1:
            print_rows(workspace.artifacts(), ("ID", "Name", "Format", "Source") if sys.stdout.isatty() else ())
        else:
            require_args(args, 2)
            print_rows(
                workspace.provenance(int(args[1])),
                ("id", "name", "format", "url", "session", "turn", "sha256", "created", "input_ids"),
            )
    elif cmd == "export":
        require_args(args, 3)
        data = Workspace(store).read(int(args[1]))
        if Path(args[2]).suffix.lower() in {".svg", ".html", ".htm"}:
            print(
                "This file can contain active content. Inspect it as text before opening it in a browser.",
                file=sys.stderr,
            )
        with Path(args[2]).open("xb") as file:
            file.write(data)
    elif cmd == "backup":
        require_args(args, 2)
        store.backup(Path(args[1]))
    elif cmd == "usage":
        if len(args) > 2:
            raise SystemExit("usage: walnut usage [SESSION]")
        session = args[1] if len(args) == 2 else None
        headers = ("kind", "model", "calls", "input", "cached", "uncached", "cache_pct", "output", "seconds")
        print_rows(
            store.db.execute(
                "SELECT kind, model, count(*), sum(tok_in), sum(cached), sum(tok_in-cached), "
                "coalesce(round(100.0*sum(cached)/nullif(sum(tok_in),0),1),0), sum(tok_out), round(sum(secs), 2) "
                "FROM _usage WHERE (? IS NULL OR session = ?) GROUP BY kind, model ORDER BY kind, model",
                (session, session),
            ),
            headers,
        )
    elif cmd == "schedule":
        parser = argparse.ArgumentParser(prog="walnut schedule")
        parser.add_argument("when", help="ISO 8601 date and time with a UTC offset")
        recurrence = parser.add_mutually_exclusive_group()
        recurrence.add_argument("--every", type=int, help="repeat interval in seconds")
        recurrence.add_argument("--calendar", choices=["daily", "weekly"])
        parser.add_argument("--zone", help="time zone for calendar schedules, such as Europe/Zagreb")
        parser.add_argument("prompt", nargs="+")
        values = parser.parse_intermixed_args(args[1:])
        try:
            if bool(values.zone) != bool(values.calendar):
                raise ValueError("use --calendar and --zone together")
            prompt = " ".join(values.prompt)
            if values.calendar:
                schedule = calendar_schedule(values.when, prompt, values.calendar, values.zone)
            else:
                schedule = Schedule(parse_due(values.when), prompt, values.every)
        except (ValueError, OverflowError, ZoneInfoNotFoundError) as error:
            parser.error(str(error))
        print(ScheduleStore(store).add(schedule))
    elif cmd == "schedules":
        require_args(args, 1)
        print_rows(
            ScheduleStore(store).schedules(), ("id", "next UTC", "interval seconds", "cadence", "zone", "prompt")
        )
    elif cmd == "cancel-schedule":
        require_args(args, 2)
        ScheduleStore(store).cancel(int(args[1]))
    elif cmd in ("tick", "worker"):
        require_args(args, 1)
        from .agent import Agent
        from .scheduler import tick

        queue = ScheduleStore(store)
        workspace = Workspace(store)
        if cmd == "worker":
            print("Watching scheduled work every 10 seconds. Press Ctrl+C to stop.", flush=True)
        while True:
            sync = peers.sync(store)
            for error in sync["errors"]:
                print(error, file=sys.stderr)
            status = tick(
                queue,
                lambda session: Agent(store, session, permissions=permissions & {"local"}),
                emit=lambda answer: print(answer, flush=True),
                report=lambda error: print(error, file=sys.stderr),
            )
            team.run_due(store)
            wake_status = run_turns(store, workspace.awake(time.time()))
            if cmd == "tick":
                deliver(store)
                return max(status, wake_status, int(bool(sync["errors"])))
            time.sleep(10)
    elif cmd == "resume":
        team.run_due(store)
        status = run_turns(store, store.open_turns())
        deliver(store)
        return status
    elif cmd == "undo":
        turn, n = store.undo(int(args[1]) if len(args) > 1 else None)
        print(f"undid turn {turn}: {n} changes" if n else "nothing to undo")
    elif cmd == "log":
        show(store, args[1] if len(args) > 1 else last_session(store))
    elif cmd == "sql":
        cur = store.db.execute(" ".join(args[1:]))
        if cur.description:
            print_rows(cur, tuple(d[0] for d in cur.description) if sys.stdout.isatty() else ())
    elif cmd == "config":
        if len(args) > 1 and args[1] in ("reflect", "learn_after"):
            raise SystemExit("automatic reflection has been removed")
        if len(args) == 3:
            value = args[2]
            if isinstance(DEFAULTS.get(args[1]), int | float):
                try:
                    value = type(DEFAULTS[args[1]])(value)
                except ValueError:
                    value = -1
                if not 0 <= value < float("inf"):
                    raise SystemExit(f"{args[1]} must be a nonnegative number")
            with store.tx():
                store.db.execute("INSERT OR REPLACE INTO _config VALUES (?, ?)", (args[1], value))
        for k, v in store.config().items():
            if len(args) < 2 or k == args[1]:
                print(f"{k} = {v}" + ("" if k in DEFAULTS and DEFAULTS[k] == v else "  (set)"))
    elif cmd == "secret":
        with store.tx():
            store.db.execute(
                "INSERT OR REPLACE INTO _secrets VALUES (?, ?, ?)", (args[1], sys.stdin.readline().strip(), args[2])
            )
        print(f"stored {args[1]} for {args[2]}")
    elif cmd == "deliver":
        print(f"sent {deliver(store)}")
    else:
        new = args[:1] == ["--new"]
        if args[:1] in (["--new"], ["-c"]):
            args = args[1:]
        session = None if new else last_session(store)
        prompt = " ".join(args)
        if not sys.stdin.isatty() and (piped := sys.stdin.read().strip()):
            prompt = f"{prompt}\n\n{piped}".strip()
        if sys.stdout.isatty() and sys.stdin.isatty():
            return chat(store, session, permissions, prompt)
        if not prompt:
            return
        from .agent import Agent

        agent = Agent(store, session, answer=lambda a: print(a, flush=True), permissions=permissions)
        if session is not None:
            agent.resume()
            if store.open_turn(session) is not None:
                raise SystemExit("this session is paused; use walnut tick when it is due")
        if agent.ask(prompt) is None:
            print(f"Paused session {agent.session}")
        deliver(store)


def main(argv=None):
    try:
        return dispatch(argv)
    except KeyboardInterrupt:
        print("\nInterrupted. Use walnut resume to continue unfinished work.", file=sys.stderr)
        return 130
    except Exception as error:
        print(f"Walnut · {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
