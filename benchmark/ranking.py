import argparse
import json
import os
import random
import re
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
import uuid
from hashlib import sha256
from itertools import cycle, product
from pathlib import Path

import run
from agents import PROMPTS
from discovery import TASK
from learning import QUESTION

SIZES = [0, 20, 50, 90]
SEED = 2026
DOMAINS = [
    "invoice",
    "expense",
    "receipt",
    "contract",
    "timesheet",
    "shipment",
    "ticket",
    "roster",
    "ledger",
    "budget",
]
EXTRA = [
    "payroll",
    "mileage",
    "subscription",
    "donation",
    "grant",
    "refund",
    "backorder",
    "warehouse",
    "delivery",
    "audit",
]
ACTIONS = {
    "total": (
        "Totals the {d} rows and returns one amount. Reads the imported table.",
        "total the {d} table and give me the result",
        "add up the {d} rows and show me the totals",
    ),
    "validate": (
        "Checks each {d} row for missing fields and returns the failures. Reads the imported table.",
        "validate the {d} table and list what failed",
        "run a validation pass on the {d} rows and list what failed",
    ),
    "summarize": (
        "Writes a short summary of the {d} rows. Reads the imported table.",
        "summarize the {d} table in three lines",
        "give me a summary of the {d} rows in three lines",
    ),
    "rank": (
        "Ranks the {d} rows by amount and returns the top entries. Reads the imported table.",
        "rank the {d} table by amount",
        "show the ranking of the {d} rows by amount",
    ),
    "reconcile": (
        "Matches the {d} rows against the bank statement and returns the differences. Reads the imported table.",
        "reconcile the {d} table against the statement",
        "prepare the reconciliation for the {d} account",
    ),
}
TARGETS = list(zip(DOMAINS, cycle(ACTIONS), strict=False))
PAIRS = list(product(DOMAINS + EXTRA, ACTIONS))
LATE = (
    "I spent the morning cleaning the customer workbook because the accounting team flagged duplicate "
    "vendor numbers, and the regional managers want a short briefing before Thursday's planning call. "
    "Once that is settled, {a} the {d} table and show the result."
)
SAMPLE = (
    "Computes the signed total of a field-log sample: input is the raw bytes of the file, output is one signed integer."
)
RANKINGS = {
    "alphabetical": "lower(skill) IN (SELECT value FROM terms) DESC,skill,section LIMIT 5",
    "matched": (
        "lower(skill) IN (SELECT value FROM terms) DESC,(SELECT count(*) FROM terms "
        "WHERE instr(' '||name,' '||value)>0 OR instr(' '||lower(coalesce(description,section)),' '||value)>0) "
        "DESC,skill,section LIMIT 5"
    ),
}
RANKINGS["eight"] = RANKINGS["matched"].replace("LIMIT 5", "LIMIT 8")
RANKED = """
  SELECT skill,section,description FROM (
    SELECT c.skill,c.section,c.description,bm25(_skill_fts) AS score FROM catalog c
      JOIN _skill_fts ON _skill_fts.skill=c.skill AND _skill_fts.section=c.section
      WHERE _skill_fts MATCH ?3
    UNION ALL
    SELECT skill,section,description,0 FROM catalog WHERE (skill='specialize'{rule}
  ) ORDER BY lower(skill) IN (SELECT value FROM terms) DESC,score,skill,section LIMIT 5
"""
CONFIGS = [(variant, capped) for variant in (*RANKINGS, "bm25") for capped in (True, False)]
SKILLS = (run.ROOT / "sql/skills.sql").read_text()
CHAT = (run.ROOT / "src/chat/recall.rs").read_text()


def rules():
    cap, stop = (run.ROOT / "sql/terms.txt").read_text().splitlines()
    return stop.split(), int(cap)


def terms(text, stop, cap=None):
    out = []
    for term in re.findall(r"[^\W_]+", text.lower()):
        if 3 <= len(term) <= 48 and term not in stop and term not in out:
            out.append(term)
        if len(out) == cap:
            break
    names = [name for name in re.findall(r"[\w-]+", text.lower())
             if ("-" in name or "_" in name) and len(name.encode()) <= 160]
    return list(dict.fromkeys(names + out))


