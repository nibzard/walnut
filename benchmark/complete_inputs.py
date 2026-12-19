import argparse
import csv
import hashlib
import importlib.util
import io
import json
import os
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import date, timedelta
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
smoke = importlib.util.module_from_spec(importlib.util.spec_from_file_location("smoke_run", ROOT / "smoke" / "run.py"))
smoke.__loader__.exec_module(smoke)
SERVE, RUNTIME = smoke.serve, smoke.RUNTIME
PIECE, HEX_PIECE, BATCH, LIMIT = 225, 6000, 2, 32000
NOTES = ("oats, coffee, two slices of toast, at home", "vegetable soup, bread, an apple, at work",
         '"home made" pasta, salad, a glass of milk, at home', "apple, walnuts, yogurt and a banana, on the train",
         "rice and beans, fried plantain, lime water, at home", "leaf salad, cheese, crackers, tomato soup, at work",
         "yogurt with honey and oats, a pear, tea, at home", "tea, two biscuits, an orange, salted almonds, at work")
HEADINGS = ["date", "meal", "calories", "protein_g", "carbs_g", "fat_g", "note"]
TOTALS = """import csv, io, json
rows = list(csv.DictReader(SOURCE))
totals = {}
for row in rows:
    totals[row['date']] = totals.get(row['date'], 0) + int(row['calories'])
with open('/workspace/totals.csv', 'w', newline='') as handle:
    writer = csv.writer(handle)
    writer.writerow(['date', 'calories'])
    writer.writerows(sorted(totals.items()))
print('rows', len(rows), 'days', len(totals))
"""
COMPARE = """import csv, io, json
def totals(source):
    out = {}
    for row in csv.DictReader(source):
        out[row['date']] = out.get(row['date'], 0) + int(row['calories'])
    return out
old, new = totals(open('/workspace/totals.csv', newline='')), totals(SOURCE)
changed = sorted([day, new[day] - old[day]] for day in old if new[day] != old[day])
print('changed', changed, 'days', len(new), 'same_days', sum(new[day] == old[day] for day in old))
"""
PROTEIN = """import csv, io, json
protein = {}
for row in csv.DictReader(SOURCE):
    protein[row['date']] = protein.get(row['date'], 0) + int(row['protein_g'])
report = {'days': [[day, protein[day]] for day in sorted(protein)], 'sum': sum(protein.values())}
open('/workspace/protein.json', 'w').write(json.dumps(report))
print('days', len(protein), 'protein', sum(protein.values()))
"""
SAVED = """import hashlib, json
saved = {}
for name, INPUT in (("a", FIRST), ("b", SECOND)):
    call = json.loads(DECODE)
    open("/workspace/recovered-%s.py" % name, "w").write(call["code"])
    saved[name] = hashlib.sha256(call["code"].encode()).hexdigest()
print(json.dumps(saved))
"""
QUERY = 'walnut.query("SELECT json_extract(body, \'$[#-1].arguments\') AS arguments FROM _log WHERE kind = \'model\' AND json_extract(body, \'$[#-1].call_id\') = ?", [call_id])[0]["arguments"]'


def compact(value):
    return json.dumps(value, separators=(",", ":"))


def query(path, sql, params=()):
    con = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        return con.execute(sql, params).fetchall()
    finally:
        con.close()


def size(path):
    con = sqlite3.connect(path)
    try:
        con.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        return con.execute("PRAGMA page_count").fetchone()[0] * con.execute("PRAGMA page_size").fetchone()[0]
    finally:
        con.close()


def meals():
    day, rows = date(2026, 10, 1), []
    for i in range(55):
        name = (day + timedelta(days=i)).isoformat()
        rows.append([name, "breakfast", 380 + i * 7 % 120, 12 + i % 9, 48 + i * 3 % 20, 8 + i % 7, NOTES[i % 8]])
        rows.append([name, "lunch", 520 + i * 13 % 180, 28 + i * 5 % 15, 70 + i * 7 % 30, 18 + i % 11, NOTES[(i + 3) % 8]])
        rows.append([name, "dinner", 610 + i * 11 % 200, 35 + i * 11 % 18, 60 + i * 5 % 25, 22 + i * 3 % 14, NOTES[(i + 5) % 8]])
        if i % 4 != 3:
            rows.append([name, "snack", 150 + i * 17 % 130, 4 + i % 6, 20 + i * 9 % 15, 5 + i % 8, NOTES[(i + 1) % 8]])
    return rows


