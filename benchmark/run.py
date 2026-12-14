import argparse
import json
import os
import re
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from pathlib import Path
from statistics import median

from provider import API, APIError

BASE = Path(__file__).resolve().parent
ROOT = BASE.parent
FILES = [
    "Cargo.toml",
    "src/PROMPT.md",
    "knowledge/architecture.md",
    *sorted(
        str(path.relative_to(ROOT))
        for folder in ("src", "sql")
        for path in (ROOT / folder).glob("*")
        if path.name != "benchmark.rs" and path.is_file() and path.suffix in (".rs", ".sql", ".json")
    ),
]
EXAMPLES = [
    f"examples/{name}"
    for name in ("expenses.csv", "expenses.xlsx", "invoices.json", "meeting-notes.txt", "travel-policy.md")
]
AMOUNTS = {
    "total": "10195.15",
    "approved": "9106.35",
    "pending": "992.80",
    "rejected": "96.00",
    "training over": "310.00",
    "training approved under": "170.00",
    "travel over": "32.20",
}
FINANCE = {
    **{name: rf"(?<![\d.]){re.escape(value)}(?!\d|\.\d)" for name, value in AMOUNTS.items()},
    "vienna rate": r"(?<![\d.])178(?:\.00)?\b(?!\.\d)",
    "missing receipts": r"(?s)(?=.*#21\b)(?=.*#33\b)(?=.*#44\b)",
    "taxi": r"#8\b",
    "invoice conflict": r"(?s)(?=.*2026-008)(?=.*Atlas)(?=.*Lumen)",
}
FALSE = {"vectorlab invoice": r"2026-008[^.\n]*VectorLab|VectorLab[^.\n]*2026-008"}
ARMS = {
    "solo": "Work alone without delegation.",
    "natural": "Choose how to solve this task, including whether to delegate.",
    "team": "Assemble a team of specialists. Decide how to divide the work and share evidence.",
    "shared": "Assemble a team. Collect evidence once and share it with specialists for analysis.",
    "independent": "Assemble your own team of specialists. Decide how many agents to use. Delegate early with verify=true. Have every specialist and the verifier inspect original files independently.",
}

ARMS["pooled"] = ARMS["team"]


def score(answer):
    text = re.sub(r"(?<=\d),(?=\d{3})", "", answer)
    missed = [k for k, v in FINANCE.items() if not re.search(v, text)]
    false = [k for k, v in FALSE.items() if re.search(v, text)]
    return dict(score=len(FINANCE) - len(missed) - len(false), missed=missed, false=false)


def budget_sheet(data):
    from io import BytesIO

    from openpyxl import load_workbook

    book = load_workbook(BytesIO(data), read_only=True, data_only=True)
    try:
        rows = book["Budget"].iter_rows(max_col=2, values_only=True)
        if next(rows) != ("Category", "Budget (EUR)"):
            raise ValueError("unexpected budget headers")
        limits = {name: amount for name, amount in rows if name and name != "Total"}
        if not limits or not all(isinstance(amount, (int, float)) for amount in limits.values()):
            raise ValueError("missing category budgets")
        return "Budget sheet from examples/expenses.xlsx, category limits in euros: " + json.dumps(limits)
    finally:
        book.close()


def snapshot(names):
    data = {}
    for name in names:
        path = ROOT / name
        if path.resolve() != path or not path.is_file() or path.stat().st_size > 500000:
            raise ValueError(f"unsafe snapshot entry {name}")
        data[name] = path.read_bytes()
    return data


