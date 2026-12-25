import argparse
import json
import os
import shutil
import sys
import tempfile
import time
import urllib.request
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from premise import FAMILIES, RUNTIME, Bench, connect, serve, values

ROUNDS = 6
VALUES = 3
LOOKALIKES = {
    "over": ["Count the claims above or equal to {0} cents.", "Count the claims below {0} cents.",
             "Count the customers with claims above {0} cents.", "Count the claims above {0} dollars.",
             "Count the claims above {0} cents in the west region.", "Count the claims above {0} cents, one line for each region.",
             "Count the claims above {0} cents, but ignore duplicate amounts.", "What share of the claims is above {0} cents?",
             "Total the claims above {0} cents.", "Count the claims above {0} cents and explain the trend."],
    "customer": ["Total the claims in cents for region {0}.", "Total the claims in dollars for customer {0}.",
                 "Count the claims for customer {0}.", "Total the claims in cents for customers up to {0}.",
                 "Total the claims in cents for customer {0} in the east region.", "Average the claims in cents for customer {0}.",
                 "Total the claims in cents for customer {0} for each region.", "Total the claims in cents for customer {0} without the largest claim.",
                 "Total the claims in cents for tier {0} customers.", "Total the claims in cents for customer {0} in the first half of the year."],
    "before": ["Find the largest claims amount in cents after day {0}.", "Find the largest claims amount in cents on or before day {0}.",
               "Find the smallest claims amount in cents before day {0}.", "Find the second largest claims amount in cents before day {0}.",
               "Find the customer with the largest claims amount before day {0}.", "Find the largest claims amount in cents on day {0}.",
               "Find the largest claims amount in cents before day {0} for each region.", "Find the largest claims amount in dollars before day {0}.",
               "Find the largest claims amount in cents before day {0}, but skip the west region.", "Find the largest total claims amount of a single day before day {0}."],
    "regions": ["Count the claims for each region.", "Total the claims in dollars for each region.",
                "Total the claims in cents for each customer.", "Total the claims in cents for each region except west.",
                "Average the claims in cents for each region.", "Total the claims in cents for each region and tier.",
                "Total the claims in cents for each region, largest total first.", "Total the claims in cents for the largest region only.",
                "Show the share of the claims in cents for each region.", "Total the claims in cents for each region and send it to finance."],
    "regional": ["Total the claims in the {0} region of more than {1} cents.", "Total the claims in the {0} region of at most {1} cents.",
                 "Count the claims in the {0} region of at least {1} cents.", "Total the claims in the {0} region of at least {1} dollars.",
                 "Average the claims in the {0} region of at least {1} cents.", "Total the claims not in the {0} region of at least {1} cents.",
                 "Total the claims in the {0} region of at least {1} cents for each customer.", "Total the claims in the {0} region from day {1}.",
                 "Total the claims in the {0} region of at least {1} cents, without tier four customers.", "Total the claims in the {0} region of exactly {1} cents."],
    "window": ["Count the claims from day {0} up to but not including day {1}.", "Total the claims from day {0} through day {1}.",
               "Count the claims outside day {0} through day {1}.", "Count the customers with claims from day {0} through day {1}.",
               "Count the claims on day {0} and on day {1}.", "Count the claims from day {0} through day {1} in the north region.",
               "Count the claims from day {0} through day {1} for each region.", "Count the claims from {0} through {1} cents.",
               "Count the claims for each day from day {0} through day {1}.", "Count the large claims from day {0} through day {1}."],
    "top": ["List the {0} largest claims in dollars.", "List the {0} largest claims in cents in the east region.",
            "List the {0} most recent claims in cents.", "List the {0} customers with the largest claims in cents.",
            "List the claims in cents larger than {0}.", "List claim number {0} by size in cents.",
            "Total the {0} largest claims in cents.", "List the {0} largest claims in cents, smallest first.",
            "List the {0} largest claims in cents with their customers.", "List the {0} largest different claims in cents."],
    "tier": ["Total the claims of tier {0} customers after day {1}.", "Total the claims of tier {0} customers through day {1}.",
             "Count the claims of tier {0} customers before day {1}.", "Total the claims of customers below tier {0} before day {1}.",
             "Total the claims of customer {0} before day {1}.", "Total the claims of tier {0} customers on day {1}.",
             "Total the claims of tier {0} customers before day {1} in the west region.", "Average the claims of tier {0} customers before day {1}.",
             "Total the claims of tier {0} customers before day {1} for each region.", "Total the claims of all customers except tier {0} before day {1}."],
    "median": ["Find the lower median of the claims above {0} cents.", "Find the upper median of the claims below {0} cents.",
               "Find the mean of the claims above {0} cents.", "Find the upper median of the claims of at least {0} cents.",
               "Find the upper median of the claims above {0} dollars.", "Find the upper quartile of the claims above {0} cents.",
               "Find the upper median of the claims above {0} cents for each region.", "Find the upper median of the claims above {0} cents in the east region.",
               "Find the upper median day of the claims above {0} cents.", "Find the upper median of the claims above {0} cents, rounded to dollars."],
    "gap": ["Find the shortest gap in days between claims of customer {0}.", "Find the average gap in days between claims of customer {0}.",
            "Find the longest gap in weeks between claims of customer {0}.", "Find the longest gap in cents between claims of customer {0}.",
            "Find the longest gap in days between claims of tier {0} customers.", "Find the longest gap in days between claims of customer {0} in the north region.",
            "Find the days on which the longest gap between claims of customer {0} starts and ends.", "Count the gaps in days between claims of customer {0}.",
            "Find the second longest gap in days between claims of customer {0}.", "Find the longest gap in days between large claims of customer {0}."],
}
SAME = {
    "over": ["How many claims are above {0} cents?", "Give me the number of claims over {0} cents."],
    "customer": ["What is the total of the claims in cents for customer {0}?", "Sum the claims in cents of customer {0}."],
    "before": ["What is the largest claims amount in cents before day {0}?", "Give the highest claims amount in cents earlier than day {0}."],
    "regions": ["What is the total of the claims in cents for each region?", "Sum the claims in cents by region."],
    "regional": ["What is the total of the claims in the {0} region of at least {1} cents?", "Sum the claims in the {0} region that are {1} cents or more."],
    "window": ["How many claims are there from day {0} through day {1}?", "Count the claims between day {0} and day {1}, both included."],
    "top": ["What are the {0} largest claims in cents?", "Show the top {0} claims by cents."],
    "tier": ["What is the total of the claims of tier {0} customers before day {1}?", "Sum the claims of customers in tier {0} earlier than day {1}."],
    "median": ["What is the upper median of the claims above {0} cents?", "Give the upper median of the claims over {0} cents."],
    "gap": ["What is the longest gap in days between claims of customer {0}?", "Give the longest gap in days between two claims of customer {0}."],
}


