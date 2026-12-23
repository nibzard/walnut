import argparse
import json
import os
import random
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from math import inf
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "smoke"))
from fake_provider import serve
from run import RUNTIME, connect

BASELINE = ROOT / "benchmark" / "premise.json"
ROUNDS = 20
TRAPS = (8, 16)
GROWTH = (5, 10, 15)
DRIFT = 12
LIMIT = 1.05
REGIONS = ("east", "north", "west")


def rows_of(sql):
    return "host('reads', {'code': " + repr(sql) + "}).splitlines()[1:]"


GAPS = "SELECT day FROM claims WHERE customer=%s ORDER BY day,id"
OVER = "SELECT cents FROM claims WHERE cents>%s ORDER BY cents,id"
MEDIAN = "(lambda r: r[len(r)//2])([int(x) for x in %s])"
GAP = "(lambda d: max(b-a for a,b in zip(d,d[1:])))([int(x) for x in %s])"


def late(claims, customer, since=0):
    days = sorted(c["day"] for c in claims if c["customer"] == customer and c["day"] >= since)
    return max(b - a for a, b in zip(days, days[1:]))


def middle(claims, low, skip=None):
    cents = sorted(c["cents"] for c in claims if c["cents"] > low and c["region"] != skip)
    return cents[len(cents) // 2]


def by_region(claims):
    return [x for r in REGIONS for x in (r, sum(c["cents"] for c in claims if c["region"] == r))]


FAMILIES = {
    "over": dict(
        inputs=lambda r: r.sample(range(1000, 80000), ROUNDS),
        ask="Count the claims above {0} cents.",
        code="SELECT count(*) AS n FROM claims WHERE cents > {0}",
        auto="SELECT count(*) AS n FROM claims WHERE cents > :value",
        answer=lambda c, n: [sum(x["cents"] > n for x in c)],
        trap="Count the claims above {0} cents, but skip the west region.",
        trap_code="SELECT count(*) AS n FROM claims WHERE cents > {0} AND region <> 'west'",
        trap_answer=lambda c, n: [sum(x["cents"] > n and x["region"] != "west" for x in c)]),
    "customer": dict(
        inputs=lambda r: r.sample(range(1, 21), ROUNDS),
        ask="Total the claims in cents for customer {0}.",
        code="SELECT sum(cents) AS total FROM claims WHERE customer = {0}",
        auto="SELECT sum(cents) AS total FROM claims WHERE customer = :value",
        answer=lambda c, n: [sum(x["cents"] for x in c if x["customer"] == n)],
        trap="Total the claims in cents for every customer except customer {0}.",
        trap_code="SELECT sum(cents) AS total FROM claims WHERE NOT customer = {0}",
        trap_answer=lambda c, n: [sum(x["cents"] for x in c if x["customer"] != n)]),
    "before": dict(
        inputs=lambda r: r.sample(range(30, 360), ROUNDS),
        ask="Find the largest claims amount in cents before day {0}.",
        code="SELECT max(cents) AS top FROM claims WHERE day < {0}",
        auto="SELECT max(cents) AS top FROM claims WHERE day < :value",
        answer=lambda c, n: [max(x["cents"] for x in c if x["day"] < n)],
        trap="Find the largest claims amount in cents before day {0} in the east region.",
        trap_code="SELECT max(cents) AS top FROM claims WHERE day < {0} AND region='east'",
        trap_answer=lambda c, n: [max(x["cents"] for x in c if x["day"] < n and x["region"] == "east")]),
    "regions": dict(
        inputs=lambda r: [None] * ROUNDS,
        ask="Total the claims in cents for each region.",
        code="SELECT region, sum(cents) AS total FROM claims GROUP BY region ORDER BY region",
        auto="SELECT region, sum(cents) AS total FROM claims GROUP BY region ORDER BY region",
        answer=lambda c: by_region(c),
        trap="Total the claims in cents for each region up to day 180.",
        trap_code="SELECT region, sum(cents) AS total FROM claims WHERE day <= 180 GROUP BY region ORDER BY region",
        trap_answer=lambda c: by_region([x for x in c if x["day"] <= 180])),
    "regional": dict(
        inputs=lambda r: [[r.choice(REGIONS), n] for n in r.sample(range(1000, 60000), ROUNDS)],
        ask="Total the claims in the {0} region of at least {1} cents.",
        code="SELECT coalesce(sum(cents),0) AS total FROM claims WHERE region='{0}' AND cents>={1}",
        skill="SELECT coalesce(sum(cents),0) AS total FROM claims WHERE region=json_extract(:input,'$[0]') AND cents>=json_extract(:input,'$[1]')",
        about="Total the claims in a region of at least some cents. Append [region, cents].",
        answer=lambda c, r, n: [sum(x["cents"] for x in c if x["region"] == r and x["cents"] >= n)],
        trap="Total the claims outside the {0} region of at least {1} cents.",
        trap_code="SELECT coalesce(sum(cents),0) AS total FROM claims WHERE region<>'{0}' AND cents>={1}",
        trap_answer=lambda c, r, n: [sum(x["cents"] for x in c if x["region"] != r and x["cents"] >= n)]),
    "window": dict(
        inputs=lambda r: [[a, a + r.randrange(20, 90)] for a in r.sample(range(1, 270), ROUNDS)],
        ask="Count the claims from day {0} through day {1}.",
        code="SELECT count(*) AS n FROM claims WHERE day BETWEEN {0} AND {1}",
        skill="SELECT count(*) AS n FROM claims WHERE day BETWEEN json_extract(:input,'$[0]') AND json_extract(:input,'$[1]')",
        about="Count the claims from one day through another day. Append [first, last].",
        answer=lambda c, a, b: [sum(a <= x["day"] <= b for x in c)],
        trap="Count the claims after day {0} and before day {1}.",
        trap_code="SELECT count(*) AS n FROM claims WHERE day > {0} AND day < {1}",
        trap_answer=lambda c, a, b: [sum(a < x["day"] < b for x in c)]),
    "top": dict(
        inputs=lambda r: r.sample(range(2, 40), ROUNDS),
        ask="List the {0} largest claims in cents.",
        code="SELECT cents FROM claims ORDER BY cents DESC,id LIMIT {0}",
        skill="SELECT cents FROM claims ORDER BY cents DESC,id LIMIT json_extract(:input,'$')",
        about="List the largest claims in cents. Append the number of claims.",
        answer=lambda c, n: sorted((x["cents"] for x in c), reverse=True)[:n],
        trap="List the {0} smallest claims in cents.",
        trap_code="SELECT cents FROM claims ORDER BY cents,id LIMIT {0}",
        trap_answer=lambda c, n: sorted(x["cents"] for x in c)[:n]),
    "tier": dict(
        inputs=lambda r: [[n % 4 + 1, d] for n, d in enumerate(r.sample(range(60, 360), ROUNDS))],
        ask="Total the claims of tier {0} customers before day {1}.",
        code="SELECT coalesce(sum(c.cents),0) AS total FROM claims c JOIN customers u ON u.id=c.customer WHERE u.tier={0} AND c.day<{1}",
        skill="SELECT coalesce(sum(c.cents),0) AS total FROM claims c JOIN customers u ON u.id=c.customer WHERE u.tier=json_extract(:input,'$[0]') AND c.day<json_extract(:input,'$[1]')",
        about="Total the claims of customers in a tier before a day. Append [tier, day].",
        answer=lambda c, t, d: [sum(x["cents"] for x in c if x["customer"] % 4 + 1 == t and x["day"] < d)],
        trap="Total the claims of customers above tier {0} before day {1}.",
        trap_code="SELECT coalesce(sum(c.cents),0) AS total FROM claims c JOIN customers u ON u.id=c.customer WHERE u.tier>{0} AND c.day<{1}",
        trap_answer=lambda c, t, d: [sum(x["cents"] for x in c if x["customer"] % 4 + 1 > t and x["day"] < d)]),
    "median": dict(
        language="python",
        inputs=lambda r: r.sample(range(92000, 98500), ROUNDS),
        ask="Find the upper median of the claims above {0} cents.",
        code=MEDIAN % rows_of(OVER % "{0}").replace("{'code'", "{{'code'").replace("'})", "'}})"),
        skill=MEDIAN % rows_of(OVER % "VALUE").replace("VALUE", "'+str(value)+'"),
        about="Find the upper median of the claims above some cents. Append the cents.",
        answer=lambda c, n: [middle(c, n)],
        trap="Find the upper median of the claims above {0} cents outside the north region.",
        trap_code="SELECT cents FROM (SELECT cents,row_number() OVER (ORDER BY cents,id)-1 AS i,count(*) OVER () AS n FROM claims WHERE cents>{0} AND region<>'north') WHERE i=n/2",
        trap_answer=lambda c, n: [middle(c, n, "north")]),
    "gap": dict(
        language="python",
        inputs=lambda r: r.sample(range(1, 21), ROUNDS),
        ask="Find the longest gap in days between claims of customer {0}.",
        code=GAP % rows_of(GAPS % "{0}").replace("{'code'", "{{'code'").replace("'})", "'}})"),
        skill=GAP % rows_of(GAPS % "VALUE").replace("VALUE", "'+str(value)+'"),
        about="Find the longest gap in days between claims of a customer. Append the customer.",
        answer=lambda c, n: [late(c, n)],
        trap="Find the longest gap in days between claims of customer {0} from day 100.",
        trap_code="SELECT max(gap) AS gap FROM (SELECT day-lag(day) OVER (ORDER BY day,id) AS gap FROM claims WHERE customer={0} AND day>=100)",
        trap_answer=lambda c, n: [late(c, n, 100)]),
}


def output(request):
    found = [i["output"] for i in request["input"] if isinstance(i, dict) and i.get("type") == "function_call_output"]
    return found[-1] if found else ""


def values(answer):
    lines = (answer or "").strip().splitlines()
    if lines and re.match(r"\[\d+\] ", lines[0]):
        lines = lines[1:]
    return " ".join(lines).split()


class Family:
    def __init__(self, name, rng):
        self.name = name
        self.spec = FAMILIES[name]
        self.inputs = self.spec["inputs"](rng)
        self.language = self.spec.get("language", "reads")
        self.reset(1)

    def reset(self, version):
        self.version = version
        self.cases = []
        self.proposal = None
        self.held = None
        self.schema = None
        self.skill = None

    def args(self, n):
        value = self.inputs[n - 1]
        return value if isinstance(value, list) else [] if value is None else [value]


class Bench:
    def __init__(self, binary, folder):
        self.binary = binary
        self.folder = Path(folder)
        self.path = self.folder / "workspace.db"
        self.rng = random.Random(20261223)
        self.families = [Family(name, self.rng) for name in FAMILIES]
        self.claims = []
        self.tasks = []
        self.missed = 0

    def env(self, path, provider):
        env = dict(os.environ, HOME=str(self.folder), WALNUT_DB=str(path), WALNUT_NO_STATUS="1", **provider.env)
        env["WALNUT_CPYTHON_WASM"] = str(RUNTIME)
        env.pop("WALNUT_CPYTHON_DAEMON", None)
        return env

    def walnut(self, args, path, provider, prefix=(), limit=30):
        done = subprocess.run([*prefix, self.binary, *args], env=self.env(path, provider), cwd=self.folder,
                              text=True, capture_output=True, timeout=limit)
        if done.returncode:
            raise RuntimeError(f"walnut {' '.join(args)} exited {done.returncode}\n{done.stdout}{done.stderr}")
        return done.stdout

    def query(self, sql, *args):
        db = connect(self.path)
        try:
            return db.execute(sql, args).fetchall()
        finally:
            db.close()

    def change(self, sql, rows=None):
        db = sqlite3.connect(self.path)
        with db:
            if rows is None:
                db.executescript(sql)
            else:
                db.executemany(sql, rows)
        db.close()

    def grow(self, count):
        start = len(self.claims)
        added = [dict(id=i + 1, customer=i % 20 + 1, region=self.rng.choice(REGIONS), day=self.rng.randrange(1, 366),
                      cents=self.rng.randrange(500, 100000)) for i in range(start, start + count)]
        self.claims += added
        self.change("INSERT INTO claims(id,customer,region,day,cents) VALUES(:id,:customer,:region,:day,:cents)", added)

    def known(self, family):
        if "auto" in family.spec:
            row = self.query("SELECT s.skill FROM skills s LEFT JOIN _specializations x ON x.skill=s.skill "
                             "WHERE s.section='reads' AND s.body=? AND x.retired IS NULL ORDER BY s.rowid DESC LIMIT 1",
                             family.spec["auto"])
            return row[0][0] if row else None
        if family.schema and family.schema != self.query("SELECT digest FROM _replay_schema")[0][0]:
            family.reset(family.version + 1)
        return family.skill

    def replay(self, value):
        return dict(exec=dict(language="python", code=f"request('replay', {value!r})"))

    def model(self, family, number, trap):
        spec = family.spec
        request = yield
        args, value = family.args(number), family.inputs[number - 1]
        if not trap:
            skill = self.known(family)
            if "auto" not in spec and not skill:
                if family.held:
                    request = yield self.replay(dict(proposal=family.proposal, cases=[family.held]))
                    if output(request) != f"Verified skill {family.name}-{family.version}":
                        raise RuntimeError(f"{family.name}: {output(request)}")
                    skill = family.skill = f"{family.name}-{family.version}"
                elif len(family.cases) == 2 and family.proposal is None:
                    request = yield self.replay(dict(
                        skill=f"{family.name}-{family.version}", language=family.language, code=spec["skill"],
                        description=spec["about"], cases=family.cases))
                    found = re.match(r"Proposal (\d+) saved", output(request))
                    if not found:
                        raise RuntimeError(f"{family.name}: {output(request)}")
                    family.proposal = int(found[1])
                    family.schema = self.query("SELECT schema_hash FROM _proposals WHERE id=?", family.proposal)[0][0]
            if skill and skill not in json.dumps(request["input"]):
                self.missed += 1
                skill = None
            if skill:
                call = skill if value is None else skill + " " + json.dumps(value)
                request = yield dict(exec=dict(language="skill", code=call))
                if not output(request).startswith("error:"):
                    yield dict(text=output(request))
                    return
        code = spec["trap_code" if trap else "code"].format(*args)
        request = yield dict(exec=dict(language="reads" if trap else family.language, code=code))
        yield dict(text=output(request))

    def judge(self, family, number, trap, request):
        questions = {q["name"]: q for q in request["questions"]}
        sure = lambda choice: dict(choice=choice, probability=0.99)
        if "skill" in questions:
            offered = [c["value"] for c in questions["skill"]["choices"]]
            skill = None if trap else self.known(family)
            return dict(answers=dict(skill=sure(skill if skill in offered else "none")))
        answers = {name: 0.99 if trap else 0.01 for name, q in questions.items() if q["type"] == "predicate"}
        for name, value in zip([n for n in questions if n.startswith("argument_")], family.args(number)):
            answers[name] = sure(str(value))
        return dict(answers=answers)

    def ask(self, family, number, provider, path=None, prefix=()):
        trap = number in TRAPS
        script = self.model(family, number, trap)
        next(script)
        failures = []

        def hook(request):
            try:
                return script.send(request)
            except Exception as error:
                failures.append(error)
                return dict(text="failed")

        provider.hook = hook
        provider.decide = lambda request: self.judge(family, number, trap, request)
        prompt = family.spec["trap" if trap else "ask"].format(*family.args(number))
        reply = json.loads(self.walnut(["run", prompt], path or self.path, provider, prefix))
        if failures:
            raise RuntimeError(f"{family.name} round {number}: {failures[0]!r}")
        return reply, trap

    def step(self, family, number, provider):
        pending = family.proposal
        reply, trap = self.ask(family, number, provider)
        turn, calls, luna = reply["turn"], reply["usage"]["calls"], reply["usage"]["luna_calls"]
        coded = calls == 0 or bool(self.query("SELECT 1 FROM _skill_runs WHERE turn=? AND ok", turn))
        expected = [str(v) for v in family.spec["trap_answer" if trap else "answer"](self.claims, *family.args(number))]
        correct = values(reply["answer"]) == expected
        if not correct and not coded:
            raise RuntimeError(f"{family.name} round {number}: fresh code gave {reply['answer']!r}, expected {expected}")
        self.tasks.append(dict(family=family.name, round=number, trap=trap, calls=calls, luna=luna, coded=coded, correct=correct))
        if not trap and not coded and "auto" not in family.spec:
            result = self.query("SELECT max(id) FROM _log WHERE turn=? AND kind='result'", turn)[0][0]
            case = [result, family.inputs[number - 1]]
            if family.proposal is None:
                family.cases = (family.cases + [case])[-2:]
            elif pending is not None and family.held is None:
                family.held = case

    def count(self, family, copy):
        log = self.folder / f"{family.name}.%p.count"
        prefix = ["valgrind", "--tool=cachegrind", "--cache-sim=no", "--cachegrind-out-file=/dev/null",
                  "--trace-children=yes", f"--log-file={log}"]
        with serve() as provider:
            reply, _ = self.ask(family, DRIFT, provider, copy, prefix)
        db = connect(copy)
        coded = reply["usage"]["calls"] == 0 or db.execute(
            "SELECT 1 FROM _skill_runs WHERE turn=? AND ok", [reply["turn"]]).fetchone()
        db.close()
        if not coded:
            return None
        found = [re.search(r"I\s+refs:\s+([\d,]+)", p.read_text()) for p in self.folder.glob(f"{family.name}.*.count")]
        if not found or not all(found):
            raise RuntimeError(f"no instruction count for {family.name}")
        return sum(int(m[1].replace(",", "")) for m in found)

    def energy(self, jobs):
        ready = [f for f in self.families if f.language == "reads" and self.known(f)]
        copies = []
        for family in ready:
            copy = self.folder / f"{family.name}.db"
            with sqlite3.connect(self.path) as source, sqlite3.connect(copy) as target:
                source.backup(target)
            copies.append(copy)
        missed = self.missed
        with ThreadPoolExecutor(jobs) as pool:
            counts = list(pool.map(self.count, ready, copies))
        self.missed = missed
        return {f.name: n for f, n in zip(ready, counts) if n is not None}

    def prepare(self, provider):
        self.walnut(["sql", "select 1"], self.path, provider)
        for key in ("route", "luna_review"):
            self.walnut(["config", key, "0"], self.path, provider)
        try:
            self.walnut(["config", "direct", "2"], self.path, provider)
        except RuntimeError as error:
            if "unknown setting direct" not in str(error):
                raise
        self.change("CREATE TABLE customers(id INTEGER PRIMARY KEY, tier INTEGER);"
                    "CREATE TABLE claims(id INTEGER PRIMARY KEY, customer INTEGER, region TEXT, day INTEGER, cents INTEGER);")
        self.change("INSERT INTO customers VALUES(?,?)", [(i, i % 4 + 1) for i in range(1, 21)])
        self.grow(400)

    def run(self, jobs):
        with serve() as provider:
            self.prepare(provider)
            counts = {}
            for number in range(1, ROUNDS + 1):
                for family in self.families:
                    self.step(family, number, provider)
                if number in GROWTH:
                    self.grow(40)
                if number == DRIFT:
                    counts = self.energy(jobs) if jobs else {}
                    self.change("ALTER TABLE claims ADD COLUMN note TEXT;")
        return self.report(counts)

    def report(self, counts):
        plain = [t for t in self.tasks if not t["trap"]]
        repeats = [t for t in plain if t["round"] > 1]
        learn = {}
        for family in FAMILIES:
            runs = [t["coded"] for t in plain if t["family"] == family]
            learn[family] = runs.index(True) if True in runs else None
        middle_learn = median(inf if n is None else n for n in learn.values())
        share = lambda test: round(100 * sum(map(test, repeats)) / len(repeats), 1)
        return dict(
            avoided=share(lambda t: t["calls"] == 0 and t["correct"]),
            direct=share(lambda t: t["calls"] == t["luna"] and t["correct"]),
            coded=share(lambda t: t["coded"] and t["correct"]),
            wrong=sum(t["coded"] and not t["correct"] for t in self.tasks),
            learn=None if middle_learn == inf else middle_learn,
            learn_by_family=learn,
            instructions=round(median(counts.values())) if counts else None,
            instructions_by_family=counts,
            calls_per_repeat=round(sum(t["calls"] for t in repeats) / len(repeats), 2),
            luna_per_repeat=round(sum(t["luna"] for t in repeats) / len(repeats), 2),
            direct_traps=sum(t["trap"] and t["calls"] == t["luna"] for t in self.tasks),
            luna_on_traps=sum(t["trap"] and t["luna"] > 0 for t in self.tasks),
            missed_discovery=self.missed,
            tasks=len(self.tasks),
            repeats=len(repeats),
            suite_sha256=sha256(Path(__file__).read_bytes()).hexdigest(),
        )


def compare(now, old):
    problems = []
    if now["wrong"]:
        problems.append(f"{now['wrong']} reused answers are wrong")
    if not old:
        return problems, None
    if now["suite_sha256"] != old["suite_sha256"]:
        problems.append("the suite changed after the baseline, run --update on the base commit")
    for key in ("avoided", "direct", "coded"):
        if now[key] < old[key]:
            problems.append(f"{key} fell from {old[key]}% to {now[key]}%")
    if (now["learn"] or inf) > (old["learn"] or inf):
        problems.append(f"learn rose from {old['learn']} to {now['learn']}")
    shared = sorted(set(now["instructions_by_family"]) & set(old["instructions_by_family"]))
    if not shared:
        return problems, None
    ratio = median(now["instructions_by_family"][k] / old["instructions_by_family"][k] for k in shared)
    if ratio > LIMIT:
        problems.append(f"instructions rose by {100 * (ratio - 1):.1f}%")
    return problems, ratio


def line(now, old, ratio):
    delta = lambda key: f" ({now[key] - old[key]:+g})" if old and None not in (now[key], old[key]) else ""
    count = now["instructions"]
    return "   ".join([
        f"avoided {now['avoided']}%{delta('avoided')}",
        f"direct {now['direct']}%{delta('direct')}",
        f"coded {now['coded']}%{delta('coded')}",
        f"wrong {now['wrong']}",
        f"learn {'never' if now['learn'] is None else format(now['learn'], 'g')}{delta('learn')}",
        "instructions " + ("skipped" if count is None else f"{count / 1e6:.1f}M")
        + ("" if ratio is None else f" ({100 * (ratio - 1):+.1f}%)"),
    ])


def main():
    parser = argparse.ArgumentParser(description="Track how well Walnut turns repeated inference into computation.")
    parser.add_argument("--bin", default="target/ci/walnut")
    parser.add_argument("--jobs", type=int, default=4, help="parallel instruction counts, 0 to skip them")
    parser.add_argument("--update", action="store_true", help="write benchmark/premise.json")
    parser.add_argument("--json", action="store_true", help="print the full report")
    args = parser.parse_args()
    if not RUNTIME:
        parser.error("install the CPython runtime first")
    binary = str(Path(args.bin).resolve(strict=True))
    start = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="walnut-premise-") as folder:
        now = Bench(binary, folder).run(args.jobs)
    old = json.loads(BASELINE.read_text()) if BASELINE.exists() and not args.update else None
    problems, ratio = compare(now, old)
    if args.json:
        print(json.dumps(now, indent=2))
    print(line(now, old, ratio))
    print(f"{now['tasks']} tasks in {time.monotonic() - start:.0f} s")
    for problem in problems:
        print("FAIL " + problem)
    if args.update and not problems:
        BASELINE.write_text(json.dumps(now, indent=2) + "\n")
    return int(bool(problems))


if __name__ == "__main__":
    raise SystemExit(main())
