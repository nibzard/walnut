import argparse
import json
import os
import time
import uuid
from hashlib import sha256
from pathlib import Path
from statistics import median

import run
from learning import NAME, QUESTION, TRAIN, sample

TASK = QUESTION.replace("Field log format:", "Record format:").replace("Use the field-log skill if available. ", "")
TRAINING = (
    TASK
    + TRAIN
    + " Add a second row with the same skill and section='description'. Describe its purpose, input and output in 140 characters."
)
CONTROL = "Read sample.bin and return only the number of bytes, not a signed total. Do not execute a total calculation."
STAGES = ["cold", "manual", "automatic", "named", "control"]


def trial(args, seed, stage, catalog):
    data, expected = sample(seed)
    files = run.snapshot(run.FILES)
    files["sample.bin"] = data
    text = {"train": TRAINING, "named": QUESTION, "control": CONTROL}.get(stage, TASK)
    if stage == "control":
        expected = str(len(data))
    prompt = json.dumps([text, catalog if stage != "cold" else [], stage != "manual"])
    r = run.run(files, "discovery", prompt, args)
    body = catalog[0][2] if catalog else dict(r.get("learned", [])).get(NAME)
    r.update(
        stage=stage,
        seed=seed,
        digest=sha256(data).hexdigest(),
        expected=expected,
        correct=r["valid"] and r["answer"].strip() == expected,
        offered=any(row[0] == NAME for row in r.get("candidates", [])),
        chosen=r.get("selected") == NAME,
        executed=[NAME, body] in r.get("used", []),
    )
    print(seed, stage, r["correct"], r["offered"], r["chosen"], r["executed"], r["usage"]["tokens"], flush=True)
    return r


def main():
    parser = argparse.ArgumentParser(description="Measure automatic discovery with chat recall disabled.")
    parser.add_argument("--native", required=True, type=Path)
    parser.add_argument("--live", action="store_true", required=True)
    parser.add_argument("--repeat", type=int, default=2)
    parser.add_argument("--calls", type=int, default=16)
    parser.add_argument("--timeout", type=int, default=180)
    args = parser.parse_args()
    if min(args.repeat, args.calls, args.timeout) < 1 or not run.API().key:
        parser.error("use positive limits and set OPENAI_API_KEY")
    args.case = "discovery"
    args.native = str(args.native.resolve(strict=True))
    os.umask(0o077)
    out = run.BASE / ".runs" / ("discovery-" + time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:8])
    out.mkdir(parents=True)
    print(out, flush=True)
    manifest = dict(
        settings=vars(args),
        task=TASK,
        named=QUESTION,
        training=TRAINING,
        control=CONTROL,
        native_sha256=sha256(Path(args.native).read_bytes()).hexdigest(),
        models=["gpt-6.2-sol", "gpt-6-luna"],
        harness={p.name: sha256(p.read_bytes()).hexdigest() for p in run.BASE.glob("*.py")},
    )
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2))
    training = trial(args, 0, "train", [])
    (out / "train.json").write_text(json.dumps(training, indent=2))
    description = dict(training.get("descriptions", [])).get(NAME)
    if not (training["correct"] and training["executed"] and description):
        raise SystemExit("Training did not produce a verified described skill")
    catalog = [[NAME, "python", dict(training["learned"])[NAME]], [NAME, "description", description]]
    trials = []
    for seed in range(1, args.repeat + 1):
        for stage in STAGES if seed % 2 else reversed(STAGES):
            result = trial(args, seed, stage, catalog)
            (out / f"{seed}-{stage}.json").write_text(json.dumps(result, indent=2))
            trials.append(result)
    summary = {"training_tokens": training["usage"]["tokens"]}
    for stage in STAGES:
        rows = [r for r in trials if r["stage"] == stage]
        stats = {k: sum(r[k] for r in rows) for k in ("valid", "correct", "offered", "chosen", "executed")}
        valid = [r for r in rows if r["valid"]]
        if valid:
            stats.update(
                total_tokens=sum(r["usage"]["tokens"] for r in valid),
                median_seconds=median(r["seconds"] for r in valid),
                median_calls=median(r["trace"]["model_calls"] for r in valid),
                median_uncached=median(r["uncached_input"] for r in valid),
                route_calls=sum(kind == "luna:route" for r in valid for _, kind, *_ in r["trace"]["calls"]),
            )
        summary[stage] = stats
    (out / "summary.json").write_text(json.dumps(summary, indent=2))
    print(json.dumps(summary, indent=2))
    return int(any(not r["correct"] or (r["stage"] == "control" and r["executed"]) for r in trials))


if __name__ == "__main__":
    raise SystemExit(main())
