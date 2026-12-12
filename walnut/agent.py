"""The durable loop. Every step is a row in _log, written in the same transaction as its effect, so a run that dies
anywhere goes on from its last row: the history is a query, and the process holds nothing that matters."""
from contextlib import contextmanager
import hashlib
import json
import os
import re
import sqlite3 as sq
import sys
import time
import uuid
from pathlib import Path

from . import openai
from .db import DESTRUCTIVE
from .decisions import decisions
from .exec_runtime import run_lua
from .workspace import Workspace
from .work_tools import TOOLS, apply, prepare

PROMPT = (Path(__file__).parent / "PROMPT.md").read_text()
HISTORY = {"user", "reflect", "model", "result"}  # the kinds of _log row the model sees; the rest are the harness's

# Luna's questions. Each is answered in a fraction of a second, with no text generated.
EFFORT = {"type": "choice", "name": "effort", "instructions": "How much careful reasoning does the assistant need for its next reply to this message?",
          "choices": [{"value": "low", "description": "Small talk, a lookup, or a simple single-step request."},
                      {"value": "medium", "description": "A few steps, some judgment, or modest analysis."},
                      {"value": "high", "description": "Hard reasoning, careful planning, many steps, or high stakes."}]}
SUMMARISE = ("(From the harness.) The conversation is long. Write a summary that lets you continue: what was asked, what was done "
             "and decided, key database IDs, verified results and open work. Keep it under 500 words. No tool calls.")


def statements(code):
    start = 0
    trivia = re.compile(r"(?:[;\s]|--[^\n]*|/\*.*?\*/)*", re.S)
    while start < len(code):
        start = trivia.match(code, start).end()
        if start == len(code):
            break
        end = code.find(";", start)
        while end >= 0 and not sq.complete_statement(code[start:end + 1]):
            end = code.find(";", end + 1)
        if end < 0:
            yield code[start:]
            break
        yield code[start:end + 1]
        start = end + 1


def cell(v):
    if v is None:
        return "NULL"
    if isinstance(v, bytes):
        return f"<{len(v)} bytes>"
    return str(v).replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def render(cols, rows, changed, cfg):
    if not cols:
        return f"ok, {changed} rows changed"
    cap, more = cfg["max_rows"], len(rows) > cfg["max_rows"]
    out = "\n".join(["\t".join(cols)] + ["\t".join(map(cell, r)) for r in rows[:cap]]) if rows else "(no rows)"
    if len(out) > cfg["max_chars"]:
        out = out[:cfg["max_chars"]] + f"\n… cut at {cfg['max_chars']} characters: fewer columns, or substr()"
    if more:
        out += f"\n… more than {cap} rows: LIMIT/OFFSET or a narrower WHERE"
    return out


def texts(items):
    return "\n".join(c["text"] for i in items if i.get("type") == "message" for c in i.get("content", []) if c.get("type") == "output_text").strip()


class LeaseLost(RuntimeError):
    pass


