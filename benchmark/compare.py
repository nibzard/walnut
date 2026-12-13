import argparse
import json
from collections import Counter
from pathlib import Path
from statistics import median

from run import score


def load(folder):
    manifest = json.loads((folder / "manifest.json").read_text())
    settings = manifest["settings"]
    settings.pop("native")
    if not settings["live"] or settings["case"] != "finance" or settings["modes"] != ["solo"]:
        raise ValueError(f"{folder} requires live solo finance results")
    binary = manifest.pop("native_sha256")
    trials = []
    for i in range(1, settings["repeat"] + 1):
        sample = json.loads((folder / f"{i}-solo.json").read_text())
        record = dict(folder=folder.name, trial=i, valid=sample["valid"])
        if sample["valid"]:
            trace = sample["trace"]
            if "executions" not in trace:
                raise ValueError(f"{folder} has no tool trace. Use runs from the updated benchmark runner.")
            steps = trace["executions"]
            batches = Counter(s["batch"] for s in steps)
            usage = sample["usage"]
            grading = score(sample["answer"])
            record.update(
                original_score=sample["score"],
                missed=grading["missed"],
                false=grading["false"],
                metrics=dict(
                    score=grading["score"],
                    seconds=sample["seconds"],
                    tokens=usage["tokens"],
                    cached=usage["cached"],
                    uncached_input=sample["uncached_input"],
                    output=usage["output"],
                    model_calls=trace["model_calls"],
                    luna_calls=usage["luna_calls"],
                    host_calls=trace["host_calls"],
                    tool_batches=len(batches),
                    multi_call_batches=sum(count > 1 for count in batches.values()),
                    sql=sum(s["language"] in ("reads", "sql") for s in steps),
                    python=sum(s["language"] == "python" for s in steps),
                    skills=sum(s["language"] == "skill" for s in steps),
                    aggregate_hints=sum(s["aggregate"] for s in steps),
                    tool_errors=sum(s["status"] != "ok" for s in steps),
                ),
            )
        else:
            record["error"] = sample.get("error", "incomplete trial")
        trials.append(record)
    return manifest, binary, trials


def main():
    parser = argparse.ArgumentParser(description="Compare matched live solo finance runs in the supplied pair order.")
    parser.add_argument("--pair", nargs=2, action="append", required=True, type=Path, metavar=("BASELINE", "CANDIDATE"))
    args = parser.parse_args()
    pairs = []
    folders = set()
    reference = None
    for left, right in args.pair:
        for folder in (left, right):
            if folder.resolve() in folders:
                parser.error("each run directory can only appear once")
            folders.add(folder.resolve())
        a, b = load(left), load(right)
        identity = (a[0], a[1], b[1])
        if a[0] != b[0] or (reference is not None and reference != identity):
            parser.error("mismatched manifests or binary order")
        reference = identity
        pairs.extend(zip(a[2], b[2], strict=True))
    valid = [(a["metrics"], b["metrics"]) for a, b in pairs if a["valid"] and b["valid"]]
    report = dict(binaries=reference[1:], total=len(pairs), valid=len(valid), pairs=pairs)
    if valid:
        report["medians"] = {
            k: dict(
                baseline=median(a[k] for a, _ in valid),
                candidate=median(b[k] for _, b in valid),
                paired_change=median(b[k] - a[k] for a, b in valid),
            )
            for k in valid[0][0]
        }
    print(json.dumps(report, indent=2))
    return int(len(valid) != len(pairs))


if __name__ == "__main__":
    raise SystemExit(main())
