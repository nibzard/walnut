import os
import sys
import time

from rich import box
from rich.console import Console
from rich.markdown import Markdown
from rich.padding import Padding
from rich.table import Table
from rich.text import Text

from .agent import Agent
from .outbox import deliver

GOLD = "bold #d7a65a"
GREEN = "bold #79b99c"
MUTED = "dim"
HELP = [
    ("Conversation", [
        ("walnut", "Open chat · continue the latest conversation"),
        ('walnut "prompt"', "Ask once and return to the shell"),
        ("walnut --new [prompt]", "Start a fresh conversation"),
        ("walnut -c [prompt]", "Continue the latest conversation"),
        ("walnut run [prompt]", "Run one turn for another agent · JSON or --text"),
        ("walnut sessions", "Browse recent conversations"),
        ("walnut log [session]", "Read a transcript")]),
    ("Workspace", [
        ("import PATH", "Save a file and load spreadsheet tables"),
        ("artifacts [ID]", "List files or inspect their sources"),
        ("export ID PATH", "Write a saved file"),
        ("sql STATEMENT", "Run SQL as the owner outside the sandbox"),
        ("backup PATH", "Save a consistent SQLite snapshot"),
        ("undo [turn]", "Reverse tracked changes"),
        ("usage [session]", "Inspect tokens, cache hits and time"),
        ("config [key [value]]", "Read or change settings")]),
    ("Automation", [
        ("schedule WHEN PROMPT", "Schedule work · see schedule --help"),
        ("schedules", "List upcoming work"),
        ("cancel-schedule ID", "Cancel a schedule and unstarted jobs"),
        ("tick", "Run due jobs and send queued webhooks"),
        ("resume", "Recover open turns and send queued webhooks"),
        ("secret NAME HOSTS", "Read a secret from stdin for comma-separated hosts"),
        ("deliver", "Send queued webhooks")]),
]
COMMANDS = [
    ("/new", "Start a conversation"), ("/sessions", "Show recent conversations"),
    ("/switch ID", "Open a conversation"), ("/resume", "Continue unfinished work"),
    ("/skills", "Browse saved skills"), ("/artifacts", "List saved files"),
    ("/usage", "Show session usage"), ("/exit", "Leave chat"),
]


def console():
    return Console(highlight=False, markup=False, emoji=False, no_color="NO_COLOR" in os.environ)


def heading(ui, detail):
    ui.print()
    ui.print(Text.assemble(("  ◒  Walnut", GOLD), ("   " + detail, MUTED)))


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
    ui.print("\n  Permissions   --allow-destructive   --allow-delivery")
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
        data = ((f"{model} · {kind}", f"{calls:,}", f"{tokens:,}", f"{cached:,} ({pct:g}%)", f"{out:,}", f"{secs:g}s")
                for kind, model, calls, tokens, cached, uncached, pct, out, secs in data)
    if headers and (len(headers) * 10 > ui.width or "sha256" in headers):
        found = False
        for row in data:
            found = True
            ui.print()
            listing(ui, [(key, "—" if value is None else str(value)) for key, value in zip(headers, row)])
        if not found:
            ui.print("  No results yet.", style=MUTED)
        return
    table = Table(box=box.SIMPLE, show_header=bool(headers), header_style=GOLD, padding=(0, 1))
    for title in headers:
        table.add_column(title, justify="right" if title in {"Calls","Input","Cached","Output","Time","Seconds","Turns"} else "left")
    for row in data:
        table.add_row(*(Text("—", style=MUTED) if v is None else Text(str(v)) for v in row))
    if table.row_count:
        ui.print(table)
    else:
        ui.print("  No results yet.", style=MUTED)


def sessions(store):
    rows(store.db.execute(
        "SELECT session, count(*), substr(replace(json_extract(body,'$'),char(10),' '),1,64) "
        "FROM _log WHERE kind='user' AND session NOT GLOB 'scheduled-*' AND session NOT GLOB 'agent-*' "
        "GROUP BY session ORDER BY max(id) DESC LIMIT 12"), ("Session", "Turns", "Last message"))


