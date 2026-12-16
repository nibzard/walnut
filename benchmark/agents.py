import argparse
import hashlib
import json
import os
import re
import shutil
import signal
import sqlite3
import statistics
import subprocess
import tempfile
import time
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FILES = [
    "src/local.rs",
    "src/store.rs",
    "src/artifact.rs",
    "src/team.rs",
    "src/outbox.rs",
    "src/main.rs",
    "src/runtime.rs",
    "sql/seeds.json",
]
FIXTURE = "examples/expenses.csv"
MODEL = "openai/gpt-6.2-sol"
ANSWER = "Give the complete answer in your final message."
PRICES = {"model": (2.5e-6, 1e-7, 1e-5), "luna": (1e-7, 1e-8, 5e-7)}
LIMIT = 600
PROMPTS = {
    "expenses": (
        "Use expenses.csv. Give the row count, total cents, and the highest spending project "
        "with its total cents. Include every row."
    ),
    "files": (
        "Check the Walnut source files. Give the default team agent cap, default SQL output "
        "character limit, spreadsheet row and column limits, and default webhook attempt limit. "
        "Cite file paths and symbols."
    ),
    "research": (
        "In this Walnut source snapshot, which helper opens local paths for reading? Give its file "
        "and symbol, the path names it rejects and how it treats symlinks in intermediate and final "
        "components."
    ),
}
ORDER = {"research": "walnut pi mini", "expenses": "pi mini walnut", "files": "mini walnut pi"}
FACTS = {
    "expenses": [
        ("47 rows", [r"\b47\b"]),
        ("total 1019515 cents", [r"1[ ,._]?019[ ,._]?515"]),
        ("OPS leads", [r"\bops\b"]),
        ("OPS 388095 cents", [r"388[ ,._]?095"]),
    ],
    "files": [
        ("cap 5", [r"\b5\b", r"\bcap\b|team_max_agents|limits?|team agents"]),
        ("8000 characters", [r"\b8[ ,._]?000\b", r"max_chars|character"]),
        ("20000 rows", [r"\b20[ ,._]?000\b", r"rows?\b"]),
        ("100 columns", [r"\b100\b", r"columns?"]),
        ("5 attempts", [r"\b5\b", r"attempt"]),
    ],
    "research": [
        ("src/local.rs", [r"local\.rs"]),
        ("opened", [r"\bopened\b"]),
        ("absolute rejected", [r"absolute|(start|begin)\w* with .?/"]),
        ("dot parts rejected", [r"dot|hidden|starts? with \x60\.\x60"]),
        ("NOFOLLOW", [r"nofollow"]),
    ],
}
PROMPTS.update(
    ledger="Use ledger.csv. Count entries, total Net cents and identify the largest Unit by net cents with its total. Include all rows.",
    parcel="Read the parcel code. State the maximum accepted grams, standard price at 750 grams and express price at 1251 grams in cents. Cite files and symbols.",
    retention="An amended record was last corrected on 2026-03-10. What is the earliest deletion date without a hold? Explain how a legal hold changes it. Cite both documents.",
)
FACTS.update(
    ledger=[("8 entries", [r"\b8\b"]), ("net", [r"27[ ,]?567"]), ("leader", ["birch", r"11[ ,]?752"])],
    parcel=[("limit", [r"\b6[ ,]?000\b"]), ("standard", [r"\b320\b"]), ("express", [r"\b850\b"]),
            ("dispatch", [r"dispatch\.py"]), ("rates", [r"rates\.py"])],
    retention=[("date", [r"2026-04-25|25 april 2026|april 25,? 2026"]), ("hold", ["hold", "release"]),
               ("policy", ["policy"]), ("bulletin", ["bulletin"])],
)
USAGE = """
WITH parent AS (
    SELECT turn FROM _log
    WHERE kind='user' AND session NOT IN (SELECT session FROM _team_tasks WHERE session IS NOT NULL)
    ORDER BY id DESC LIMIT 1
), turns AS (
    SELECT turn FROM parent
    UNION
    SELECT t.turn FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget
    JOIN parent p ON b.scope='turn:' || p.turn
)
SELECT count(*),
    coalesce(sum(tok_in) FILTER (WHERE kind='model'),0),
    coalesce(sum(cached) FILTER (WHERE kind='model'),0),
    coalesce(sum(tok_out) FILTER (WHERE kind='model'),0),
    coalesce(sum(tok_in) FILTER (WHERE kind LIKE 'luna%'),0),
    coalesce(sum(cached) FILTER (WHERE kind LIKE 'luna%'),0),
    coalesce(sum(tok_out) FILTER (WHERE kind LIKE 'luna%'),0),
    count(*) FILTER (WHERE kind='model'), count(*) FILTER (WHERE kind LIKE 'luna%')
FROM _usage u JOIN _usage_turns t ON t.usage=u.id WHERE t.turn IN turns
"""