class Agent:
    def __init__(self, store, session=None, api=None, say=None, answer=None, hook=None, permissions=()):
        self.store, self.db, self.api = store, store.db, api or openai.API()
        self.cfg = store.config()
        self.session = session or time.strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:4]
        self.owner = f"{os.getpid()}-{uuid.uuid4().hex}"
        self.say = say or (lambda s: print(s, file=sys.stderr, flush=True))
        self.answer = answer or (lambda s: None)
        self.hook = hook or (lambda point: None)  # tests crash here
        self.workspace = Workspace(store)
        self.permissions = frozenset(permissions)

    # Turns

    def ask(self, text):
        """Run one message to its end, and return the answer."""
        return self.run(self.start(text))

    def start(self, text):
        with self.store.tx():
            latest = self.db.execute(
                "SELECT kind FROM _log WHERE session = ? ORDER BY id DESC LIMIT 1", (self.session,)
            ).fetchone()
            if latest and latest[0] != "end":
                raise LeaseLost(f"session {self.session} has an unfinished turn")
            if not latest:
                self.store.log(self.session, 0, "system", self._prompt())
            turn = self.store.log(self.session, 0, "user", text)
            self.db.execute("UPDATE _log SET turn = id WHERE id = ?", (turn,))
            if self.permissions:
                self.store.log(self.session, turn, "permissions", sorted(self.permissions))
        return turn

    @contextmanager
    def _owned_tx(self):
        with self.store.tx():
            if not self.store.renew(self.session, self.owner, self.cfg["lease"]):
                raise LeaseLost(self.session)
            yield

    def run(self, turn):
        """Drive a turn from wherever its log stops. Each pass reads the log, takes one step, and writes it."""
        if not self.store.claim(self.session, self.owner, self.cfg["lease"]):
            raise LeaseLost(f"session {self.session} is run by another worker")
        try:
            while True:
                rows = self.store.rows(self.session, turn=turn)
                kinds, (_, _, last, body) = [r[2] for r in rows], rows[-1]
                if last == "end":
                    return body["answer"]
                with self._owned_tx():
                    now = time.time()
                    if self.workspace.sleeping(turn, now):
                        return None
                if "reflect" in kinds:
                    self._finish(turn, rows[:kinds.index("reflect")])
                elif pending := self._pending(rows):
                    permissions = next((p for _, _, kind, p in rows if kind == "permissions"), ())
                    for call in pending:
                        if self._execute(turn, call, permissions):
                            break
                elif last == "model":
                    self._finish(turn, rows)
                elif "route" not in kinds:
                    self._route(turn, rows)
                else:
                    self._compact(turn, rows)
                    self._model(turn, rows)
        finally:
            self.store.release(self.session, self.owner)

    def resume(self):
        """Finish this session's turn that a crash left open, if there is one."""
        for session, turn in self.store.open_turns():
            if session == self.session:
                self.say(f"  resuming turn {turn}")
                return self.run(turn)

    # Steps

    def _model(self, turn, rows):
        effort = next(b["effort"] for _, _, k, b in rows if k == "route")
        started = time.monotonic()
        r = self.api.respond(self.cfg["model"], self._instructions(), self._history(), TOOLS, effort, self.session)
        self.hook("model")
        out = [{k: v for k, v in item.items() if k != "status"} for item in r["output"]]
        with self._owned_tx():
            self.store.log(self.session, turn, "model", out)
            self.store.usage(self.session, "model", self.cfg["model"], r.get("usage", {}), time.monotonic() - started)
        if (said := texts(out)) and any(i["type"] == "function_call" for i in out):
            self.say(f"  {said}")

    def _skill(self, turn, call_id, skill):
        with self._owned_tx():
            key = (turn, call_id)
            saved = self.db.execute("SELECT language, code FROM _skill_runs WHERE turn=? AND call_id=?", key).fetchone()
            if saved:
                return saved
            programs = self.db.execute(
                "SELECT section, body FROM skills WHERE skill=? AND section IN ('sql','lua')", (skill,)
            ).fetchall()
            if len(programs) != 1:
                raise ValueError("the skill needs exactly one executable section named sql or lua")
            language, code = programs[0]
            version = hashlib.sha256((language + chr(0) + code).encode()).hexdigest()
            self.db.execute(
                "INSERT INTO _skill_runs(turn,call_id,skill,language,code,version,usage_id) "
                "VALUES (?,?,?,?,?,?,(SELECT max(id) FROM _usage WHERE session=? AND kind='model'))",
                (*key, skill, language, code, version, self.session))
            return language, code

    def _execute(self, turn, call, permissions):
        name = call.get("name", "sql")
        try:
            args = json.loads(call["arguments"])
            if name == "exec":
                if args["language"] == "skill":
                    args["language"], args["code"] = self._skill(turn, call["call_id"], args["code"])
                    call = dict(call, started=time.monotonic())
                if args["language"] == "sql":
                    return self._call(turn, call, args["code"], permissions)
                if args["language"] != "lua":
                    raise ValueError("use SQL or Lua")
                result = run_lua(args["code"])
                if isinstance(result, dict) and "operation" in result:
                    name, args = result["operation"], result["arguments"]
                    if not isinstance(name, str) or not isinstance(args, dict):
                        raise ValueError("return request(operation, arguments)")
                else:
                    with self._owned_tx():
                        self._result(turn, call, json.dumps(result, ensure_ascii=False)[:self.cfg["max_chars"]])
                    return False
            elif name == "sql":
                return self._call(turn, call, args["query"], permissions)
            if name in ("decide", "choose", "decide_batch"):
                output = decisions(self, turn, call["call_id"], name, args)
                with self._owned_tx():
                    self._result(turn, call, output)
                return False
            prepared = prepare(name, args, self._search)
            failure = None
        except (ValueError, KeyError, TypeError, OSError, LookupError, sq.Error, openai.APIError) as error:
            failure = str(error)
        with self._owned_tx():
            self.db.execute("SAVEPOINT work_tool")
            try:
                if failure is not None:
                    raise ValueError(failure)
                out = apply(self.workspace, name, args, prepared, self.session, turn)
                self.db.execute("RELEASE work_tool")
            except (sq.Error, ValueError, KeyError, TypeError, OverflowError) as error:
                failure = str(error)
                self._rollback("work_tool")
                out = f"error: {error}"
            self._result(turn, call, out[:self.cfg["max_chars"]], failure is None)
            return name == "sleep_until" and not out.startswith("error:")

    def _rollback(self, point):
        if self.db.in_transaction:
            self.db.execute(f"ROLLBACK TO {point}")
            self.db.execute(f"RELEASE {point}")
        else:
            self.db.execute("BEGIN IMMEDIATE")
            if not self.store.renew(self.session, self.owner, self.cfg["lease"]):
                raise LeaseLost(self.session)

    def _result(self, turn, call, output, ok=True):
        result_id = self.store.log(self.session, turn, "result", {
            "type": "function_call_output", "call_id": call["call_id"], "output": output,
        })

        if "started" in call:
            self.db.execute("UPDATE _skill_runs SET result_id=?, ok=?, seconds=? WHERE turn=? AND call_id=?",
                            (result_id, ok, time.monotonic() - call["started"], turn, call["call_id"]))

    def _call(self, turn, call, query, permissions):
        if not isinstance(query, str):
            raise ValueError("SQL code must be text")
        self.say("  sql: " + " ".join(query.split())[:160])
        st, db = self.store, self.db
        with self._owned_tx():
            st.set_turn(turn, destructive="destructive" in permissions)
            db.execute("SAVEPOINT agent")
            ok = False
            index = 0
            try:
                deadline = time.monotonic() + self.cfg["sql_timeout"]
                notes = []
                for index, statement in enumerate(statements(query), 1):
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise ValueError("SQL timeout")
                    version = db.execute("PRAGMA schema_version").fetchone()
                    before = db.total_changes
                    with st.sandbox(remaining, delivery="delivery" in permissions) as seen:
                        cur = db.execute(statement)
                        try:
                            cols = [d[0] for d in cur.description or ()]
                            rows = cur.fetchmany(self.cfg["max_rows"] + 1) if cols else []
                        finally:
                            cur.close()
                        changed = max(cur.rowcount, 0)
                    actions = {action for action, _ in seen} & DESTRUCTIVE
                    if actions and "destructive" not in permissions:
                        if actions - {sq.SQLITE_DELETE, sq.SQLITE_UPDATE} or db.total_changes != before:
                            raise PermissionError("this turn needs the owner’s --allow-destructive permission")
                    if version != db.execute("PRAGMA schema_version").fetchone():
                        notes.append(st.after(turn, seen))
                if not index:
                    raise ValueError("empty SQL")
                out = render(cols, rows, changed, self.cfg) + "".join(notes)
                self.hook("sql")
                db.execute("RELEASE agent")
                ok = True
            except (sq.Error, PermissionError, ValueError, OverflowError) as e:
                self._rollback("agent")
                out = f"error: statement {index or 1} failed, batch rolled back: {e}"
            st.set_turn(None)
            self._result(turn, call, out, ok)

    def _finish(self, turn, rows):
        answer = texts(rows[-1][3])
        with self._owned_tx():
            self.workspace.finish(turn)
            self.store.log(self.session, turn, "end", {"answer": answer})
        self.answer(answer)

    def _route(self, turn, rows):
        """Luna picks the reasoning effort for this turn, before the first model call."""
        effort, conf = self.cfg["effort"], None
        if self.cfg["route"]:
            try:
                args = {"text": self._recent(rows[0][3]), "question": EFFORT}
                result = json.loads(decisions(self, turn, "route", "effort", args))
                effort, conf = result["choice"], result.get("confidence")
            except (openai.APIError, KeyError, ValueError) as error:
                self.say(f"  luna unavailable ({error}), using {effort}")
        with self._owned_tx():
            self.store.log(self.session, turn, "route", {"effort": effort, "confidence": conf})
        self.say(f"  effort: {effort}")

    def _compact(self, turn, rows):
        last = self.db.execute(
            "SELECT kind, tok_in + tok_out FROM _usage WHERE session=? AND kind IN ('model','compact') ORDER BY id DESC LIMIT 1",
            (self.session,)).fetchone()
        if not last or last[0] == "compact" or last[1] < self.cfg["compact_at"]:
            return
        started = time.monotonic()
        history = self._history()
        if not any(kind == "model" for _, _, kind, _ in rows):
            history.pop()
        if not history:
            return
        history.append({"role": "user", "content": SUMMARISE})
        r = self.api.respond(self.cfg["model"], self._instructions(), history, TOOLS, "low", self.session, tool_choice="none")
        if summary := texts(r["output"]):
            with self._owned_tx():
                self.store.log(self.session, turn, "summary", {
                    "text": summary, "keep_from": rows[-1][0] + 1, "request": rows[0][3], "turn": turn})
                self.store.usage(self.session, "compact", self.cfg["model"], r.get("usage", {}), time.monotonic() - started)
            self.say(f"  compacted at {last[1]} tokens")

    # Reading the log

    def _pending(self, rows):
        last = max((i for i, r in enumerate(rows) if r[2] == "model"), default=None)
        if last is None:
            return []
        done = {b["call_id"] for _, _, k, b in rows[last:] if k == "result"}
        return [i for i in rows[last][3] if i["type"] == "function_call" and i["call_id"] not in done]

    def _history(self):
        row = self.db.execute("SELECT body FROM _log WHERE session=? AND kind='summary' ORDER BY id DESC LIMIT 1",
                              (self.session,)).fetchone()
        summary = json.loads(row[0]) if row else None
        rows = self.store.rows(self.session, since=summary["keep_from"] if summary else 0)
        items = [{"role": "user", "content": f"(Summary of the conversation so far)\n{summary['text']}"}] if summary else []
        if summary and "request" in summary:
            if "turn" in summary:
                items[0]["content"] += f"\nPrior steps are in _log for turn {summary['turn']}. Check before repeating work."
            items.append({"role": "user", "content": summary["request"]})
        for i, _, kind, body in rows:
            if kind not in HISTORY:
                continue
            if kind in ("user", "reflect"):
                items.append({"role": "user", "content": body})
            elif kind == "model":
                items += body
            else:
                items.append(body)
        return items

    def _instructions(self):
        row = self.db.execute(
            "SELECT body, at FROM _log WHERE session = ? AND kind = 'system' ORDER BY id LIMIT 1", (self.session,)
        ).fetchone()
        instructions = json.loads(row[0]) if row else ""
        if "# Exec" in instructions or "single exec tool" not in instructions:
            return self._prompt(row[1] if row else None)
        return instructions

    def _prompt(self, started=None):
        soul = "\n".join(t for (t,) in self.db.execute("SELECT text FROM soul"))
        return PROMPT.format(soul=soul, session=self.session, date=time.strftime("%Y-%m-%d %H:%M %Z", time.localtime(started)))

    def _recent(self, text):
        prev = self.db.execute("SELECT body FROM _log WHERE session = ? AND kind = 'end' ORDER BY id DESC LIMIT 1", (self.session,)).fetchone()
        return f"Assistant, before: {json.loads(prev[0])['answer'][:1500]}\n\nUser: {text}" if prev else text

    def _search(self, query):
        started = time.monotonic()
        model = self.cfg["model"]
        response = self.api.search(model, query[:4000])
        sources = {}
        for item in response.get("output", []):
            for source in item.get("action", {}).get("sources", []):
                if url := source.get("url"):
                    sources[url] = source.get("title", "")
            for content in item.get("content", []):
                for annotation in content.get("annotations", []):
                    if url := annotation.get("url"):
                        sources[url] = annotation.get("title", "") or sources.get(url, "")
        result = json.dumps(list(sources.items())[:12], ensure_ascii=False)
        return result, response.get("usage", {}), model, time.monotonic() - started