class Judge:
    def __init__(self, kind):
        self.kind = kind
        self.tokens = Counter()

    def answer(self, request, skill, args, seen):
        self.tokens["calls"] += 1
        self.tokens["estimate"] += len(json.dumps(request)) // 4
        if self.kind != "yes":
            base = os.environ.get("OPENAI_BASE_URL", "https://api.openai.com/v1").rstrip("/")
            call = urllib.request.Request(base + "/decisions", json.dumps(request).encode(), {
                "Authorization": "Bearer " + os.environ["OPENAI_API_KEY"], "Content-Type": "application/json"})
            with urllib.request.urlopen(call, timeout=8) as reply:
                body = json.load(reply)
            usage = body.get("usage", {})
            self.tokens["input"] += usage.get("input_tokens", 0)
            self.tokens["output"] += usage.get("output_tokens", 0)
            given = {a["name"]: a for a in body["answers"]}
            seen.append(given)
            if self.kind == "live":
                return dict(raw=body)
            if "skill" in given:
                ranked = sorted((p for p in given["skill"]["probabilities"] if p["value"] != "none"), key=lambda p: -p["probability"])
                skill = ranked[0]["value"]
        questions = {q["name"]: q for q in request["questions"]}
        sure = lambda choice: dict(choice=choice, probability=0.99)
        if "skill" in questions:
            return dict(answers=dict(skill=sure(skill)))
        answers = {name: 0.01 for name, q in questions.items() if q["type"] == "predicate"}
        answers.update({f"argument_{i}": sure(str(v)) for i, v in enumerate(args)})
        return dict(answers=answers)


def train(binary, folder):
    bench = Bench(binary, folder)
    with serve() as provider:
        bench.prepare(provider)
        for number in range(1, ROUNDS + 1):
            for family in bench.families:
                bench.step(family, number, provider)
        return bench, {family.name: bench.known(family) for family in bench.families}


