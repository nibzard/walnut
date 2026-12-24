import argparse
import collections
import json
import os
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.request
from pathlib import Path

API = "https://datasets-server.huggingface.co/rows"
DATASET = "fancyzhx/ag_news"
TOPICS = ["world", "sports", "business", "tech"]
SHAPES = [(1000, 1), (500, 2), (100, 10)]
THREADS = [1, 4, 8, 16, 32]

LUA = r"""local topics = { 'world', 'sports', 'business', 'tech' }
local keywords = {
  world = { president=1, government=1, minister=1, election=1, officials=1, official=1,
    military=1, troops=1, army=1, war=1, peace=1, talks=1, leader=1, leaders=1, country=1,
    countries=1, nation=1, nations=1, policy=1, party=1, police=1, iraq=1, iraqi=1, iran=1,
    iranian=1, israel=1, israeli=1, palestinian=1, palestinians=1, afghanistan=1, china=1,
    chinese=1, russia=1, russian=1, korea=1, korean=1, britain=1, british=1, france=1,
    french=1, germany=1, german=1, japan=1, japanese=1, india=1, pakistan=1, baghdad=1,
    beijing=1, moscow=1, london=1, paris=1, treaty=1, summit=1, crisis=1, bomb=1, bombs=1,
    bombing=1, attack=1, attacks=1, killed=1, kills=1, death=1, deaths=1, dead=1, resign=1,
    resigns=1, vote=1, votes=1, voting=1, campaign=1, senate=1, parliament=1, court=1,
    rights=1, aid=1, nuclear=1, weapons=1, weapon=1, rebels=1, hostage=1, hostages=1,
    secretary=1, blair=1, bush=1, sharon=1, arafat=1, powell=1, annan=1, karami=1 },
  sports = { game=1, games=1, season=1, team=1, teams=1, coach=1, league=1, cup=1, win=1,
    wins=1, won=1, loss=1, match=1, matches=1, race=1, series=1, score=1, scored=1,
    playoffs=1, playoff=1, inning=1, innings=1, olympics=1, olympic=1, tennis=1, soccer=1,
    football=1, basketball=1, baseball=1, hockey=1, golf=1, nfl=1, nba=1, mlb=1, nhl=1,
    pitch=1, pitcher=1, quarter=1, quarterfinal=1, semifinal=1, final=1, finals=1,
    champion=1, championship=1, title=1, yard=1, yards=1, goal=1, goals=1, ball=1,
    strike=1, striker=1, stadium=1, relay=1, derby=1, grand=1, prix=1, roster=1, draft=1,
    wildcard=1, medal=1, medals=1, manager=1, penalty=1, bout=1, laps=1, lap=1 },
  business = { company=1, companies=1, stock=1, stocks=1, market=1, markets=1, oil=1,
    price=1, prices=1, economy=1, economic=1, investors=1, investor=1, profit=1, profits=1,
    sales=1, growth=1, bank=1, banks=1, banking=1, financial=1, finance=1, shares=1,
    share=1, revenue=1, deal=1, deals=1, merger=1, dollar=1, dollars=1, trade=1, trading=1,
    billion=1, million=1, percent=1, business=1, businesses=1, firm=1, firms=1, industry=1,
    retail=1, retailer=1, earnings=1, fed=1, inflation=1, deficit=1, budget=1, tax=1,
    taxes=1, yen=1, euro=1, currency=1, export=1, exports=1, opec=1, energy=1, gas=1,
    purchase=1, acquisition=1, buyout=1, ipo=1, nasdaq=1, dow=1, jobs=1, unemployment=1,
    workers=1, union=1, airline=1, airlines=1, automaker=1, automakers=1, factory=1,
    manufacturing=1, output=1, gdp=1, forecast=1, analysts=1, brokerage=1, bid=1,
    offer=1, fraud=1, trial=1, lawsuit=1, court=1, charges=1, fund=1, funds=1, bonds=1 },
  tech = { technology=1, technologies=1, computer=1, computers=1, computing=1, software=1,
    hardware=1, internet=1, web=1, website=1, online=1, microsoft=1, windows=1, linux=1,
    google=1, yahoo=1, ibm=1, intel=1, apple=1, oracle=1, sun=1, dell=1, hp=1, java=1,
    chip=1, chips=1, digital=1, network=1, networks=1, networking=1, phone=1, phones=1,
    mobile=1, cellular=1, wireless=1, security=1, virus=1, viruses=1, worm=1, spam=1,
    hacker=1, hackers=1, email=1, users=1, user=1, pc=1, pcs=1, device=1, devices=1,
    gadget=1, gadgets=1, dvd=1, cds=1, mp3=1, ipod=1, media=1, player=1, players=1,
    data=1, search=1, engine=1, engines=1, browser=1, server=1, servers=1, storage=1,
    memory=1, processor=1, processors=1, screen=1, robot=1, robots=1, space=1, nasa=1,
    satellite=1, satellites=1, science=1, scientists=1, research=1, researchers=1,
    stem=1, cells=1, cell=1, broadband=1, cable=1, telecom=1, telecoms=1, messaging=1,
    video=1, gaming=1, electronics=1, source=1, code=1, programming=1, spyware=1,
    amazon=1, ebay=1, nokia=1, samsung=1, sony=1 },
}
local stop = { Reuters=1, AP=1, AFP=1, UPDATE=1, CORRECTED=1, PM=1, AM=1, ET=1, UK=1,
  US=1, CNN=1, BBC=1, St=1, Corp=1, Inc=1, Co=1, Ltd=1, Version=1, Hardcover=1,
  Paperback=1, Monday=1, Tuesday=1, Wednesday=1, Thursday=1, Friday=1, Saturday=1,
  Sunday=1, January=1, February=1, March=1, April=1, May=1, June=1, July=1, August=1,
  September=1, October=1, November=1, December=1, The=1, A=1, An=1, And=1, But=1,
  Or=1, Nor=1, Yet=1, So=1, If=1, As=1, At=1, In=1, On=1, Of=1, To=1, By=1, For=1,
  Up=1, Out=1, Over=1, Into=1, Per=1, Its=1, His=1, Her=1, Their=1, Our=1, Your=1,
  President=1, Chairman=1, Secretary=1, Minister=1, Chief=1, Executive=1, Officer=1,
  Director=1, Senator=1, Governor=1, Mr=1, Mrs=1, Ms=1, Dr=1, Prof=1, Oil=1 }
local small = { a=1, an=1, ['and']=1, as=1, at=1, but=1, by=1, ['for']=1,
  ['in']=1, of=1, on=1, ['or']=1, the=1, to=1, s=1 }
local abbrev = { Inc=1, inc=1, Corp=1, corp=1, Co=1, co=1, Ltd=1, ltd=1, Mr=1, Mrs=1,
  Dr=1, dr=1, No=1, vs=1, St=1, Mt=1, U=1, S=1 }
local results = {}
for _, row in ipairs(rows) do
  local text = row.text
  local hits = { 0, 0, 0, 0 }
  local total = 0
  for word in text:lower():gmatch('%a+') do
    for t = 1, 4 do
      if keywords[topics[t]][word] then
        hits[t] = hits[t] + 1
        total = total + 1
      end
    end
  end
  local best, second = 1, 2
  for t = 2, 4 do
    if hits[t] > hits[best] then
      second, best = best, t
    elseif hits[t] > hits[second] then
      second = t
    end
  end
  local reason = nil
  if total == 0 then
    reason = 'no_keyword'
  elseif hits[best] == hits[second] then
    reason = 'tie'
  elseif hits[best] < 3 or hits[second] * 2 >= hits[best] then
    reason = 'borderline'
  end
  local found, order, names, previous, open, title = {}, {}, {}, nil, nil, true
  for lead, word in text:gmatch('([^%a]*)([%a]+)') do
    local tail = lead:match('^%s*(.-)%s*$')
    local acronym = word:match('^[A-Z][A-Z]+$') ~= nil
    local boundary = previous == nil or tail == '-'
      or (#previous > 1 and not abbrev[previous]
        and (tail:match('[.!?][%"%)%]]*$') ~= nil or tail:match('%-%-*$') ~= nil))
    if title and word:match('^[a-z]') and not small[word] then
      title = false
    end
    local take = word:match('^[A-Z]') and #word > 1 and not stop[word]
      and (acronym or word:match('[a-z][A-Z]') ~= nil or (not title and not boundary))
    if not take then
      open = nil
    elseif open and tail == '' then
      order[open] = order[open] .. ' ' .. word
    else
      order[#order + 1] = word
      open = #order
    end
    previous = word
  end
  for _, name in ipairs(order) do
    if not found[name] then
      found[name] = true
      names[#names + 1] = name
    end
  end
  results[#results + 1] = {
    id = row.id,
    label = row.label,
    topic = topics[best],
    scores = { world = hits[1], sports = hits[2], business = hits[3], tech = hits[4] },
    hits = total,
    confidence = math.floor(hits[best] / math.max(total, 1) * 1000 + 0.5) / 1000,
    entities = names,
    escalate = reason ~= nil,
    reason = reason,
  }
end
"""