def near(text, patterns, window=60):
    for match in re.finditer(patterns[0], text):
        part = text[max(0, match.start() - window) : match.end() + window]
        if all(re.search(pattern, part) for pattern in patterns[1:]):
            return True
    return False


def score(task, answer):
    text = answer.lower()
    return {name: near(text, patterns) for name, patterns in FACTS[task]}


def trial(command, env, cwd, out):
    (out / "command.json").write_text(json.dumps(command, indent=2))
    start = time.perf_counter()
    proc = subprocess.Popen(
        command,
        cwd=cwd,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
    )
    try:
        stdout, stderr = proc.communicate(timeout=LIMIT)
        status = "ok" if proc.returncode == 0 else f"exit {proc.returncode}"
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, signal.SIGKILL)
        stdout, stderr = proc.communicate()
        status = "timeout"
    (out / "stdout.txt").write_text(stdout)
    (out / "stderr.txt").write_text(stderr)
    return dict(status=status, seconds=round(time.perf_counter() - start, 1))


def usage(total, cached, output):
    return dict(tokens_in=total, cached=cached, tokens_out=output)


def read_walnut(out):
    answer = ""
    for line in (out / "stdout.txt").read_text().splitlines():
        try:
            data = json.loads(line)
        except ValueError:
            continue
        if isinstance(data, dict) and "answer" in data:
            answer = str(data["answer"] or "")
    db = sqlite3.connect(f"file:{out / 'walnut.db'}?mode=ro", uri=True)
    row = db.execute(USAGE).fetchone()
    counts = dict(errors=0, revisions=0, empty_searches=0, skill_reads=0)
    for kind, body in db.execute("SELECT kind,body FROM _log WHERE kind IN ('result','revision','model')"):
        if kind == "revision":
            counts["revisions"] += 1
        elif kind == "result":
            output = json.loads(body)["output"]
            counts["errors"] += output.startswith("error:")
            counts["empty_searches"] += len(re.findall(r'"matches"\s*:\s*\[\s*\]', output.replace('\\"', '"')))
        else:
            for item in json.loads(body):
                if item.get("type") == "function_call":
                    counts["skill_reads"] += bool(re.search(r'\bselect\b[^;]*\b(body|\*)\s*.*?\bfrom\s+skills\b', item["arguments"], re.I))
    counts["models"] = [list(r) for r in db.execute("SELECT DISTINCT kind,model FROM _usage")]
    counts["effort"] = [r[0] for r in db.execute("SELECT json_extract(body,'$.effort') FROM _log WHERE kind='route'")]
    db.close()
    calls, model, luna = row[0], row[1:4], row[4:7]
    cost = sum(
        (total - cached) * price[0] + cached * price[1] + output * price[2]
        for (total, cached, output), price in zip([model, luna], PRICES.values())
    )
    tokens = [model[index] + luna[index] for index in range(3)]
    return dict(answer=answer, calls=calls, cost=round(cost, 4), priced="estimated",
                model=usage(*model), luna=usage(*luna), model_calls=row[7], luna_calls=row[8],
                **counts, **usage(*tokens))


def read_pi(out):
    texts, last, calls, total, cached, output, cost = [], {}, 0, 0, 0, 0, 0.0
    for line in (out / "stdout.txt").read_text().splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "message_update" and event.get("usage"):
            last = event["usage"]
        if event.get("type") != "message_end" or event["message"].get("role") != "assistant":
            continue
        counts = event["message"].get("usage") or last
        calls += 1
        total += counts.get("input", 0) + counts.get("cacheRead", 0) + counts.get("cacheWrite", 0)
        cached += counts.get("cacheRead", 0)
        output += counts.get("output", 0)
        cost += ((counts.get("cost") or {}).get("total")) or 0
        text = "".join(
            part.get("text", "") for part in event["message"].get("content") or [] if part.get("type") == "text"
        )
        if text:
            texts.append(text)
    return dict(answer=texts[-1] if texts else "", calls=calls, cost=round(cost, 4), priced="reported", **usage(total, cached, output))