def csv_text(rows):
    out = io.StringIO()
    csv.writer(out, lineterminator="\n").writerows([HEADINGS, *rows])
    return out.getvalue()


def per_day(rows, column):
    out = {}
    for row in rows:
        out[row[0]] = out.get(row[0], 0) + row[column]
    return [[day, out[day]] for day in sorted(out)]


def program(length, lines):
    head = "def summary(rows):\n    total = 0\n\n"
    body = "".join(f'    value_{n:03d} = compute({n}, "it\'s text with \\\\ backslash and \\"quotes\\"")  # row {n} ünïcødé\n'
                   for n in range(1, lines + 1))
    tail = "    return total\n\nraise ValueError('the program stops here')\n"
    pad = "x" * (length - len(json.dumps(dict(language="python", code=head + body + "    # pad \n" + tail))))
    code = head + body + "    # pad " + pad + "\n" + tail
    assert len(json.dumps(dict(language="python", code=code))) == length
    return code


def reply(call_id, language, code):
    assert len(code) < LIMIT, len(code)
    return {"id": call_id, "exec": {"language": language, "code": code}}


def hex_calls(ws, log_id):
    length = query(ws.db, "SELECT length(json_extract(body,'$')) FROM _log WHERE id=?", [log_id])[0][0]
    statements = [f"select substr(hex(json_extract(body,'$')),{start},{HEX_PIECE}) as h from _log where id={log_id}"
                  for start in range(1, 2 * length + 1, HEX_PIECE)]
    return [reply(f"hex{start}", "reads", ";\n".join(part)) for start, part in enumerate(
        [statements[index:index + BATCH] for index in range(0, len(statements), BATCH)])]


class Workspace:
    def __init__(self, binary, home):
        self.binary, self.home = binary, Path(home)
        self.work = self.home / "work"
        self.work.mkdir(parents=True)
        self.db = self.home / "workspace.db"
        self.env = dict(os.environ, HOME=str(self.home), WALNUT_NO_STATUS="1", WALNUT_DB=str(self.db),
                        WALNUT_CPYTHON_WASM=str(RUNTIME))

    def walnut(self, *args):
        done = subprocess.run([self.binary, *args], env=self.env, cwd=self.work, stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=600)
        if done.returncode != 0:
            raise RuntimeError(f"walnut {' '.join(args[:3])} exited {done.returncode}: {done.stdout[-300:]} {done.stderr[-300:]}")
        return done.stdout

    def blob(self, path, column):
        rows = query(self.db, f"SELECT {column} FROM fs_entries e JOIN fs_blobs b ON b.sha256 = e.blob_sha256 WHERE e.path = ?",
                     [path.removeprefix("/workspace")])
        return rows[0][0] if rows else None

    def text(self, path):
        return self.blob(path, "cast(b.data AS TEXT)")

    def digest(self, path):
        return self.blob(path, "b.sha256")


def script(provider, steps, count):
    steps = iter(steps)

    def hook(request):
        step = next(steps, None)
        item = step() if callable(step) else step
        if item and item.get("exec", {}).get("language") == "reads":
            count[0] += item["exec"]["code"].count(";") + 1
        return item

    provider.hook = hook