def chat(store, session, permissions, prompt):
    ui = console()
    interactive = not prompt
    if interactive:
        try:
            import readline
            commands = [key.split()[0] for key, _ in COMMANDS] + ["/help"]
            readline.set_completer_delims(" ")
            readline.set_completer(lambda prefix, index: ([c for c in commands if c.startswith(prefix)] + [None])[index])
            readline.parse_and_bind("bind ^I rl_complete" if "libedit" in readline.__doc__ else "tab: complete")
        except ImportError:
            pass

    def open_chat(session):
        agent = Agent(store, session, permissions=permissions)
        if interactive:
            heading(ui, agent.cfg["model"])
            ui.print("  " + agent.session + "  ·  " + store.path, style=MUTED)
            if permissions:
                ui.print("  Allowed in this chat · " + ", ".join(sorted(permissions)), style=GOLD)
            previous = store.db.execute("SELECT json_extract(body,'$') FROM _log WHERE session=? AND kind='user' ORDER BY id DESC LIMIT 1",
                                        (agent.session,)).fetchone()
            if previous:
                ui.print("  Last message   " + " ".join(previous[0].split())[:90], style=MUTED)
            ui.print(Text.assemble(("  /help", GREEN), ("  commands   ", MUTED), ("/new", GREEN), ("  fresh chat   ", MUTED),
                                   ("Tab", GREEN), ("  complete   ", MUTED), ("Ctrl+D", GREEN), ("  exit\n", MUTED)))
        return agent

    def work(message):
        started = time.monotonic()
        with ui.status("Thinking", spinner="dots", spinner_style=GOLD) as status:
            def progress(event):
                line = event.strip()
                if line.startswith("sql:"):
                    line = "Working in SQLite"
                elif line.startswith("effort:"):
                    line = "Thinking"
                status.update(Text(line[:80], style=MUTED))
            agent.say = progress
            answer = agent.ask(message) if message is not None else agent.resume()
        if answer is None:
            paused = agent.session in dict(store.open_turns())
            ui.print("  Paused · run walnut tick when due" if paused else "  No unfinished work.", style=GOLD)
            return 3 if paused else 0
        ui.print(Text.assemble(("  Walnut", GOLD), (f"   {time.monotonic()-started:.1f}s", MUTED)))
        ui.print(Padding(Markdown(answer, code_theme="ansi_dark", hyperlinks=False), (0, 2)), width=min(94, ui.width))
        ui.print()
        deliver(store)

    agent = open_chat(session)
    if prompt and session in dict(store.open_turns()):
        work(None)
        if session in dict(store.open_turns()):
            return 3
    if prompt:
        return work(prompt)
    if session in dict(store.open_turns()):
        ui.print("  Unfinished work · /resume to continue", style=GOLD)
    while True:
        try:
            line = ui.input(Text("  › ", style=GREEN)).strip()
            while line.endswith("\\"):
                line = line[:-1] + "\n" + ui.input(Text("  · ", style=MUTED)).rstrip()
            command, _, value = line.partition(" ")
            if not line:
                continue
            if line in ("/exit", "/quit"):
                return
            if line == "/help":
                listing(ui, COMMANDS)
                ui.print("  End a line with a backslash to keep writing.\n", style=MUTED)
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
            elif line == "/skills":
                rows(store.db.execute("SELECT skill,section FROM skills ORDER BY skill,section"), ("Skill","Section"))
            elif line == "/artifacts":
                rows(agent.workspace.artifacts(), ("ID","Name","Format","Source"))
            elif line == "/usage":
                rows(store.db.execute("SELECT model,count(*),sum(tok_in),sum(cached),sum(tok_out),round(sum(secs),2) FROM _usage WHERE session=? GROUP BY model",
                                      (agent.session,)), ("Model","Calls","Input","Cached","Output","Seconds"))
            elif line == "/resume":
                work(None)
            elif line.startswith("/") and command[1:].isalpha() and not value:
                ui.print("  Unknown command · /help lists commands", style=GOLD)
            elif agent.session in dict(store.open_turns()):
                ui.print("  Use /resume for unfinished work or /new for a fresh chat.", style=GOLD)
            else:
                work(line)
        except EOFError:
            ui.print()
            return
        except KeyboardInterrupt:
            ui.print("\n  Interrupted · /resume for unfinished work or /exit to leave", style=MUTED)
        except Exception as error:
            ui.print("  " + str(error), style="bold red")