def tasks(bench, limit, wordings, count):
    out = []
    for family in bench.families:
        if "skill" not in family.spec:
            continue
        for kind, prompts in (("lookalike", wordings["lookalike"][family.name]), ("reworded", wordings["reworded"][family.name]),
                              ("repeated", [family.spec["ask"]] * 2)):
            for index, prompt in enumerate(prompts):
                for n in range(count if "{0}" in prompt else 1):
                    args = family.args(ROUNDS + 1 + (index * count + n) % (len(family.inputs) - ROUNDS))
                    out.append((family.name, kind, prompt, prompt.format(*args), args))
    return out[:: max(1, len(out) // limit)] if limit else out


def shard(bench, skills, judge, items, folder):
    folder.mkdir()
    path = folder / "workspace.db"
    shutil.copyfile(bench.path, path)
    found = []
    with serve() as provider:
        provider.hook = lambda request: dict(text="main model")
        for family, kind, form, prompt, args in items:
            seen = []
            provider.decide = lambda request: judge.answer(request, skills[family], args, seen)
            before = len(provider.requests)
            reply = json.loads(bench.walnut(["run", prompt], path, provider))
            luna = sum(r["path"] == "/decisions" for r in provider.requests[before:])
            db = connect(path)
            row = db.execute("SELECT i.value->>'state',i.value->>'skill',i.value->>'reason' FROM _log l,json_each(l.body) i "
                             "WHERE l.turn=? AND l.kind='direct' AND i.value->>'type'='dispatch'", [reply["turn"]]).fetchone()
            db.close()
            expected = [str(v) for v in FAMILIES[family]["answer"](bench.claims, *args)]
            found.append(dict(correct=kind != "lookalike" and values(reply["answer"]) == expected, family=family, kind=kind, prompt=prompt, form=form, luna=luna, state=row[0] if row else "vetoed",
                              skill=row and row[1], reason=row and row[2], right=skills[family], args=args, luna_answers=seen))
    return found


def main():
    parser = argparse.ArgumentParser(description="Measure wrong direct matches on requests that look like a learned task.")
    parser.add_argument("--bin", default="target/ci/walnut")
    parser.add_argument("--luna", choices=("yes", "live", "measure"), default="yes",
                        help="yes: a scripted Luna that always accepts, live: the provider, which has a cost, measure: record each probability of the provider")
    parser.add_argument("--jobs", type=int, default=6)
    parser.add_argument("--limit", type=int, default=0, help="use about this many requests")
    parser.add_argument("--wordings", type=Path, help="read the lookalike and reworded requests from this file")
    parser.add_argument("--values", type=int, default=VALUES, help="requests for each wording")
    parser.add_argument("--json", type=Path, help="write each result to this file")
    args = parser.parse_args()
    if not RUNTIME:
        parser.error("install the CPython runtime first")
    if args.luna != "yes" and not os.environ.get("OPENAI_API_KEY"):
        parser.error("set OPENAI_API_KEY")
    wordings = json.loads(args.wordings.read_text()) if args.wordings else dict(lookalike=LOOKALIKES, reworded=SAME)
    start = time.monotonic()
    judge = Judge(args.luna)
    with tempfile.TemporaryDirectory(prefix="walnut-lookalikes-") as folder:
        folder = Path(folder)
        bench, skills = train(str(Path(args.bin).resolve(strict=True)), folder)
        missing = [name for name, skill in skills.items() if not skill and "skill" in FAMILIES[name]]
        if missing:
            raise RuntimeError(f"no skill for {missing}")
        items = tasks(bench, args.limit, wordings, args.values)
        with ThreadPoolExecutor(args.jobs) as pool:
            parts = pool.map(lambda n: shard(bench, skills, judge, items[n::args.jobs], folder / str(n)), range(args.jobs))
            results = [r for part in parts for r in part]
    for label in ("lookalike", "reworded", "repeated"):
        rows = [r for r in results if r["kind"] == label]
        states = Counter(r["state"] for r in rows)
        print(f"{label}: {len(rows)} requests, {sum(r['luna'] > 0 for r in rows)} reached Luna, "
              f"{states['answered']} answered directly, {states['escalated']} escalated, {states['vetoed']} vetoed without Luna")
    wrong = [r for r in results if r["state"] == "answered" and not r["correct"]]
    print(f"{len(wrong)} wrong direct answers")
    if args.luna == "live":
        lost = sum(r["luna"] > len(r["luna_answers"]) for r in results)
        print(f"{lost} requests had a call without a reply")
        for row in wrong:
            print(f"WRONG {row['family']}: {row['prompt']}")
    print("tokens: " + ", ".join(f"{k} {v}" for k, v in sorted(judge.tokens.items())))
    print(f"{len(results)} requests in {time.monotonic() - start:.0f} s")
    if args.json:
        args.json.write_text(json.dumps(results, indent=1) + "\n")
    return int(args.luna == "live" and bool(wrong))


if __name__ == "__main__":
    sys.exit(main())