def synthetic(path, body, mode, finance):
    if path == "/decisions":
        return {
            "answers": [
                dict(
                    name=q["name"],
                    probability=0.1,
                    choice=q.get("choices", [{"value": ""}])[0]["value"],
                    confidence=1,
                )
                for q in body["questions"]
            ],
            "usage": {"input_tokens": 10},
        }
    history = body["input"]
    count = sum(i.get("type") == "function_call_output" for i in history)
    if not count:
        source = "examples/meeting-notes.txt" if finance else "src/runtime.rs"
        code = f'request("read_local", {{"path": "{source}"}})'
        if mode in ("team", "shared", "independent", "pooled") and body["prompt_cache_key"] == "trial":
            code = 'request("delegate", {"tasks": ["Inspect first", "Inspect second"], "verify": True})'
        item = dict(
            type="function_call",
            name="exec",
            call_id="read",
            arguments=json.dumps(dict(language="python", code=code)),
        )
    else:
        marker = "STUDIO ORAH" if finance else "use crate"
        if not any(marker in str(i.get("output")) or '"done"' in str(i.get("output")) for i in history):
            raise ValueError("offline source probe failed")
        item = dict(
            type="message",
            role="assistant",
            content=[dict(type="output_text", text="Offline probe completed.")],
        )
    return {"output": [item], "usage": {"input_tokens": 100, "output_tokens": 10}}


def serve(channel, live, mode, nonce, limit, finance, probe=None):
    api = API()
    lock = threading.Lock()

    def handle(request):
        number, path, body = request
        response = error = None
        try:
            body = json.loads(body)
            if path not in ("/responses", "/decisions"):
                raise ValueError("unexpected path")
            if probe is not None:
                response = probe(path, body)
            elif not live:
                response = synthetic(path, body, mode, finance)
            elif path == "/responses":
                if body["model"] != "gpt-6.2-sol" or any(t.get("type") != "function" for t in body["tools"]):
                    raise ValueError("unsupported model or tool")
                key = nonce + "-" + body["prompt_cache_key"]
                if mode == "pooled":
                    key = nonce
                    identity = re.search(r"(?m)^Session [^\n]+ · started [^\n]+$", body["instructions"])
                    if identity and body["input"][-1].get("role") == "developer":
                        body["instructions"] = body["instructions"].replace(identity[0], "")
                        body["input"][-1]["content"] += "\n" + identity[0]
                response = api.respond(
                    body["model"],
                    body["instructions"],
                    body["input"],
                    body["tools"],
                    body["reasoning"]["effort"],
                    key,
                    body["tool_choice"],
                )
            else:
                if body["model"] != "gpt-6-luna":
                    raise ValueError("unexpected decision model")
                response = api.post(
                    path,
                    {k: body[k] for k in ("model", "input", "questions")},
                    timeout=60,
                    tries=3,
                )
        except APIError as exc:
            error = (
                "context_length_exceeded"
                if "context" in str(exc).lower() and "exceed" in str(exc).lower()
                else "provider rejected request"
            )
        except Exception as exc:
            error = type(exc).__name__ + " in broker"
        if response is not None:
            response = json.dumps(response, ensure_ascii=False)
        with lock:
            channel.sendall(json.dumps([number, response, error]).encode() + b"\n")

    with channel, channel.makefile("rb") as reader, ThreadPoolExecutor(12) as pool:
        for _ in range(limit):
            line = reader.readline(16000000)
            if not line or not line.endswith(b"\n"):
                return
            pool.submit(handle, json.loads(line))
        if reader.readline(16000000):
            print("Model request limit exceeded", file=sys.stderr)
            channel.shutdown(socket.SHUT_RDWR)


def execution_trace(db):
    rows = db.execute("""
        SELECT l.id, json_extract(f.value,'$.call_id'), json_extract(f.value,'$.arguments'),
               r.body->>'output'
        FROM _log l JOIN json_each(l.body) f
        LEFT JOIN _log r ON r.turn=l.turn AND r.kind='result'
          AND r.body->>'call_id'=json_extract(f.value,'$.call_id')
        WHERE l.kind='model' AND f.type='object' AND f.value->>'type'='function_call'
        ORDER BY l.id,f.key
    """)
    steps = []
    for batch, call, arguments, output in rows:
        try:
            args = json.loads(arguments) if isinstance(arguments, str) else arguments
        except ValueError:
            args = None
        args = args if isinstance(args, dict) else {}
        code = str(args.get("code", ""))
        language = args.get("language")
        operations = re.findall(r"""\b(?:request|host)\s*\(\s*['"]([a-z_]+)['"]""", code)
        steps.append(
            dict(
                batch=batch,
                call=call,
                language=language,
                operations=operations,
                aggregate=bool(re.search(r"(?i)\b(?:sum|count|avg|min|max)\s*\(", code)),
                host=bool(re.search(r"\bhost\s*\(", code)),
                status="missing" if output is None else "error" if str(output).startswith("error:") else "ok",
            )
        )
    return steps


