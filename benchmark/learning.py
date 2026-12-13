import argparse
import json
import os
import time
import uuid
from hashlib import sha256
from pathlib import Path
from statistics import median

import run

NAME = "field-log"
QUESTION = (
    "Compute the signed total for sample.bin using Python read('sample.bin'). "
    "Field log format: skip four header bytes, then read groups of 3 bytes to EOF. "
    "Each group has a flag byte and a two-byte unsigned little-endian amount. "
    "Add the amount for flag 1, subtract for flag 2, ignore other flags. "
    "Use the field-log skill if available. Return only the signed decimal integer."
)
TRAIN = (
    " Save a reusable Python procedure for this task as one SQLite skills row "
    "with skill='field-log', section='python', body=the Python source. "
    "Use language skill with code field-log to verify it on the file before answering."
)


def sample(seed):
    data = bytearray(b"FL\x00\xff")
    total = 0
    for i in range(50 + seed % 21):
        digest = sha256(f"field/{seed}/{i}".encode()).digest()
        flag = digest[0] % 3
        amount = int.from_bytes(digest[1:3], "little")
        total += (0, amount, -amount)[flag]
        data.extend((flag, *digest[1:3]))
    return bytes(data), str(total)


def trial(args, seed, stage, skill=None):
    data, expected = sample(seed)
    files = run.snapshot(run.FILES)
    files["sample.bin"] = data
    text = QUESTION + (TRAIN if stage == "train" else "")
    prompt = json.dumps([text, [[NAME, skill]] if skill else []])
    result = run.run(files, "learning", prompt, args)
    result.update(seed=seed, stage=stage, expected=expected, digest=sha256(data).hexdigest())
    result["correct"] = result["valid"] and result["answer"].strip() == expected
    verified_body = skill if stage == "warm" else dict(result.get("learned", [])).get(NAME)
    result["executed"] = [NAME, verified_body] in result.get("used", [])
    print(stage, result["correct"], result["executed"], result["usage"]["tokens"], flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description="Measure transfer of a model-written SQLite skill.")
    parser.add_argument("--native", required=True, type=Path)
    parser.add_argument("--live", action="store_true", required=True)
    parser.add_argument("--repeat", type=int, default=2)
    parser.add_argument("--calls", type=int, default=16)
    parser.add_argument("--timeout", type=int, default=180)
    args = parser.parse_args()
    if min(args.repeat, args.calls, args.timeout) < 1:
        parser.error("limits must be positive")
    if not run.API().key:
        parser.error("live runs require OPENAI_API_KEY")
    args.case = "learning"
    args.native = str(args.native.resolve(strict=True))
    os.umask(0o077)
    out = run.BASE / ".runs" / ("learning-" + time.strftime("%Y%m%d-%H%M%S") + "-" + uuid.uuid4().hex[:8])
    out.mkdir(parents=True)
    print(out, flush=True)
    manifest = dict(
        settings=vars(args),
        question=QUESTION,
        training=TRAIN,
        native_sha256=sha256(Path(args.native).read_bytes()).hexdigest(),
        models=["gpt-6.2-sol", "gpt-6-luna"],
        harness={p.name: sha256(p.read_bytes()).hexdigest() for p in run.BASE.glob("*.py")},
    )
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2))
    training = trial(args, 0, "train")
    (out / "train.json").write_text(json.dumps(training, indent=2))
    skill = dict(training.get("learned", [])).get(NAME)
    if not (training["correct"] and training["executed"] and skill):
        raise SystemExit("Training did not produce a verified skill")
    pairs = []
    for seed in range(1, args.repeat + 1):
        pair = {}
        for stage in ["cold", "warm"] if seed % 2 else ["warm", "cold"]:
            result = trial(args, seed, stage, skill if stage == "warm" else None)
            (out / f"{seed}-{stage}.json").write_text(json.dumps(result, indent=2))
            pair[stage] = result
        pairs.append(pair)
    summary = {"pairs": len(pairs), "training_tokens": training["usage"]["tokens"]}
    for stage in ("cold", "warm"):
        trials = [p[stage] for p in pairs]
        summary[stage] = dict(
            correct=sum(r["correct"] for r in trials),
            executed=sum(r["executed"] for r in trials),
            total_tokens=sum(r["usage"]["tokens"] for r in trials),
        )
    valid = [p for p in pairs if all(t["correct"] for t in p.values())]
    summary["correct_pairs"] = len(valid)
    if valid:
        metrics = {
            "tokens": lambda trial: trial["usage"]["tokens"],
            "uncached_input": lambda trial: trial["uncached_input"],
            "seconds": lambda trial: trial["seconds"],
            "model_calls": lambda trial: trial["trace"]["model_calls"],
        }
        for field, value in metrics.items():
            summary["median_change_" + field] = median(value(p["warm"]) - value(p["cold"]) for p in valid)
    (out / "summary.json").write_text(json.dumps(summary, indent=2))
    print(json.dumps(summary, indent=2))
    return int(len(valid) != len(pairs) or summary["warm"]["executed"] != len(pairs))


if __name__ == "__main__":
    raise SystemExit(main())