def queries():
    head, rest = SKILLS.split(", candidates AS (", 1)
    body, tail = rest.rsplit(")\nSELECT", 1)
    prefix, order = body.split("ORDER BY ", 1)
    flat = "".join(order.split())
    rankings = {variant: "".join(ranking.split()) for variant, ranking in RANKINGS.items()}
    if flat not in rankings.values():
        raise RuntimeError("sql/skills.sql changed: its candidate order matches no replay variant")
    rule = prefix.split("OR (skill='specialize'", 1)[1]
    statements = {
        variant: f"{head}, candidates AS ({prefix}ORDER BY {ranking})\nSELECT{tail}"
        for variant, ranking in RANKINGS.items()
    }
    statements["bm25"] = f"{head}, candidates AS ({RANKED.format(rule=rule)})\nSELECT{tail}"
    build = f"{head} INSERT INTO _skill_fts SELECT skill,section,name||' '||lower(coalesce(description,section)) FROM catalog"
    return statements, build, list(rankings)[list(rankings.values()).index(flat)]


def label(config, cap):
    variant, capped = config
    return f"{variant}-{cap if capped else 'all'}"


def request(statements, config, words, cap):
    variant, capped = config
    params = {"1": json.dumps(words[capped]), "2": cap}
    if variant == "bm25":
        params["3"] = " OR ".join(f'"{word}"' for word in words[capped]) or None
    return statements[variant], params


class Workspace:
    def __init__(self, binary, path, build):
        self.path = path
        self.binary = binary
        self.build = build
        self.env = {"WALNUT_DB": str(path), "HOME": str(path.parent), "PATH": os.defpath}
        self.command("SELECT 1")
        self.db = sqlite3.connect(path)
        self.db.create_function("walnut_sha256", 1, lambda text: sha256(text.encode()).hexdigest(), deterministic=True)
        self.db.execute(
            "CREATE VIRTUAL TABLE _skill_fts USING fts5(skill UNINDEXED, section UNINDEXED, text, tokenize='porter unicode61')"
        )
        self.starters = self.db.execute("SELECT skill,section,body FROM skills").fetchall()

    def command(self, statement):
        result = subprocess.run(
            [self.binary, "sql", statement], env=self.env, capture_output=True, text=True, timeout=30
        )
        if result.returncode:
            raise RuntimeError(result.stdout + result.stderr)
        return result.stdout.strip()

    def load(self, rows, base=()):
        builds = []
        with self.db:
            self.db.execute("DELETE FROM skills")
            self.db.executemany("INSERT INTO skills VALUES(?,?,?)", list(base) + list(rows))
            for _ in range(5):
                self.db.execute("DELETE FROM _skill_fts")
                start = time.perf_counter()
                self.db.execute(self.build, {"1": "[]", "2": 0})
                builds.append((time.perf_counter() - start) * 1e6)
        self.index_us = statistics.median(builds)
        self.rows = self.db.execute(
            "SELECT count(*) FROM skills WHERE section <> 'description'"
        ).fetchone()[0]

    def candidates(self, query, params):
        return json.loads(self.db.execute(query, params).fetchone()[0] or "[]")

    def native(self, query, params):
        for number, value in params.items():
            literal = (
                "NULL"
                if value is None
                else str(value)
                if isinstance(value, int)
                else "'" + value.replace("'", "''") + "'"
            )
            query = query.replace(f"?{number}", literal)
        return json.loads(self.command(query))


def rows_of(pair):
    domain, action = pair
    return [
        (f"{domain}-{action}", "python", "12 * 12"),
        (f"{domain}-{action}", "description", ACTIONS[action][0].format(d=domain)),
    ]


def catalog(size):
    others = [pair for pair in PAIRS if pair not in TARGETS]
    random.Random(SEED).shuffle(others)
    named = [
        row
        for name in ("field-log", "signed-total")
        for row in ((name, "python", "12 * 12"), (name, "description", SAMPLE))
    ]
    return (
        [row for pair in TARGETS for row in rows_of(pair)]
        + named
        + [row for pair in others[:size] for row in rows_of(pair)]
    )


def cases():
    out = []
    for domain, action in TARGETS:
        name = f"{domain}-{action}"
        prompts = {
            "named": f"Use the {name} skill on this month's file and show the result.",
            "described": ACTIONS[action][1].format(d=domain),
            "natural": ACTIONS[action][2].format(d=domain),
            "late": LATE.format(a=action, d=domain),
        }
        out += [dict(kind=kind, prompt=prompt, skill=name) for kind, prompt in prompts.items()]
    out += [
        dict(kind=kind, prompt=prompt, skill=skill)
        for skill, kind in (("field-log", "benchmark"), ("signed-total", "renamed"))
        for prompt in (QUESTION, TASK)
    ]
    return out