def trace(state):
    path = state / "trial.db"
    if not path.is_file() or path.is_symlink():
        return {}
    db = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)
    try:
        calls = db.execute("SELECT session, kind,tok_in,cached,tok_out FROM _usage ORDER BY id").fetchall()
        reads = db.execute("""SELECT DISTINCT turn,sha256 FROM _team_evidence
            WHERE json_extract(source,'$[0]')='read_local' AND length(excerpt)>0
            AND coalesce(json_extract(CASE WHEN json_valid(excerpt) THEN excerpt END,'$.entries'), '')=''""").fetchall()
        messages = db.execute("SELECT count(*),count(seen) FROM _team_messages WHERE kind='message'").fetchone()
        return dict(
            calls=calls,
            executions=execution_trace(db),
            host_calls=(
                db.execute("SELECT count(*) FROM _log WHERE kind='host'").fetchone()[0]
                + db.execute(
                    "SELECT count(*) FROM _wasm_effects WHERE kind IN ('sql_read','sql_exec','luna_judge','host_call')"
                ).fetchone()[0]
            ),
            model_calls=sum(kind == "model" for _, kind, *_ in calls),
            tool_results=db.execute("SELECT count(*) FROM _log WHERE kind='result'").fetchone()[0],
            reads=reads,
            repeated_excerpts=len(reads) - len({h for _, h in reads}),
            messages=messages,
        )
    except sqlite3.Error:
        return {}
    finally:
        db.close()


