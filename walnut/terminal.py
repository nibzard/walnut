import os
import re
import sqlite3
import sys
import time
from contextlib import closing
from pathlib import Path

from rich import box
from rich.console import Console
from rich.markdown import Markdown, TableElement
from rich.padding import Padding
from rich.table import Table
from rich.text import Text

from . import insights, team
from .clock import clock_text
from .db import CHAT_USER
from .local import read_local
from .outbox import deliver
from .schedule import Schedule
from .schedule_sqlite import ScheduleStore

GOLD = "bold #d7a65a"
GREEN = "bold #79b99c"
MUTED = "dim"
HELP = [
    (
        "Conversation",
        [
            ("walnut", "Continue chat · ask before local access"),
            ('walnut "prompt"', "Ask once and return to the shell"),
            ("walnut --new [prompt]", "Start a fresh conversation"),
            ("walnut -c [prompt]", "Continue the latest conversation"),
            ("walnut run [prompt]", "Run one turn for another agent · JSON or --text"),
            ("walnut sessions", "Browse recent conversations"),
            ("walnut log [session]", "Read a transcript"),
        ],
    ),
    (
        "Workspace",
        [
            ("import PATH", "Save a file and load spreadsheet tables"),
            ("artifacts [ID]", "List files or inspect their sources"),
            ("export ID PATH", "Write a saved file"),
            ("sql STATEMENT", "Run SQL as the owner outside the sandbox"),
            ("backup PATH", "Save a consistent SQLite snapshot"),
            ("undo [turn]", "Reverse tracked changes"),
            ("usage [session]", "Inspect tokens, cache hits and time"),
            ("config [key [value]]", "Read or change settings"),
        ],
    ),
    (
        "Automation",
        [
            ("schedule WHEN PROMPT", "Schedule work · see schedule --help"),
            ("schedules", "List upcoming work"),
            ("cancel-schedule ID", "Cancel a schedule and unstarted jobs"),
            ("team --help", "Delegate tasks, send messages and manage peers"),
            ("worker", "Run scheduled and paused work every 10 seconds"),
            ("tick", "Run due jobs and send queued webhooks"),
            ("resume", "Recover open turns and send queued webhooks"),
            ("secret NAME HOSTS", "Read a secret from stdin for comma-separated hosts"),
            ("deliver", "Send queued webhooks"),
        ],
    ),
]
COMMANDS = [
    ("/help", "List chat commands"),
    ("/clock", "Show local time, UTC and Unix time"),
    ("/model", "Choose the workspace model and reasoning effort"),
    ("/new", "Start a conversation"),
    ("/sessions", "Show recent conversations"),
    ("/switch ID", "Open a conversation"),
    ("/resume", "Continue unfinished work"),
    ("/skills", "Browse saved skills"),
    ("/artifacts", "List saved files"),
    ("/memory", "Show saved preferences"),
    ("/remember TEXT", "Save a preference"),
    ("/forget ID", "Remove a saved preference"),
    ("/history", "Show recent turns"),
    ("/files [PATH]", "List saved files or inspect a local path"),
    ("/permissions", "Show active permissions"),
    ("/undo [TURN]", "Review and undo SQLite changes"),
    ("/task PROMPT", "Queue a background task"),
    ("/watch SECONDS PROMPT", "Repeat a task"),
    ("/tasks", "Show schedules and recent results"),
    ("/cancel ID", "Stop a schedule"),
    ("/result JOB", "Read a job result"),
    ("/skill NAME", "Read a saved skill"),
    ("/agents", "Show agent identities and roles"),
    ("/spawn PROMPT", "Queue a child assignment"),
    ("/assign NAME PROMPT", "Queue work for a registered agent"),
    ("/wait ID", "Process an assignment and show its result"),
    ("/send NAME BODY", "Send an agent a message"),
    ("/messages", "Read workspace messages"),
    ("/tree", "Show tasks and dependencies"),
    ("/budget", "Show shared token and time limits"),
    ("/watch task ID", "Follow a delegated task"),
    ("/cancel task ID", "Stop a task tree"),
    ("/results [ID]", "Read delegated results"),
    ("/events", "Show published events"),
    ("/subscribe NAME TOPIC", "Wake an agent on events"),
    ("/facts", "Read current attributed facts"),
    ("/evidence [ID]", "Inspect shared sources"),
    ("/lessons", "Review past teams"),
    ("/rate ID good|bad LESSON", "Rate a team budget"),
    ("/drafts [ID]", "Inspect reusable queries"),
    ("/learn ID NAME", "Save a reviewed draft as a skill"),
    ("/usage", "Show session usage"),
    ("/exit", "Leave chat"),
]


