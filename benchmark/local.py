import argparse
import json
import os
import re
import time
import uuid
from hashlib import sha256
from pathlib import Path
from statistics import median

import run

QUESTIONS = [
    "Inspect all claims and report the row count.",
    "Find the category of claim 17, then report that category's total in cents.",
    "Recover the exact reference for claim 24 from the first result.",
]
FIRST = "SELECT * FROM claims ORDER BY id"
CATEGORY = "SELECT category FROM claims WHERE id=17"
TOTAL = "SELECT sum(cents) FROM claims WHERE category="
PROGRAM = f"""category = host('sql', {{'code': '{CATEGORY}'}})
number = int(category.splitlines()[1])
amount = host('sql', {{'code': '{TOTAL}' + str(number)}})
int(amount.splitlines()[1])"""
ARMS = [f"{method}-{history}" for method in ("separate", "local", "sql") for history in ("full", "preview")]


def fixture(seed):
    rows = []
    for i in range(1, 49):
        ref = sha256(f"{seed}/{i}".encode()).hexdigest()
        rows.append([i, int(ref[:2], 16) % 6, int(ref[2:6], 16), ref])
    total = sum(row[2] for row in rows if row[1] == rows[16][1])
    return rows, ["48", str(total), rows[23][3]]


class Scenario:
    def __init__(self, method):
        self.method = method
        self.requests = []

    def __call__(self, path, body):
        if path == "/decisions":
            reply = run.synthetic(path, body, "solo", True, False)
            reply["usage"] = {"input_tokens": 0}
            return reply
        items = body["input"]
        turn = max(i for i, question in enumerate(QUESTIONS) if any(x.get("content") == question for x in items))
        outputs = {x["call_id"]: x["output"] for x in items if x.get("type") == "function_call_output"}
        self.requests.append(
            dict(
                turn=turn + 1,
                input_bytes=len(json.dumps(items, ensure_ascii=False, separators=(",", ":")).encode()),
                result_bytes=sum(len(v.encode()) for v in outputs.values()),
            )
        )

        def call(name, code, language="sql"):
            return dict(
                type="function_call",
                name="exec",
                call_id=name,
                arguments=json.dumps(dict(language=language, code=code)),
            )

        def answer(value):
            return dict(type="message", role="assistant", content=[dict(type="output_text", text=str(value))])

        if turn == 0:
            item = answer(len(outputs["rows"].splitlines()) - 1) if "rows" in outputs else call("rows", FIRST)
        elif turn == 1:
            if "total" in outputs:
                item = answer(int(outputs["total"].splitlines()[-1]))
            elif self.method == "sql":
                item = call("total", TOTAL + "(" + CATEGORY + ")")
            elif self.method == "local":
                item = call("total", PROGRAM, "python")
            elif "category" in outputs:
                item = call("total", TOTAL + str(int(outputs["category"].splitlines()[1])))
            else:
                item = call("category", CATEGORY)
        else:
            rows = outputs.get("recover", outputs["rows"])
            if "recover" in outputs:
                rows = rows.replace("\\n", "\n").replace("\\t", "\t")
            match = re.search(r"(?m)^24\t\d+\t\d+\t([a-f0-9]{64})$", rows)
            if match:
                item = answer(match[1])
            else:
                query = re.search(r"Middle omitted\. Read (SELECT [^\]]+)", rows)
                if not query or "recover" in outputs:
                    raise ValueError("unavailable claim")
                item = call("recover", query[1])
        return dict(output=[item], usage=dict(input_tokens=0, output_tokens=0))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--native", required=True, type=Path)
    parser.add_argument("--repeat", type=int, default=6)
    parser.add_argument("--timeout", type=int, default=30)
    args = parser.parse_args()
    if min(args.repeat, args.timeout) < 1:
        parser.error("limits must be positive")
    args.native = str(args.native.resolve(strict=True))
    args.live, args.calls, args.case = False, 24, "local"
    os.umask(0o077)
    out = run.BASE / ".runs" / ("local-" + time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:8])
    out.mkdir(parents=True)
    print(out, flush=True)
    files = run.snapshot(run.FILES)
    manifest = dict(
        settings=vars(args),
        questions=QUESTIONS,
        native_sha256=sha256(Path(args.native).read_bytes()).hexdigest(),
        files={k: sha256(v).hexdigest() for k, v in files.items()},
        harness={p.name: sha256(p.read_bytes()).hexdigest() for p in run.BASE.glob("*.py")},
    )
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2))
    samples = []
    for i in range(args.repeat):
        rows, expected = fixture(i)
        prompt = json.dumps([json.dumps(rows), QUESTIONS])
        start = i % len(ARMS)
        for arm in ARMS[start:] + ARMS[:start]:
            method, history = arm.split("-")
            probe = Scenario(method)
            result = run.run(files, "local-" + history, prompt, args, probe)
            trace = result["trace"]
            result.pop("usage", None)
            result.pop("uncached_input", None)
            result.update(
                arm=arm,
                seed=i,
                requests=probe.requests,
                expected=expected,
                model_calls=len(probe.requests),
                host_calls=trace.get("host_calls"),
                input_bytes=sum(r["input_bytes"] for r in probe.requests),
                lookup_bytes=sum(r["input_bytes"] for r in probe.requests if r["turn"] == 3),
            )
            result["valid"] &= (
                result.get("answers") == expected
                and result["host_calls"] == (2 if method == "local" else 0)
                and result["model_calls"] == trace.get("model_calls")
                and [sum(r["turn"] == t for r in probe.requests) for t in (1, 2, 3)]
                == [2, 3 if method == "separate" else 2, 2 if history == "preview" else 1]
            )
            (out / f"{i + 1}-{arm}.json").write_text(json.dumps(result, indent=2))
            samples.append(result)
    summary = {}
    for arm in ARMS:
        valid = [s for s in samples if s["arm"] == arm and s["valid"]]
        summary[arm] = dict(valid=len(valid), total=args.repeat)
        if valid:
            for field in ("model_calls", "host_calls", "input_bytes", "lookup_bytes", "seconds"):
                summary[arm]["median_" + field] = median(s[field] for s in valid)
    paired = {}
    by_seed = {(s["seed"], s["arm"]): s for s in samples if s["valid"]}
    for before, after in [
        ("local-full", "sql-full"),
        ("local-preview", "sql-preview"),
        ("sql-full", "sql-preview"),
        ("separate-full", "sql-preview"),
        ("separate-full", "local-full"),
        ("separate-preview", "local-preview"),
        ("separate-full", "separate-preview"),
        ("local-full", "local-preview"),
        ("separate-full", "local-preview"),
    ]:
        pairs = [
            (by_seed[i, before], by_seed[i, after])
            for i in range(args.repeat)
            if (i, before) in by_seed and (i, after) in by_seed
        ]
        delta = {"pairs": len(pairs)}
        if pairs:
            for field in ("model_calls", "input_bytes", "lookup_bytes", "seconds"):
                delta["median_delta_" + field] = median(b[field] - a[field] for a, b in pairs)
        paired[f"{before} to {after}"] = delta
    (out / "paired.json").write_text(json.dumps(paired, indent=2))
    (out / "summary.json").write_text(json.dumps(summary, indent=2))
    print(json.dumps(summary, indent=2))
    return int(any(not s["valid"] for s in samples))


if __name__ == "__main__":
    raise SystemExit(main())