def fetch(cache):
    rows = []
    for offset in range(0, 1000, 100):
        page = cache / f"rows-{offset:04d}.json"
        if not page.exists():
            query = urllib.parse.urlencode(
                {
                    "dataset": DATASET,
                    "config": "default",
                    "split": "train",
                    "offset": offset,
                    "length": 100,
                }
            )
            request = urllib.request.Request(
                f"{API}?{query}",
                headers={"User-Agent": "walnut-swarm-hf-benchmark"},
            )
            with urllib.request.urlopen(request, timeout=60) as response:
                data = response.read()
            json.loads(data)
            page.write_bytes(data)
        rows += [item["row"] for item in json.loads(page.read_bytes())["rows"]]
    return rows


def walnut(binary, env, *args):
    result = subprocess.run(
        [binary, *args],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        sys.exit(f"walnut {args} failed:\n{result.stderr}")
    return result.stdout


def bench(binary, env, spec_path):
    lines = walnut(
        binary, env, "--benchmark", "swarm-bench", str(spec_path)
    ).splitlines()
    return [json.loads(line) for line in lines]


def median(runs, key):
    return statistics.median(run[key] for run in runs)


def label(result):
    return TOPICS[result["label"]]


def filter_report(db_path):
    db = sqlite3.connect(db_path)
    rows = [
        (json.loads(result), text)
        for result, text in db.execute(
            "SELECT r.result, a.text FROM ag_news_results r"
            " JOIN ag_news a ON a.id = json_extract(r.result, '$.id')"
            " ORDER BY r.actor, r.seq"
        )
    ]
    results = [result for result, _ in rows]
    kept = [r for r in results if not r["escalate"]]
    escalated = [r for r in results if r["escalate"]]
    correct = lambda group: sum(r["topic"] == label(r) for r in group)
    reasons = collections.Counter(r["reason"] for r in escalated)
    entities = sum(len(r["entities"]) for r in results)
    top = collections.Counter(e for r in results for e in r["entities"]).most_common(12)
    wrong = collections.Counter(
        (label(r), r["topic"]) for r in kept if r["topic"] != label(r)
    ).most_common(5)
    print(f"\nLua filter on {len(results)} rows")
    print(f"  kept by Lua: {len(kept)} ({len(kept) / len(results):.1%})"
          f", escalated to the LLM: {len(escalated)} ({len(escalated) / len(results):.1%})")
    print("  escalation reasons: " + ", ".join(f"{k} {v}" for k, v in reasons.most_common()))
    print(f"  Lua topic accuracy: kept rows {correct(kept)}/{len(kept)}"
          f" ({correct(kept) / max(len(kept), 1):.1%}), escalated rows"
          f" {correct(escalated)}/{len(escalated)}"
          f" ({correct(escalated) / max(len(escalated), 1):.1%}), all rows"
          f" {correct(results)}/{len(results)} ({correct(results) / len(results):.1%})")
    print(f"  entities: {entities} in {len(results)} rows"
          f" ({entities / len(results):.2f} per row); most frequent: "
          + ", ".join(f"{e} {n}" for e, n in top))
    print("  most frequent Lua errors on kept rows (gold, Lua topic): "
          + ", ".join(f"{g}->{t} {n}" for (g, t), n in wrong))
    print("  escalated samples:")
    for result, text in [(r, t) for r, t in rows if r["escalate"]][:5]:
        scores = " ".join(f"{t}={result['scores'][t]}" for t in TOPICS)
        print(f"    id {result['id']} gold={label(result)} reason={result['reason']}"
              f" confidence={result['confidence']} {scores} entities={result['entities']}")
        print(f"      {text[:110]!r}")
    print("  kept samples:")
    for result, text in [(r, t) for r, t in rows if not r["escalate"]][:3]:
        print(f"    id {result['id']} gold={label(result)} topic={result['topic']}"
              f" confidence={result['confidence']} entities={result['entities']}")
        print(f"      {text[:110]!r}")
    return {
        "rows": len(results),
        "kept": len(kept),
        "escalated": len(escalated),
        "reasons": dict(reasons),
        "accuracy_kept": correct(kept) / max(len(kept), 1),
        "accuracy_escalated": correct(escalated) / max(len(escalated), 1),
        "accuracy_all": correct(results) / len(results),
        "entities_per_row": entities / len(results),
        "top_entities": top,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default="target/ci/walnut")
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--threads", type=int, nargs="+", default=THREADS)
    parser.add_argument("--tuned", action="store_true",
                        help="turn SQLite memory statistics off and use the Walnut busy backoff")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    extra = {"backoff": "walnut", "memory_stats": False} if args.tuned else {}

    cache = args.cache or Path(tempfile.mkdtemp(prefix="walnut-swarm-hf-"))
    cache.mkdir(parents=True, exist_ok=True)
    rows = fetch(cache)
    print(f"{DATASET}: {len(rows)} rows from {API}, cached in {cache}")
    lengths = [len(row["text"]) for row in rows]
    print(f"  text length: mean {statistics.mean(lengths):.0f} chars,"
          f" median {statistics.median(lengths):.0f}, max {max(lengths)};"
          f" labels " + ", ".join(f"{TOPICS[i]} {n}" for i, n in sorted(collections.Counter(r["label"] for r in rows).items())))

    with tempfile.TemporaryDirectory(prefix="walnut-swarm-hf-run-") as tmp:
        work = Path(tmp)
        template = work / "template.db"
        env = dict(os.environ, WALNUT_DB=str(template))
        walnut(args.bin, env, "sql", "select 1")
        db = sqlite3.connect(template)
        db.execute("CREATE TABLE ag_news(id INTEGER PRIMARY KEY, text TEXT NOT NULL, label INTEGER NOT NULL)")
        db.executemany("INSERT INTO ag_news VALUES (?,?,?)", [
            (i + 1, row["text"], row["label"]) for i, row in enumerate(rows)
        ])
        db.commit()
        db.close()
        print(f"  workspace {template.stat().st_size} bytes")

        configs = [
            (mode, actors, per_actor, threads)
            for mode in ("shared_wal_rw", "shared_wal_ro_batch")
            for actors, per_actor in SHAPES
            for threads in args.threads
        ] + [("isolated_copy", 50, 20, 8)]
        print(f"\n{'mode':<20}{'actors':>7}{'rows':>5}{'threads':>9}{'wall_ms':>10}{'actors/s':>10}"
              f"{'p50_us':>9}{'p99_us':>10}{'exec_p50':>10}{'commit_ms':>11}{'busy':>8}{'peak_MB':>9}")
        summary = []
        last = {}
        for mode, actors, per_actor, threads in configs:
            db_path = work / f"{mode}-{actors}x{per_actor}-t{threads}.db"
            shutil.copyfile(template, db_path)
            spec_path = work / f"{mode}-{actors}x{per_actor}-t{threads}.json"
            spec_path.write_text(json.dumps({
                "mode": mode,
                "actors": [actors],
                "threads": [threads],
                "repeat": args.repeat,
                "rows_per_actor": per_actor,
                "table": "ag_news",
                "slice": "SELECT id, text, label FROM ag_news ORDER BY id LIMIT ?1 OFFSET ?2",
                "results": "ag_news_results",
                "lua": LUA,
                **extra,
            }))
            runs = bench(args.bin, dict(os.environ, WALNUT_DB=str(db_path)), spec_path)
            for run in runs:
                if run["errors"] or run["result_rows"] != len(rows):
                    sys.exit(f"{spec_path.stem}: errors {run['errors']} rows {run['result_rows']} {run['error_samples']}")
            m = {key: median(runs, key) for key in (
                "wall_ms", "actors_per_sec", "p50_us", "p99_us", "exec_p50_us", "commit_ms",
                "busy_retries", "busy_timeouts", "busy_wait_ms", "peak_rss_bytes",
                "write_bytes", "setup_p50_us", "merge_p50_us")}
            m.update(mode=mode, actors=actors, rows_per_actor=per_actor, threads=threads,
                     tuned=args.tuned, runs=runs)
            summary.append(m)
            print(f"{mode:<20}{actors:>7}{per_actor:>5}{threads:>9}{m['wall_ms']:>10.1f}{m['actors_per_sec']:>10.0f}"
                  f"{m['p50_us']:>9.0f}{m['p99_us']:>10.0f}{m['exec_p50_us']:>10.0f}{m['commit_ms']:>11.2f}"
                  f"{int(m['busy_retries']):>8}{m['peak_rss_bytes'] / 2**20:>9.1f}")
            last[(mode, actors, per_actor, threads)] = (db_path, m)

        reports = {}
        for mode in ("shared_wal_rw", "shared_wal_ro_batch"):
            db_path, _ = last[(mode, 1000, 1, args.threads[-1])]
            reports[mode] = filter_report(db_path)
            shutil.copyfile(db_path, work / f"results-{mode}.db")

        def results_of(path):
            db = sqlite3.connect(path)
            return sorted(result for (result,) in db.execute("SELECT result FROM ag_news_results"))

        same = results_of(work / "results-shared_wal_rw.db") == results_of(work / "results-shared_wal_ro_batch.db")
        print(f"\nMode A and Mode B return identical results: {same}")
        if args.out:
            args.out.write_text(json.dumps({
                "dataset": f"{API}?dataset={DATASET}&config=default&split=train",
                "rows": len(rows),
                "tuned": args.tuned,
                "same_results": same,
                "configs": summary,
                "filter": reports,
            }, indent=1))
            print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