def console():
    return Console(highlight=False, markup=False, emoji=False, no_color="NO_COLOR" in os.environ)


def heading(ui, detail):
    ui.print()
    ui.print(Text.assemble(("  ◐  Walnut", GOLD), ("   " + detail, MUTED)))


def listing(ui, entries):
    table = Table.grid(padding=(0, 3))
    table.add_column(style=GREEN)
    table.add_column()
    for key, value in entries:
        table.add_row("  " + key, value)
    ui.print(table)


def help_page():
    ui = console()
    heading(ui, "A SQLite workspace that remembers your work")
    for title, entries in HELP:
        ui.print("\n  " + title, style="bold")
        listing(ui, entries)
    ui.print("\n  Permissions   --allow-destructive   --allow-delivery   --allow-local")
    ui.print("  Review        --review   Read locally and approve edits and commands")
    ui.print("  YOLO          --yolo   Skip approval for commands, edits, schedules and SQL", style=GOLD)
    ui.print("  Agent mode    walnut run --help\n  Workspace     $WALNUT_DB or ~/.walnut.db\n", style=MUTED)


def rows(data, headers=()):
    if not sys.stdout.isatty():
        if headers:
            print("\t".join(headers))
        for row in data:
            print("\t".join("NULL" if value is None else str(value) for value in row))
        return
    ui = console()
    if headers == ("kind", "model", "calls", "input", "cached", "uncached", "cache_pct", "output", "seconds"):
        headers = ("Model / work", "Calls", "Input", "Cached", "Output", "Time")
        data = (
            (f"{model} · {kind}", f"{calls:,}", f"{tokens:,}", f"{cached:,} ({pct:g}%)", f"{out:,}", f"{secs:g}s")
            for kind, model, calls, tokens, cached, uncached, pct, out, secs in data
        )
    if headers and (len(headers) * 10 > ui.width or "sha256" in headers):
        found = False
        for row in data:
            found = True
            ui.print()
            listing(ui, [(key, "—" if value is None else str(value)) for key, value in zip(headers, row, strict=False)])
        if not found:
            ui.print("  No results yet.", style=MUTED)
        return
    table = Table(box=box.SIMPLE, show_header=bool(headers), header_style=GOLD, padding=(0, 1))
    for title in headers:
        table.add_column(
            title,
            justify="right" if title in {"Calls", "Input", "Cached", "Output", "Time", "Seconds", "Turns"} else "left",
        )
    for row in data:
        table.add_row(*(Text("—", style=MUTED) if v is None else Text(str(v)) for v in row))
    if table.row_count:
        ui.print(table)
    else:
        ui.print("  No results yet.", style=MUTED)


def sessions(store):
    rows(
        store.db.execute(
            "SELECT session, count(*), substr(replace(json_extract(body,'$'),char(10),' '),1,64) "
            f"FROM _log WHERE {CHAT_USER} "
            "GROUP BY session ORDER BY max(id) DESC LIMIT 12"
        ),
        ("Session", "Turns", "Last message"),
    )


def recent_models(names):
    families = {}
    for name in names:
        match = re.fullmatch(r"gpt-(\d+)(?:\.(\d+))?(?:-(astra|sol|terra|luna|mini|nano|pro|codex))?", name)
        if match:
            version = int(match[1]), int(match[2] or 0)
            families.setdefault(match[3], []).append((version, name))
    latest = [sorted(models, reverse=True)[:2] for models in families.values()]
    return [name for family in sorted(latest, reverse=True) for _, name in family]


def select_model(agent, ui):
    from prompt_toolkit.shortcuts import choice

    with ui.status("Loading models…"):
        models = recent_models(agent.api.models())
    if not models:
        ui.print("  No recent GPT models found. Use walnut config model MODEL_ID to set one manually.", style=GOLD)
        return
    current = agent.cfg["model"]
    model = choice(
        "Model · ↑↓ to select · Enter to confirm · Ctrl+C to cancel",
        options=[(name, name) for name in models],
        default=current if current in models else models[0],
    )
    fixed = agent.cfg["effort_mode"] == "fixed"
    effort = choice(
        "Reasoning effort · Ctrl+C to cancel",
        options=[("auto", "Auto · use routing settings"), ("low", "Low"), ("medium", "Medium"), ("high", "High")],
        default=agent.cfg["effort"] if fixed else "auto",
    )
    settings = {"model": model, "effort_mode": "auto" if effort == "auto" else "fixed"}
    if effort != "auto":
        settings["effort"] = effort
    with agent.store.tx():
        agent.db.executemany("INSERT OR REPLACE INTO _config VALUES (?, ?)", settings.items())
    agent.cfg.update(settings)
    ui.print(Text(f"  {model} · effort {effort}", style=GREEN))