def read_mini(out):
    path = out / "trajectory.json"
    texts, calls, total, cached, output, cost = [], 0, 0, 0, 0, 0.0
    if path.exists():
        data = json.loads(path.read_text())
        cost = ((data.get("info") or {}).get("model_stats") or {}).get("instance_cost") or 0
        for message in data.get("messages", []):
            full = message.get("object") == "response"
            response = message if full else (message.get("extra") or {}).get("response")
            if not isinstance(response, dict) or not response:
                continue
            counts = response.get("usage") or {}
            details = counts.get("input_tokens_details") or counts.get("prompt_tokens_details") or {}
            calls += 1
            total += counts.get("input_tokens") or counts.get("prompt_tokens") or 0
            cached += details.get("cached_tokens") or 0
            output += counts.get("output_tokens") or counts.get("completion_tokens") or 0
            if full:
                text = "".join(
                    part.get("text", "")
                    for item in message.get("output") or []
                    if item.get("type") == "message"
                    for part in item.get("content") or []
                    if part.get("type") == "output_text"
                )
            else:
                content = message.get("content")
                text = content if isinstance(content, str) else "".join(p.get("text", "") for p in content or [])
            if text:
                texts.append(text)
    return dict(answer="\n\n".join(texts[-2:]), calls=calls, cost=round(cost, 4), priced="reported", **usage(total, cached, output))


READERS = {"walnut": read_walnut, "pi": read_pi, "mini": read_mini}


def walnut(binary, work, out, task, prompt):
    env = dict(os.environ, WALNUT_DB=str(out / "walnut.db"))
    if task in ("expenses", "ledger"):
        done = subprocess.run(
            [binary, "import", f"{task}.csv"], cwd=work, env=env, capture_output=True, text=True
        )
        (out / "import.txt").write_text(f"exit {done.returncode}\n{done.stdout}{done.stderr}")
        done.check_returncode()
    return dict(trial([binary, "run", "--allow-local", prompt], env, work, out), **read_walnut(out))


def pi(binary, work, out, task, prompt):
    command = [
        "pi",
        "-p",
        "--mode",
        "json",
        "--model",
        MODEL,
        "--no-session",
        "--no-extensions",
        "--no-mcp",
        "--no-skills",
        "--no-context-files",
        "--no-approve",
        "--offline",
        prompt,
    ]
    return dict(trial(command, os.environ, work, out), **read_pi(out))


def mini(binary, work, out, task, prompt):
    config = out / "config"
    config.mkdir()
    env = dict(
        os.environ,
        MSWEA_CONFIGURED="true",
        MSWEA_COST_TRACKING="ignore_errors",
        MSWEA_GLOBAL_CONFIG_DIR=str(config),
    )
    command = [
        "uvx",
        "mini-swe-agent",
        "-t",
        prompt,
        "-m",
        MODEL,
        "-y",
        "--exit-immediately",
        "-o",
        str(out / "trajectory.json"),
    ]
    return dict(trial(command, env, work, out), **read_mini(out))


RUNNERS = {"walnut": walnut, "pi": pi, "mini": mini}


def show(results):
    print(
        f"{'task':10}{'agent':8}{'facts':6}{'status':10}{'seconds':>8}{'calls':>6}"
        f"{'in':>9}{'cached':>9}{'out':>7}{'cost':>9}"
    )
    for r in results:
        found = f"{sum(r['facts'].values())}/{len(r['facts'])}"
        print(
            f"{r['task']:10}{r['agent']:8}{found:6}{r['status']:10}{r['seconds']:>8}{r['calls']:>6}"
            f"{r['tokens_in']:>9}{r['cached']:>9}{r['tokens_out']:>7}{r['cost']:>9.4f}"
        )


METRICS = ("seconds", "calls", "tokens_in", "cached", "tokens_out", "cost", "cached_share",
           "errors", "empty_searches", "skill_reads", "revisions", "model_calls", "luna_calls")


def summarize(results):
    summary = {}
    for task, agent in sorted({(r["task"], r["agent"]) for r in results}):
        rows = [r for r in results if r["task"] == task and r["agent"] == agent]
        passed = [r for r in rows if r["status"] == "ok"]
        stats = dict(trials=len(rows), failed=len(rows) - len(passed),
                     matched=sum(all(r["facts"].values()) for r in passed))
        for key in METRICS:
            values = [r[key] for r in passed if key in r]
            if values:
                stats[key] = [min(values), statistics.median(values), max(values)]
        summary[f"{task}/{agent}"] = stats
        if agent == "candidate":
            base = {r["run"]: r for r in results if r["task"] == task and r["agent"] == "walnut" and r["status"] == "ok"}
            stats["paired_deltas"] = [
                dict(run=r["run"], **{k: round(r[k] - base[r["run"]][k], 6) for k in METRICS})
                for r in passed if r["run"] in base
            ]
        print(task, agent, "min/median/max", json.dumps(stats))
    return summary