def measure(binary, home, steps, turns):
    ws, report = Workspace(binary, home), dict(turns=[])
    with SERVE() as provider:
        ws.env.update(provider.env)
        ws.walnut("sql", "select 1")
        for key in ("route", "luna_review"):
            ws.walnut("config", key, "0")
        before, seen = size(ws.db), []
        for name, session, prompt, check in turns:
            statements = [0]
            script(provider, steps(ws, name), statements)
            started = time.monotonic()
            ws.walnut("run", "--session", session, prompt)
            elapsed = time.monotonic() - started
            texts = [compact(r["body"]) for r in provider.requests if r["path"] == "/responses"]
            fresh, base = texts[len(seen):], texts[len(seen) - 1:len(seen)] if seen else [""]
            seen = texts
            turn = query(ws.db, "SELECT max(turn) FROM _log WHERE session = ?", ["agent-" + session])[0][0]
            journal = query(ws.db, "SELECT kind, count(*), sum(length(coalesce(body, ''))) FROM _log WHERE turn = ? GROUP BY kind", [turn])
            effects = query(ws.db, "SELECT kind, count(*), sum(length(request)), sum(length(coalesce(response, ''))), sum(ok = 0) "
                                   "FROM _wasm_effects WHERE turn = ? GROUP BY kind ORDER BY kind", [turn])
            outputs = dict(query(ws.db, "SELECT body->>'call_id', body->>'output' FROM _log WHERE turn = ? AND kind = 'result'", [turn]))
            problems = check(outputs, ws) + [f"{kind} failed {failed} times" for kind, _, _, _, failed in effects if failed]
            report["turns"].append(dict(
                session=session, seconds=round(elapsed, 2), requests=len(fresh), statements=statements[0], in_bytes=sum(map(len, fresh)),
                new_bytes=sum(len(b) - len(os.path.commonprefix([a, b])) for a, b in zip(base + fresh[:-1], fresh)),
                out_bytes=sum(chars for kind, _, chars in journal if kind == "model"),
                log_bytes=sum(chars for _, _, chars in journal),
                effect_bytes=sum(request + response for _, _, request, response, _ in effects),
                effects={kind: count for kind, count, _, _, _ in effects}, problems=problems))
    report["db_bytes"] = size(ws.db) - before
    report["ok"] = not any(turn["problems"] for turn in report["turns"])
    return report


def recover(binary, home, typed):
    codes = {"run-a": program(4919, 28), "run-b": program(4253, 18)}
    arguments = {call_id: json.dumps(dict(language="python", code=code)) for call_id, code in codes.items()}
    digests = {name: hashlib.sha256(codes[call_id].encode()).hexdigest() for name, call_id in (("a", "run-a"), ("b", "run-b"))}
    ask = "Both programs failed. Recover the complete text of each command, save them as /workspace/recovered-a.py " \
          "and /workspace/recovered-b.py, and print the SHA-256 digest of each file."

    def check(outputs, ws):
        files = {name: ws.digest(f"/workspace/recovered-{name}.py") for name in digests}
        return [] if files == digests else [f"recovered files {files} differ from the originals"]

    def steps(ws, name):
        if name == "run":
            for call_id, code in codes.items():
                yield reply(call_id, "python", code)
            yield {"text": "Both programs stopped with an error."}
            return
        if typed:
            code = SAVED.replace("INPUT", "call_id").replace("FIRST", '"run-a"').replace("SECOND", '"run-b"').replace("DECODE", QUERY)
            yield reply("save", "python", code)
        else:
            yield reply("ids", "reads", "select id, json_extract(body,'$[#-1].call_id') as call_id from _log "
                                     "where kind='model' and session='agent-s' and json_extract(body,'$[#-1].call_id') in ('run-a','run-b') order by id")
            pieces = {}
            for log_id, call_id in query(ws.db, "SELECT id, json_extract(body,'$[#-1].call_id') FROM _log WHERE kind='model' "
                                                "AND session='agent-s' AND json_extract(body,'$[#-1].call_id') IN ('run-a','run-b') ORDER BY id"):
                statements = [f"select hex(substr(json_extract(body,'$[#-1].arguments'),{start},{PIECE})) a from _log where id={log_id}"
                              for start in range(1, len(arguments[call_id]) + 1, PIECE)]
                pieces[call_id] = arguments[call_id].encode().hex()
                yield reply(f"hex{log_id}", "reads", ";\n".join(statements))
            code = SAVED.replace("INPUT", "hex_text").replace("FIRST", json.dumps(pieces["run-a"])).replace(
                "SECOND", json.dumps(pieces["run-b"])).replace("DECODE", "bytes.fromhex(hex_text).decode()")
            yield reply("save", "python", code)
        yield {"text": "Both files have the bytes of the originals."}

    turns = [("run", "s", "Run both programs and report the totals.", lambda outputs, ws: []), ("save", "s", ask, check)]
    return measure(binary, home, steps, turns)