def chat_input(store):
    from prompt_toolkit import PromptSession
    from prompt_toolkit.completion import Completer, Completion
    from prompt_toolkit.output import create_output

    class SlashCommands(Completer):
        def get_completions(self, document, complete_event):
            text = document.text_before_cursor
            if not text.startswith("/") or document.text_after_cursor:
                return
            command, space, prefix = text.partition(" ")
            if not space:
                for usage, description in COMMANDS:
                    name = usage.split()[0]
                    if name.startswith(command):
                        yield Completion(name, start_position=-len(command), display=usage, display_meta=description)
                return
            queries = {
                "/wait": "SELECT id FROM _team_tasks ORDER BY id DESC LIMIT 50",
                "/results": "SELECT id FROM _team_tasks WHERE finished IS NOT NULL ORDER BY id DESC LIMIT 50",
                "/send": "SELECT name FROM _team_agents WHERE active",
                "/assign": "SELECT name FROM _team_agents WHERE active AND kind!='temporary'",
                "/skill": "SELECT DISTINCT skill FROM skills ORDER BY skill",
                "/switch": f"SELECT session FROM _log WHERE {CHAT_USER} GROUP BY session ORDER BY max(id) DESC LIMIT 50",
                "/forget": "SELECT id FROM walnut_memory ORDER BY id DESC",
                "/cancel": "SELECT id FROM _schedules WHERE due_at IS NOT NULL ORDER BY id DESC",
                "/result": "SELECT id FROM _jobs WHERE done AND turn_id IS NOT NULL ORDER BY id DESC LIMIT 50",
                "/undo": "SELECT DISTINCT turn FROM _undo ORDER BY turn DESC LIMIT 50",
            }
            if command in queries:
                for (value,) in store.db.execute(queries[command]):
                    if str(value).startswith(prefix):
                        yield Completion(str(value), start_position=-len(prefix))

    output = create_output()
    if hasattr(output, "enable_cpr"):
        output.enable_cpr = False
    return PromptSession(
        "  › ", completer=SlashCommands(), complete_while_typing=True, reserve_space_for_menu=6, output=output
    )


class AdaptiveTable(TableElement):
    def __rich_console__(self, console, options):
        if not self.body or not self.header or not self.header.row:
            yield from super().__rich_console__(console, options)
            return
        headings = self.header.row.cells
        if options.max_width >= max(66, 22 * len(headings)):
            yield from super().__rich_console__(console, options)
            return
        for row in self.body.rows:
            for title, cell in zip(headings, row.cells, strict=False):
                yield Text.assemble((title.content.plain + "  ", GOLD), cell.content)
            yield Text("")


class Answer(Markdown):
    elements = {**Markdown.elements, "table_open": AdaptiveTable}


def usage_line(stats):
    def count(key, unit):
        return f"{stats[key]:,} {unit}" + ("" if stats[key] == 1 else "s")

    tokens = count("tokens", "token")
    if stats["agents"]:
        tokens += f" ({stats['parent_tokens']:,} orchestrator)"
    parts = [count("agents", "agent"), count("calls", "call"), tokens, f"{stats['cached']:,} cached"]
    if stats["artifacts"]:
        parts.append(count("artifacts", "artifact"))
    return " · ".join(parts)


class Progress:
    def __init__(self, db, turn):
        self.db, self.turn = db, turn
        self.label = "Thinking"
        self.started = time.monotonic()
        self.updated = 0
        self.data = None

    def __rich_console__(self, console, options):
        now = time.monotonic()
        yield Text(f"{self.label} · {now - self.started:.0f}s", style=MUTED)
        if now - self.updated > 0.5:
            self.updated = now
            try:
                self.data = insights.stats(self.db, self.turn)
            except sqlite3.Error:
                return
        if self.data:
            stats, tasks = self.data
            for number, name, state, task, _ in tasks[:8]:
                yield Text(f"{number} {state} · {name} · {' '.join(task.split())}", no_wrap=True, overflow="ellipsis")
            if stats["calls"]:
                yield Text(usage_line(stats), style=MUTED)