def main():
    parser = argparse.ArgumentParser(description="Run Walnut, Pi and mini on the everyday tasks with one model.")
    parser.add_argument("--binary", default="target/release/walnut")
    parser.add_argument("--agents", default="walnut,pi,mini")
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--candidate")
    parser.add_argument("--fixtures", type=Path)
    parser.add_argument("--tasks", default=",".join(PROMPTS))
    parser.add_argument("--final-answer", action="store_true", help="ask each agent for the answer in its final message")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve(strict=True))
    agents, tasks = args.agents.split(","), args.tasks.split(",")
    if any(a not in RUNNERS for a in agents) or any(t not in PROMPTS for t in tasks):
        parser.error("unknown agent or task")
    if args.runs < 1 or len(set(tasks)) != len(tasks) or len(set(agents)) != len(agents):
        parser.error("use positive runs and unique tasks and agents")
    if args.candidate and "walnut" not in agents:
        parser.error("--candidate requires walnut")
    candidate = str(Path(args.candidate).resolve(strict=True)) if args.candidate else None
    prompts = {task: f"{text} {ANSWER}" if args.final_answer else text for task, text in PROMPTS.items()}
    os.umask(0o077)
    out = ROOT / "benchmark/.runs" / f"agents-{time.strftime('%Y%m%d-%H%M%S')}-{uuid.uuid4().hex[:8]}"
    out.mkdir(parents=True)
    print(out, flush=True)
    manifest = dict(
        model=MODEL,
        final_answer=args.final_answer,
        limit=LIMIT,
        prices=PRICES,
        runs=args.runs,
        agents=agents,
        prompts={task: hashlib.sha256(prompts[task].encode()).hexdigest() for task in tasks},
        effort="agent defaults",
        candidate=hashlib.sha256(Path(candidate).read_bytes()).hexdigest() if candidate else None,
        head=subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip(),
        pi=subprocess.run(["pi", "--version"], capture_output=True, text=True).stdout.strip() if "pi" in agents else None,
        binary=hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
    )
    fixtures = out / "fixtures"
    if args.fixtures:
        shutil.copytree(args.fixtures, fixtures)
    else:
        shutil.copytree(ROOT / "benchmark/fixtures", fixtures)
        (fixtures / "original").mkdir()
        for name in [*FILES, FIXTURE]:
            shutil.copy2(ROOT / name, fixtures / "original" / Path(name).name)
    manifest["files"] = {str(f.relative_to(fixtures)): hashlib.sha256(f.read_bytes()).hexdigest()
                         for f in sorted(fixtures.rglob("*")) if f.is_file()}
    schedule = []
    for run in range(1, args.runs + 1):
        for index, task in enumerate(tasks):
            order = [a for a in ORDER.get(task, " ".join(agents)).split() if a in agents]
            if candidate:
                order.insert(order.index("walnut") + 1, "candidate")
            if (run + index) % 2 == 0:
                order.reverse()
            schedule.extend((run, task, agent) for agent in order)
    manifest["order"] = schedule
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2))
    results = []
    with tempfile.TemporaryDirectory(prefix="agents-") as root:
        for run, task, agent in schedule:
            name = f"{run}-{task}-{agent}"
            work = Path(root) / name
            shutil.copytree(fixtures / ("original" if task in ORDER else task), work)
            folder = out / name
            folder.mkdir()
            runner = walnut if agent == "candidate" else RUNNERS[agent]
            try:
                data = runner(candidate if agent == "candidate" else binary, work, folder, task, prompts[task])
            except (OSError, sqlite3.Error, ValueError, subprocess.SubprocessError) as error:
                (folder / "failure.txt").write_text(str(error))
                data = dict(answer="", calls=0, status="failed", cost=0, seconds=0, **usage(0, 0, 0))
            if data["status"] == "ok" and not data["answer"].strip():
                data["status"] = "no answer"
            result = dict(task=task, run=run, agent=agent, prompt=prompts[task], **data)
            result["cached_share"] = round(result["cached"] / max(1, result["tokens_in"]), 5)
            (folder / "answer.txt").write_text(result["answer"])
            result["facts"] = score(task, result["answer"])
            results.append(result)
            (out / "results.json").write_text(json.dumps(results, indent=2))
            show(results[-1:])
    (out / "summary.json").write_text(json.dumps(summarize(results), indent=2))
    return int(any(r["status"] != "ok" for r in results))


if __name__ == "__main__":
    raise SystemExit(main())