def run(files, mode, prompt, args, probe=None):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        source = root / "source"
        state = root / "state"
        state.mkdir()
        for name, data in files.items():
            dest = source / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)
        parent, child = socket.socketpair()
        with child:
            proc = subprocess.Popen(
                [
                    sys.executable,
                    "-IB",
                    str(BASE / "worker.py"),
                    str(child.fileno()),
                    mode,
                    prompt,
                    args.native,
                ],
                cwd=source,
                start_new_session=True,
                env={
                    "HOME": str(state),
                    "TMPDIR": str(state),
                    "TZ": "UTC",
                    "LC_ALL": "C.UTF-8",
                },
                pass_fds=(child.fileno(),),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                text=True,
            )
        broker = threading.Thread(
            target=serve,
            args=(
                parent,
                args.live,
                mode,
                uuid.uuid4().hex,
                args.calls,
                args.case == "finance",
                probe,
            ),
            daemon=True,
        )
        started = time.monotonic()
        broker.start()
        try:
            output, _ = proc.communicate(timeout=args.timeout)
            if proc.returncode:
                raise RuntimeError("broker closed" if proc.returncode == 3 else "worker failed")
            result = json.loads(output)
        except (RuntimeError, subprocess.TimeoutExpired, json.JSONDecodeError) as error:
            result = dict(
                mode=mode,
                valid=False,
                error=str(error) if isinstance(error, RuntimeError) else type(error).__name__,
            )
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
        result["trace"] = trace(state)
        if "usage" not in result:
            calls = result["trace"].get("calls", [])
            result.update(
                seconds=round(time.monotonic() - started, 3),
                usage=dict(
                    calls=len(calls),
                    tokens=sum(i + o for _, _, i, _, o in calls),
                    cached=sum(r[3] for r in calls),
                    output=sum(r[4] for r in calls),
                ),
                uncached_input=sum(r[2] - r[3] for r in calls),
            )
        return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--live",
        action="store_true",
        help="send snapshot excerpts to the configured model provider",
    )
    parser.add_argument(
        "--native",
        default="target/walnut-bench",
        metavar="PATH",
        help="use a Walnut binary built with --features benchmark",
    )
    parser.add_argument("--budget-sheet", action="store_true", help="include category limits from the finance workbook")
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--timeout", type=int, default=600)
    parser.add_argument("--calls", type=int, default=100)
    parser.add_argument("--modes", nargs="+", choices=ARMS, default=["solo", "natural", "team"])
    parser.add_argument("--case", choices=["roadmap", "coordination", "parallel", "finance"], default="roadmap")
    args = parser.parse_args()
    if args.budget_sheet and args.case != "finance":
        parser.error("--budget-sheet requires --case finance")
    if len(set(args.modes)) != len(args.modes):
        parser.error("select each mode once")
    if min(args.repeat, args.timeout, args.calls) < 1:
        parser.error("limits must be positive")
    if args.live and not API().key:
        parser.error("live runs require OPENAI_API_KEY")
    if not Path(args.native).is_file():
        parser.error("build a benchmark binary and pass its path with --native (see benchmark/README.md)")
    args.native = str(Path(args.native).resolve(strict=True))
    built = Path(args.native).stat().st_mtime_ns
    inputs = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", *(ROOT / "src").rglob("*"), *(ROOT / "sql").rglob("*")]
    if any(path.is_file() and path.stat().st_mtime_ns > built for path in inputs):
        print(
            "Walnut sources are newer than the benchmark binary. Check the build before comparing results.",
            file=sys.stderr,
        )
    os.umask(0o077)
    files = snapshot(FILES + (EXAMPLES if args.case == "finance" else []))
    prompt = (BASE / ("prompt.md" if args.case == "roadmap" else args.case + ".md")).read_text()
    if args.budget_sheet:
        prompt += "\n" + budget_sheet(files["examples/expenses.xlsx"])
    hashes = {name: sha256(data).hexdigest() for name, data in files.items()}
    manifest = dict(
        files=hashes,
        snapshot=sha256(json.dumps(hashes, sort_keys=True).encode()).hexdigest(),
        prompt=prompt,
        arms=ARMS,
        settings=vars(args),
        python=sys.version,
        native_sha256=sha256(Path(args.native).read_bytes()).hexdigest(),
        models=["gpt-6.2-sol", "gpt-6-luna"],
    )
    out = BASE / ".runs" / (time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:8])
    out.mkdir(parents=True)
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2))
    print(out, flush=True)
    samples = []
    ok = True
    for i in range(args.repeat):
        for mode in args.modes[:: (-1 if i % 2 else 1)]:
            result = run(files, mode, prompt + "\n" + ARMS[mode], args)
            if args.live and result["valid"]:
                review = out / ("review-" + uuid.uuid4().hex[:8] + ".md")
                review.write_text(result["answer"])
                result["review"] = review.name
                if args.case == "finance":
                    result.update(score(result["answer"]))
            (out / f"{i + 1}-{mode}.json").write_text(json.dumps(result, indent=2, ensure_ascii=False))
            print(mode, result["valid"], result["seconds"], result["usage"], flush=True)
            samples.append(result)
            ok &= result["valid"]

    summary = {}
    for mode in args.modes:
        valid = [x for x in samples if x["mode"] == mode and x["valid"]]
        summary[mode] = {"valid": len(valid), "total": args.repeat}
        if valid:
            for name in ("model_calls", "host_calls", "tool_results"):
                if all(name in x["trace"] for x in valid):
                    summary[mode]["median_" + name] = median(x["trace"][name] for x in valid)
            for field in (
                "seconds",
                "uncached_input",
                "tokens",
                "parent_tokens",
                "calls",
                "cached",
                "output",
                *(["score"] if args.case == "finance" and args.live else []),
            ):
                summary[mode]["median_" + field] = median(x[field] if field in x else x["usage"][field] for x in valid)
    (out / "summary.json").write_text(json.dumps(summary, indent=2))
    return int(not ok)


if __name__ == "__main__":
    sys.exit(main())