def chat(store, session, permissions, prompt):
    from .agent import Agent

    ui = console()
    interactive = not prompt
    if interactive:
        reader = chat_input(store)

    def approve(description):
        if status is not None:
            status.stop()
        try:
            ui.print(Text(description, style=GOLD))
            return ui.input("  Type yes to approve this action > ").strip() == "yes"
        finally:
            if status is not None:
                status.start()

    def open_chat(session):
        agent = Agent(store, session, permissions=permissions)
        if interactive:
            agent.approve = approve
            agent.ask_local = "local" not in agent.permissions
            effort = agent.cfg["effort"] if agent.cfg["effort_mode"] == "fixed" or not agent.cfg["route"] else "auto"
            heading(ui, f"{agent.cfg['model']} · effort {effort}")
            ui.print("  " + agent.session + "  ·  " + store.path, style=MUTED)
            if "yolo" in permissions:
                ui.print(
                    "  YOLO · commands, edits, schedules and destructive SQL run without approval", style="bold red"
                )
            elif permissions:
                ui.print("  Allowed in this chat · " + ", ".join(sorted(permissions)), style=GOLD)
            if agent.ask_local:
                ui.print("  Local files and commands · ask before use", style=MUTED)
            previous = store.db.execute(
                "SELECT json_extract(body,'$') FROM _log WHERE session=? AND kind='user' ORDER BY id DESC LIMIT 1",
                (agent.session,),
            ).fetchone()
            if previous:
                ui.print("  Last message   " + " ".join(previous[0].split())[:90], style=MUTED)
            ui.print(
                Text.assemble(
                    ("  /", GREEN),
                    ("  commands   ", MUTED),
                    ("/new", GREEN),
                    ("  fresh chat   ", MUTED),
                    ("Tab", GREEN),
                    ("  complete   ", MUTED),
                    ("Ctrl+D", GREEN),
                    ("  exit\n", MUTED),
                )
            )
        return agent

    status = None

    def work(message):
        nonlocal status
        started = time.monotonic()
        turn = agent.start(message) if message is not None else store.open_turn(agent.session)
        if turn is None:
            ui.print("  No unfinished work.", style=GOLD)
            return 0
        uri = Path(store.path).resolve().as_uri() + "?mode=ro"
        monitor = (
            sqlite3.connect(uri, uri=True, check_same_thread=False, timeout=0.1)
            if store.path != ":memory:"
            else sqlite3.connect(":memory:")
        )
        display = Progress(monitor, turn)
        with closing(monitor), ui.status(display, spinner="dots", spinner_style=GOLD) as status:

            def progress(event):
                line = event.strip()
                if line.startswith("sql:"):
                    line = "Working in SQLite"
                elif line.startswith("effort:"):
                    line = "Thinking"
                display.label = line[:80]

            agent.say = progress
            try:
                answer = agent.run(turn)
            finally:
                status = None
        if answer is None:
            turn = store.open_turn(agent.session)
            if turn is None:
                ui.print("  No unfinished work.", style=GOLD)
                return 0
            if store.db.execute("SELECT 1 FROM _team_waits WHERE turn=?", (turn,)).fetchone():
                ui.print("  Waiting for agents · /tree for status · /budget for limits · /resume to retry", style=GOLD)
            else:
                ui.print("  Paused · run walnut tick when due", style=GOLD)
            return 3
        ui.print(Text.assemble(("  Walnut", GOLD), (f"   {time.monotonic() - started:.1f}s", MUTED)))
        ui.print(Padding(Answer(answer, code_theme="ansi_dark", hyperlinks=False), (0, 2)), width=min(94, ui.width))
        ui.print(Text("  " + usage_line(insights.stats(store.db, turn)[0]), style=MUTED))
        ui.print()
        deliver(store)

    agent = open_chat(session)
    if interactive:
        queue = ScheduleStore(store)
        last_job = store.db.execute(f"SELECT coalesce(max(id),0) FROM _log WHERE {CHAT_USER}").fetchone()[0]
    if prompt and store.open_turn(session) is not None:
        work(None)
        if store.open_turn(session) is not None:
            return 3
    if prompt:
        return work(prompt)
    if store.open_turn(session) is not None:
        ui.print("  Unfinished work · /resume to continue", style=GOLD)
    commands = {usage.split()[0] for usage, _ in COMMANDS}
    interrupted = None
    while True:
        try:
            completed = store.db.execute(
                "SELECT l.id,j.id FROM _log l JOIN _jobs j ON j.turn_id=l.turn "
                "WHERE l.kind='end' AND l.id>? ORDER BY l.id DESC LIMIT 1",
                (last_job,),
            ).fetchone()
            if completed:
                last_job, job = completed
                ui.print(f"  Job {job} finished · /result {job} or /tasks", style=GOLD)
            line = reader.prompt().strip()
            while line.endswith("\\"):
                line = line[:-1] + "\n" + ui.input(Text("  · ", style=MUTED)).rstrip()
            command, _, value = line.partition(" ")
            if not line:
                continue
            interrupted = None
            if command.startswith("/") and command not in commands:
                matches = sorted(name for name in commands if name.startswith(command))
                if len(matches) > 1:
                    ui.print("  Matches · " + "  ".join(matches), style=MUTED)
                    continue
                if matches:
                    line = matches[0] + line[len(command) :]
                    command = matches[0]
            if line in ("/exit", "/quit"):
                return
            if line == "/help":
                listing(ui, COMMANDS)
                ui.print("  End a line with a backslash to keep writing.\n", style=MUTED)
            elif line == "/model":
                select_model(agent, ui)
            elif line == "/new":
                agent = open_chat(None)
            elif line == "/sessions":
                sessions(store)
            elif command == "/switch":
                exists = store.db.execute("SELECT 1 FROM _log WHERE session=? AND kind='user'", (value,)).fetchone()
                if not exists or value.startswith(("agent-", "scheduled-")):
                    ui.print("  Use an ID from /sessions.", style=GOLD)
                else:
                    agent = open_chat(value)
            elif line == "/permissions":
                ui.print("  " + (", ".join(sorted(agent.permissions)) or "Default workspace access"))
                if "yolo" in agent.permissions:
                    ui.print(
                        "  YOLO · commands, edits, schedules and destructive SQL run without approval", style="bold red"
                    )
                if agent.ask_local:
                    ui.print("  Edits and commands require approval for each action.")
                    if "local" not in agent.permissions:
                        ui.print("  Local reads require approval for this chat.")
                if "local" in agent.permissions:
                    ui.print(Text("  Local folder " + os.getcwd()))
            elif line == "/clock":
                ui.print(Text(clock_text()))
            elif line == "/history":
                rows(
                    store.db.execute(
                        "SELECT turn,datetime(at,'unixepoch','localtime'),substr(json_extract(body,'$'),1,120) FROM _log "
                        "WHERE session=? AND kind='user' ORDER BY id DESC LIMIT 20",
                        (agent.session,),
                    ),
                    ("Turn", "Local time", "Question"),
                )
            elif line == "/memory":
                rows(store.db.execute("SELECT id,fact FROM walnut_memory ORDER BY id DESC"), ("ID", "Preference"))
            elif command == "/remember" and value.strip():
                with store.tx():
                    store.db.execute("INSERT OR IGNORE INTO walnut_memory(fact) VALUES (?)", (value.strip(),))
                ui.print("  Saved.")
            elif command == "/forget":
                with store.tx():
                    deleted = store.db.execute("DELETE FROM walnut_memory WHERE id=?", (int(value),)).rowcount
                ui.print("  Removed from preferences. History remains." if deleted else "  Unknown preference.")
            elif command == "/files":
                if not value:
                    rows(agent.workspace.artifacts(), ("ID", "Name", "Format", "Source"))
                agent.local_declined = False
                if agent.allow_reads():
                    data = read_local(value or ".")
                    ui.print(Text(data))
            elif command == "/skill":
                rows(store.db.execute("SELECT section,body FROM skills WHERE skill=?", (value,)), ("Section", "Body"))
            elif command == "/undo":
                turn = int(value) if value else store.db.execute("SELECT max(turn) FROM _undo").fetchone()[0]
                changes = store.db.execute("SELECT count(*) FROM _undo WHERE turn=?", (turn,)).fetchone()[0]
                if not changes:
                    ui.print("  Nothing to undo.")
                elif (
                    "yolo" in agent.permissions
                    or ui.input(f"  Undo {changes} SQLite changes from turn {turn}? Type yes > ") == "yes"
                ):
                    ui.print(f"  Reversed {store.undo(turn)[1]} changes.")
            elif command in ("/watch", "/cancel") and value.startswith("task "):
                job = int(value[5:])
                if command == "/cancel":
                    team.command(store, ["cancel", str(job)])
                    ui.print(f"  Cancelled open assignments under task {job}.")
                else:
                    previous = None
                    while True:
                        current = team.results(store.db, [job])
                        if not current:
                            raise ValueError("unknown task")
                        if current != previous:
                            rows(current, ("Task", "State", "Result"))
                            previous = current
                        if current[0][1] not in team.OPEN:
                            break
                        time.sleep(1)
            elif command in (
                "/evidence",
                "/drafts",
                "/lessons",
                "/learn",
                "/rate",
                "/agents",
                "/spawn",
                "/assign",
                "/send",
                "/messages",
                "/tree",
                "/budget",
                "/results",
                "/events",
                "/subscribe",
                "/facts",
                "/wait",
            ):
                data = team.command(store, [command[1:], *value.split()], agent.session)
                if isinstance(data, list) and data and isinstance(data[0], dict):
                    rows([list(item.values()) for item in data], tuple(data[0]))
                elif command == "/wait":
                    rows(data, ("Task", "State", "Result"))
                elif command in ("/spawn", "/assign"):
                    ui.print(f"  Task {data['task']} queued · /wait {data['task']} or run uv run walnut worker")
                else:
                    ui.print(Text(str(data)))
            elif command in ("/task", "/watch"):
                interval = None
                if command == "/watch":
                    seconds, _, value = value.partition(" ")
                    interval = int(seconds)
                schedule = Schedule(int(time.time()), value, interval)
                number = queue.add(schedule)
                ui.print(f"  Schedule {number} queued. Run uv run walnut worker in another terminal.")
            elif command == "/cancel":
                queue.cancel(int(value))
                ui.print("  Schedule stopped. Started jobs can finish.")
            elif line == "/tasks":
                rows((r for r in queue.schedules() if r[1]), ("ID", "Next UTC", "Seconds", "Cadence", "Zone", "Task"))
                rows(
                    store.db.execute(
                        "SELECT j.id,j.schedule_id,CASE WHEN j.done AND j.turn_id IS NULL THEN 'cancelled' "
                        "WHEN j.done THEN 'done' WHEN j.turn_id IS NULL THEN 'queued' ELSE 'open' END, "
                        "substr(json_extract(l.body,'$.answer'),1,150) FROM _jobs j LEFT JOIN _log l "
                        "ON l.session='scheduled-'||j.id AND l.turn=j.turn_id AND l.kind='end' ORDER BY j.id DESC LIMIT 15"
                    ),
                    ("Job", "Schedule", "State", "Result"),
                )
                rows(store.open_turns(), ("Open session", "Turn"))
            elif command == "/result":
                result = store.db.execute(
                    "SELECT json_extract(l.body,'$.answer') FROM _jobs j JOIN _log l ON l.turn=j.turn_id AND l.kind='end' WHERE j.id=?",
                    (int(value),),
                ).fetchone()
                ui.print(Text(result[0] if result else "No result yet. Check /tasks."))
            elif line == "/skills":
                rows(store.db.execute("SELECT skill,section FROM skills ORDER BY skill,section"), ("Skill", "Section"))
            elif line == "/artifacts":
                rows(agent.workspace.artifacts(), ("ID", "Name", "Format", "Source"))
            elif line == "/usage":
                rows(
                    store.db.execute(
                        "SELECT model,count(*),sum(tok_in),sum(cached),sum(tok_out),round(sum(secs),2) FROM _usage WHERE session=? GROUP BY model",
                        (agent.session,),
                    ),
                    ("Model", "Calls", "Input", "Cached", "Output", "Seconds"),
                )
            elif line == "/resume":
                work(None)
            elif line.startswith("/") and command[1:].isalpha() and not value:
                ui.print("  Unknown command · /help lists commands", style=GOLD)
            elif store.open_turn(agent.session) is not None:
                ui.print("  Use /resume for unfinished work or /new for a fresh chat.", style=GOLD)
            else:
                work(line)
        except EOFError:
            ui.print()
            return
        except KeyboardInterrupt:
            now = time.monotonic()
            if interrupted is not None and now - interrupted <= 2:
                return
            interrupted = now
            ui.print(
                "\n  Interrupted · press Ctrl+C again within 2 seconds to exit · /resume for unfinished work",
                style=MUTED,
            )
        except Exception as error:
            ui.print("  " + str(error), style="bold red")