def journal(path):
    db = sqlite3.connect(f"file:{Path(path).resolve()}?mode=ro", uri=True, timeout=5)
    catalog_rows = db.execute("SELECT skill,section,body FROM skills").fetchall()
    recorded = dict(
        db.execute(
            "SELECT turn,body->>'$.\"matching skills\"' FROM _log "
            "WHERE kind='context' AND json_array_length(body->>'$.\"matching skills\"')>0 ORDER BY id"
        )
    )
    runs = dict(db.execute("SELECT turn,max(skill) FROM _skill_runs WHERE skill IS NOT NULL AND ok=1 GROUP BY turn"))
    prompts = db.execute(
        "SELECT id,body->>'$' FROM _log WHERE kind='user' AND json_type(body)='text' "
        "AND session NOT GLOB 'agent-*' AND session NOT GLOB 'scheduled-*' ORDER BY id"
    ).fetchall()
    db.close()
    return catalog_rows, [
        dict(
            kind="journal",
            prompt=text,
            skill=runs.get(turn),
            recorded=[row[0] for row in json.loads(recorded[turn])] if turn in recorded else None,
            turn=turn,
        )
        for turn, text in prompts
    ]


def measure(case, found):
    names = [row[0] for row in found]
    offered = case["skill"] in names if case.get("skill") else None
    return dict(
        offered=offered,
        rank=names.index(case["skill"]) + 1 if offered else None,
        slots=len(found),
        bytes=len(json.dumps(found, separators=(",", ":")).encode()),
    )


def select(workspace, statements, config, words, cap):
    if not words[config[1]]:
        return []
    return workspace.candidates(*request(statements, config, words, cap))


def replay(workspace, statements, configs, cases, stop, cap):
    results = []
    for case in cases:
        words = {capped: terms(case["prompt"], stop, cap if capped else None) for capped in (True, False)}
        found = {label(config, cap): select(workspace, statements, config, words, cap) for config in configs}
        results.append(
            dict(case, terms=words, candidates=found, measures={name: measure(case, found[name]) for name in found})
        )
    return results


def check(workspace, statements, configs, results, cap):
    for case in results:
        for config in configs:
            if not case["terms"][config[1]]:
                continue
            native = workspace.native(*request(statements, config, case["terms"], cap))
            if native != case["candidates"][label(config, cap)]:
                raise RuntimeError(f"the binary and the replay disagree on a candidate list: {label(config, cap)}")


def summarize(results):
    table = {}
    for case in results:
        for name, stats in case["measures"].items():
            cell = table.setdefault(case["kind"], {}).setdefault(
                name, dict(total=0, offered=0, ranks=[], slots=[], bytes=[])
            )
            cell["total"] += 1
            cell["offered"] += bool(stats["offered"])
            cell["ranks"] += [stats["rank"]] if stats["rank"] else []
            cell["slots"].append(stats["slots"])
            cell["bytes"].append(stats["bytes"])
    for group in table.values():
        for name, cell in group.items():
            group[name] = dict(
                offered=cell["offered"],
                total=cell["total"],
                mean_rank=round(statistics.fmean(cell["ranks"]), 2) if cell["ranks"] else None,
                mean_slots=round(statistics.fmean(cell["slots"]), 2),
                mean_bytes=round(statistics.fmean(cell["bytes"])),
            )
    return table


def names(case, name):
    return [row[0] for row in case["candidates"][name]]


def journal_summary(results, labels, current):
    recorded = [case for case in results if case["recorded"] is not None]
    targeted = [case for case in results if case["skill"]]
    return dict(
        prompts=len(results),
        recorded=len(recorded),
        with_target=len(targeted),
        configs={
            name: dict(
                reproduced=sum(names(case, name) == case["recorded"] for case in recorded),
                changed=sum(set(names(case, name)) != set(names(case, current)) for case in results),
                reordered=sum(
                    names(case, name) != names(case, current) and set(names(case, name)) == set(names(case, current))
                    for case in results
                ),
                added=sum(bool(set(names(case, name)) - set(names(case, current))) for case in results),
                offered=sum(bool(case["measures"][name]["offered"]) for case in targeted),
                mean_slots=round(statistics.fmean(case["measures"][name]["slots"] for case in results), 2),
                mean_bytes=round(statistics.fmean(case["measures"][name]["bytes"] for case in results)),
            )
            for name in labels
        },
    )


def latency(workspace, statements, configs, case, cap, repeat):
    out = {}
    for config in configs:
        query, params = request(statements, config, case["terms"], cap)
        samples = []
        for _ in range(repeat):
            start = time.perf_counter()
            workspace.db.execute(query, params).fetchall()
            samples.append((time.perf_counter() - start) * 1e6)
        out[label(config, cap)] = round(statistics.median(samples))
    return out