def food(binary, home, pasted):
    rows = meals()
    target = [index for index, row in enumerate(rows) if row[:2] == ["2026-10-11", "dinner"]][0]
    fixed = rows[:target] + [rows[target][:2] + [rows[target][2] + 250] + rows[target][3:]] + rows[target + 1:]
    first, second = csv_text(rows), csv_text(fixed)
    for text, table in ((first, rows), (second, fixed)):
        assert list(csv.reader(io.StringIO(text))) == [HEADINGS, *[list(map(str, row)) for row in table]]
    calories, corrected, protein = per_day(rows, 2), per_day(fixed, 2), per_day(rows, 3)
    changed = [[a[0], b[1] - a[1]] for a, b in zip(calories, corrected) if a != b]
    assert len(rows) == 207 and len(first) > 16000 and changed == [["2026-10-11", 250]], (len(rows), len(first), changed)
    old, new = "open('/workspace/meals.csv', newline='')", "open('/workspace/meals-2.csv', newline='')"
    inline = lambda text: f"io.StringIO({text!r}, newline='')"

    def first_check(outputs, ws):
        got = list(csv.reader(io.StringIO(ws.text("/workspace/totals.csv") or "")))
        return [] if got == [["date", "calories"], *[[day, str(total)] for day, total in calories]] else ["totals.csv differs"]

    def second_check(outputs, ws):
        line = f"changed {changed} days {len(corrected)} same_days {sum(a == b for a, b in zip(calories, corrected))}"
        return [] if outputs.get("compare") == line else [f"comparison printed {outputs.get('compare')!r}"]

    def third_check(outputs, ws):
        try:
            same = json.loads(ws.text("/workspace/protein.json") or "null") == {"days": protein, "sum": sum(v for _, v in protein)}
        except ValueError:
            same = False
        return [] if same else ["protein.json differs"]

    def steps(ws, name):
        if name == "again":
            if pasted:
                source = old
            else:
                yield reply("find", "reads", "select id from _log where kind='user' and session='agent-s' order by id limit 1")
                yield from hex_calls(ws, query(ws.db, "SELECT min(id) FROM _log WHERE kind='user' AND session='agent-s'")[0][0])
                source = inline(first)
            yield reply("again", "python", PROTEIN.replace("SOURCE", source))
        elif name == "compare":
            if pasted:
                source = new
            else:
                yield from hex_calls(ws, query(ws.db, "SELECT max(id) FROM _log WHERE kind='user'")[0][0])
                source = inline(second)
            yield reply("compare", "python", COMPARE.replace("SOURCE", source))
        else:
            if pasted:
                source = old
            else:
                yield from hex_calls(ws, query(ws.db, "SELECT max(id) FROM _log WHERE kind='user'")[0][0])
                source = inline(first)
            yield reply("parse", "python", TOTALS.replace("SOURCE", source))
        yield {"text": "The daily totals are ready."}

    ask = "Here are my meals. Parse all rows and give the daily calorie totals.\n\n"
    fix = "I corrected one amount. Compare the daily calorie totals with the first file and list the days that changed.\n\n"
    new_session = "In this new conversation: what is the protein total per day in the meals file I gave earlier? " \
                  "Save it as /workspace/protein.json and print the number of days and the sum."
    block = (lambda text: f"```meals.csv\n{text}```") if pasted else (lambda text: text)
    turns = [("parse", "s", ask + block(first), first_check), ("compare", "s", fix + block(second), second_check),
             ("again", "t", new_session, third_check)]
    return measure(binary, home, steps, turns)