def show(title, table, labels):
    print(title)
    print(" " * 12 + "".join(f"{name:>20}" for name in labels))
    for kind, group in table.items():
        print(f"{kind:<12}" + "".join(f"{group[name]['offered']:>9}/{group[name]['total']:<10}" for name in labels))


def main():
    parser = argparse.ArgumentParser(description="Replay skill discovery offline and compare candidate rankings.")
    parser.add_argument("--native", default="target/release/walnut")
    parser.add_argument("--journal", type=Path, help="also replay the prompts and catalog of a workspace, read-only")
    parser.add_argument("--distractors", type=int, nargs="+", default=SIZES)
    parser.add_argument("--repeat", type=int, default=200)
    args = parser.parse_args()
    if args.repeat < 1 or min(args.distractors) < 0:
        parser.error("use a positive repeat count and nonnegative distractor counts")
    args.native = str(Path(args.native).resolve(strict=True))
    args.journal = str(args.journal) if args.journal else None
    binary = Path(args.native).read_bytes()
    embedded = SKILLS.encode() in binary
    if not embedded:
        print(
            "The binary does not embed the current sql/skills.sql. Rebuild before comparing results.", file=sys.stderr
        )
    stop, cap = rules()
    statements, build, variant = queries()
    labels = [label(config, cap) for config in CONFIGS]
    current = f"{variant}-all"
    summary = {}
    os.umask(0o077)
    out = run.BASE / ".runs" / ("ranking-" + time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:8])
    out.mkdir(parents=True)
    print(out, flush=True)
    manifest = dict(
        settings=vars(args),
        native_sha256=sha256(binary).hexdigest(),
        embedded_skills=embedded,
        skills_sha256=sha256(SKILLS.encode()).hexdigest(),
        chat_sha256=sha256(CHAT.encode()).hexdigest(),
        earlier_terms=cap,
        stop_words=len(stop),
        seed=SEED,
        harness={p.name: sha256(p.read_bytes()).hexdigest() for p in run.BASE.glob("*.py")},
    )
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2))
    with tempfile.TemporaryDirectory() as root:
        workspace = Workspace(args.native, Path(root) / "ranking.db", build)
        trials = {}
        workspace.load([], workspace.starters)
        everyday = [dict(kind="everyday", prompt=PROMPTS[task], skill=target)
                    for task, target in [("research", "local_files"), ("expenses", "spreadsheets"), ("files", "local_files")]]
        everyday = replay(workspace, statements, CONFIGS, everyday, stop, cap)
        check(workspace, statements, CONFIGS, everyday, cap)
        (out / "everyday.json").write_text(json.dumps(everyday, indent=2))
        summary["everyday"] = summarize(everyday)
        for case in everyday:
            print(case["prompt"][:30], {k: v["rank"] for k, v in case["measures"].items() if k.endswith("-all")})
        summary["catalog_rows"] = {}
        for size in args.distractors:
            workspace.load(catalog(size), workspace.starters)
            summary["catalog_rows"][size] = workspace.rows
            trials[size] = replay(workspace, statements, CONFIGS, cases(), stop, cap)
            summary[size] = summarize(trials[size])
        last = trials[args.distractors[-1]]
        check(workspace, statements, CONFIGS, last, cap)
        longest = max(last, key=lambda case: len(case["terms"][False]))
        summary["latency_us"] = latency(workspace, statements, CONFIGS, longest, cap, args.repeat)
        summary["index_build_us"] = round(workspace.index_us)
        (out / "cases.json").write_text(json.dumps(trials, indent=2))
        (out / "summary.json").write_text(json.dumps(summary, indent=2))
        if args.journal:
            rows, prompts = journal(args.journal)
            workspace.load(rows)
            results = replay(workspace, statements, CONFIGS, prompts, stop, cap)
            check(workspace, statements, CONFIGS, results, cap)
            summary["journal"] = journal_summary(results, labels, current)
            summary["journal"]["catalog_rows"] = workspace.rows
            (out / "summary.json").write_text(json.dumps(summary, indent=2))
            public = [
                dict(turn=case["turn"], target=bool(case["skill"]), measures=case["measures"]) for case in results
            ]
            (out / "journal.json").write_text(json.dumps(public, indent=2))
    print(f"{current} is the order in sql/skills.sql")
    for size in args.distractors:
        show(f"{summary['catalog_rows'][size]} catalog rows, {size} distractor skills", summary[size], labels)
    print(f"median microseconds per query: {summary['latency_us']} index build {summary['index_build_us']}")
    if args.journal:
        print("journal")
        print(json.dumps(summary["journal"], indent=2))
    return int(not embedded)


if __name__ == "__main__":
    raise SystemExit(main())