TASKS = {"recover": recover, "meals": food}
MODES = {"recover": ("reads", "query"), "meals": ("inline", "paste")}
COLUMNS = [("requests", "requests", 8), ("statements", "read statements", 15), ("in_bytes", "request bytes", 13), ("new_bytes", "new bytes", 9),
           ("out_bytes", "model bytes", 11), ("effects", "effects by kind", 34), ("journal", "journal bytes", 13),
           ("db_bytes", "workspace growth", 17), ("seconds", "seconds", 7)]


def summary(turns, db_bytes):
    values = dict(requests=sum(t["requests"] for t in turns), statements=sum(t["statements"] for t in turns),
                  in_bytes=sum(t["in_bytes"] for t in turns),
                  new_bytes=sum(t["new_bytes"] for t in turns), out_bytes=sum(t["out_bytes"] for t in turns),
                  journal=sum(t["log_bytes"] + t["effect_bytes"] for t in turns), db_bytes=db_bytes,
                  seconds=sum(t["seconds"] for t in turns),
                  effects={kind: count for t in turns for kind, count in t["effects"].items()})
    return values


def median(part, key):
    return {kind: int(statistics.median(values["effects"].get(kind, 0) for values in part)) for kind in
            {kind for values in part for kind in values["effects"]}} if key == "effects" else statistics.median(
                values[key] for values in part)


def line(part, db_bytes):
    values = {key: median(part, key) for key, _, _ in COLUMNS}
    values["db_bytes"] = db_bytes
    shown = {}
    for key, _, _ in COLUMNS:
        if key == "effects":
            shown[key] = " ".join(f"{kind}={count}" for kind, count in sorted(values["effects"].items()))
        elif key == "seconds":
            shown[key] = f"{values[key]:.2f}"
        else:
            shown[key] = f"{values[key]:.0f}"
    return "  ".join(f"{shown[key]:>{width}}" for key, _, width in COLUMNS)


def main():
    parser = argparse.ArgumentParser(description="Compare journal reads with typed rows and pasted files on synthetic data.")
    parser.add_argument("--bin", action="append", required=True, metavar="NAME=PATH[:FEATURES]",
                        help="FEATURES lists query and paste when the build has them")
    parser.add_argument("--task", action="append", choices=sorted(TASKS), help="default: both tasks")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--turns", action="store_true", help="print each turn below its task")
    parser.add_argument("--json", help="write every run to this file")
    args = parser.parse_args()
    if not RUNTIME:
        sys.exit("the CPython runtime is not installed")
    plans = []
    for item in args.bin:
        name, _, path = item.partition("=")
        path, _, features = path.partition(":")
        for task in args.task or sorted(TASKS):
            old, new = MODES[task]
            plans.append(dict(name=name, binary=str(Path(path).resolve()), task=task, mode=new if new in features.split(",") else old))
    runs = []
    for _ in range(args.repeat):
        for plan in plans:
            with tempfile.TemporaryDirectory(prefix="walnut-inputs-") as home:
                runs.append(dict(TASKS[plan["task"]](plan["binary"], home, plan["mode"] == MODES[plan["task"]][1]), **plan))
    if args.json:
        Path(args.json).write_text(json.dumps(runs, indent=1) + "\n")
    print("ok    binary    task      mode     " + "  ".join(f"{label:>{width}}" for _, label, width in COLUMNS))
    for plan in plans:
        group = [run for run in runs if all(run[key] == plan[key] for key in ("name", "task", "mode"))]
        print(f"{sum(run['ok'] for run in group)}/{len(group)}   {plan['name']:<9} {plan['task']:<9} {plan['mode']:<8} "
              + line([summary(run["turns"], run["db_bytes"]) for run in group], statistics.median(run["db_bytes"] for run in group)))
        for index in range(len(group[0]["turns"]) if args.turns else 0):
            print(f"      turn {index + 1}{'':21}" + line([summary([run["turns"][index]], 0) for run in group], 0))
    for run in runs:
        for turn in run["turns"]:
            for problem in turn["problems"]:
                print(f"problem: {run['name']} {run['task']} {run['mode']} session {turn['session']}: {problem}")
    sys.exit(1 - all(run["ok"] for run in runs))


if __name__ == "__main__":
    main()
