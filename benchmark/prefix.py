import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve

START = "You are Walnut"
SUMMARY = "(From the harness.)"
ACTIONS = [
    dict(language="reads", code="select printf('%06000d',1)"),
    dict(language="python", code="""request("send", {"recipient":"agent-main","body":"prefix-mail"})"""),
    dict(language="python", code="request('search_local', {'path': 'sql', 'query': 'history'})"),
    dict(language="reads", code="select skill, section from skills order by skill limit 3"),
    dict(language="sql", code="select count(*) from skills"),
]


def script(step):
    def hook(request):
        if request.get("tool_choice") == "none":
            return dict(text="Summary of the completed steps.")
        if step[0] < len(ACTIONS):
            step[0] += 1
            return dict(exec=ACTIONS[step[0] - 1], id=f"step{step[0]}")
        return None
    return hook


def regular(requests):
    return [body for body in requests if body.get("tool_choice") != "none"]


def compactions(requests):
    return [body for body in requests if body.get("tool_choice") == "none"]


def size(items):
    return len(json.dumps(items, ensure_ascii=False))


def difference(previous, body, kept):
    for index, item in enumerate(previous["input"][:kept]):
        if index >= len(body["input"]) or item != body["input"][index]:
            return f"first difference at input[{index}] ({item.get('role', item.get('type'))})"
    return f"{size(body['input'][:kept])} of {size(previous['input'])} characters"


def common(requests):
    results, previous, summarized = [], None, False
    for body in requests:
        if body.get("tool_choice") == "none":
            if previous is not None:
                kept = len(previous["input"]) - 1
                same = body["input"][:kept] == previous["input"][:kept] and len(body["input"]) > kept + 2
                results.append(("compaction keeps the start of the step before it", same, difference(previous, body, kept)))
            summarized = True
            continue
        if previous is not None:
            kept = 2 if summarized else len(previous["input"]) - 1
            same = body["input"][:kept] == previous["input"][:kept] and (summarized or body["input"][kept] != previous["input"][-1])
            label = "step keeps the instructions after a compaction" if summarized else "step keeps the start of the request"
            results.append((label, same, difference(previous, body, kept)))
        previous, summarized = body, False
    return results


def shape(requests):
    results = [("request has no instructions field", all("instructions" not in body for body in requests), "")]
    first = requests[0]
    head = first["input"][0]
    results.append(("first message holds the instructions", head.get("role") == "developer" and head.get("content", "").startswith(START), head.get("content", "")[:40]))
    results.append(("instructions are the same in each request", all(body["input"][0] == head for body in requests), ""))
    results.append(("tools are the same in each request", all(body.get("tools") == first.get("tools") for body in requests), ""))
    results.append(("cache key is the same in each request", all(body.get("prompt_cache_key") == first.get("prompt_cache_key") for body in requests), ""))
    steps = regular(requests)
    clock = all(body["input"][-1].get("role") == "developer" and body["input"][-1].get("content", "").startswith("Local time") for body in steps)
    results.append(("a step ends with the clock", clock, steps[-1]["input"][-1].get("content", "")[:20] if steps else "no step"))
    turn = all(body["input"][1] == steps[0]["input"][1] for body in requests)
    results.append(("time and permissions are the same in each request", turn, ""))
    summaries = compactions(requests)
    if summaries:
        end = all(body["input"][-2].get("role") == "developer" and body["input"][-1].get("role") == "user"
                  and body["input"][-1].get("content", "").startswith(SUMMARY) for body in summaries)
        results.append(("a compaction request ends with the clock and the summary request", end, ""))
    return results


def exercise(binary, env, home, name, compact_at, prompts):
    scope = dict(env, HOME=home, WALNUT_NO_STATUS="1", WALNUT_DB=f"{home}/{name}")
    commands = [["sql", "select 1"], ["config", "route", "0"], ["config", "luna_review", "0"], ["config", "compact_at", str(compact_at)]]
    for words in commands:
        subprocess.run([binary, *words], env=scope, cwd=home, check=True, capture_output=True, timeout=120)
    step, turns = [0], []
    with serve(final="done", hook=script(step)) as server:
        for index, prompt in enumerate(prompts):
            flags = [] if index else ["--allow-local"]
            server.requests = []
            done = subprocess.run([binary, "run", "--session", "main", *flags, prompt], env=dict(scope, **server.env), cwd=Path.cwd(),
                                  capture_output=True, text=True, timeout=200)
            turns.append(([entry["body"] for entry in server.requests], json.loads(done.stdout or "{}")))
    checked = []
    if not compact_at:
        items = [item for body in regular(turns[0][0]) for item in body["input"]]
        checked.append(("long result reaches the model", any(len(item.get("output", "")) >= 6000 for item in items), ""))
        checked.append(("mail reaches the model", any("prefix-mail" in item.get("content", "") for item in items if item.get("role") == "user"), ""))
    for n, (requests, answer) in enumerate(turns):
        steps = len(ACTIONS) + 1 if n == 0 else 1
        summaries = len(ACTIONS) if compact_at and n == 0 else int(bool(compact_at))
        label = "the run completes with the expected requests" if n == 0 else f"turn {n + 1} completes with the expected requests"
        checked.append((label, answer.get("answer") == "done" and len(requests) == steps + summaries,
                        f"{len(regular(requests))} steps and {len(compactions(requests))} compaction requests"))
    return turns, checked


def opening(turns, prompts):
    requests = turns[1][0]
    first, step = requests[0], requests[-1]
    texts = [json.dumps(item, ensure_ascii=False) for item in first["input"]]
    return [
        ("permissions change between turns", turns[0][0][0]["input"][1] != step["input"][1], ""),
        ("turn 2 opens with a compaction request", first.get("tool_choice") == "none" and len(requests) == 2, f"{len(requests)} requests"),
        ("the opening compaction request omits the new prompt", not any(prompts[1] in text for text in texts), ""),
        ("the opening compaction request holds the earlier prompt", any(prompts[0] in text for text in texts), ""),
        ("the opening compaction keeps the instructions and the permissions", first["input"][:2] == step["input"][:2], ""),
    ]


def main():
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    if not {"README.md", "Cargo.toml"} <= {p.name for p in Path.cwd().iterdir()}:
        sys.exit("run from the repository root")
    results = []
    scenarios = (("steps", 0, ["one"]), ("compaction", 100, ["one"]), ("next turn", 100, ["recover_result first request", "second request"]))
    with tempfile.TemporaryDirectory(prefix="wal-prefix-") as home:
        for name, compact_at, prompts in scenarios:
            turns, checked = exercise(binary, os.environ, home, name.replace(" ", "-"), compact_at, prompts)
            results += [(f"{name}: {label}", ok, detail) for label, ok, detail in checked]
            for n, (requests, _) in enumerate(turns):
                if not requests:
                    results.append((f"{name}: turn {n + 1} sends requests to the model", False, "0 requests"))
                    continue
                results += [(f"{name}: {label}", ok, detail) for label, ok, detail in shape(requests) + common(requests)]
            if len(turns) > 1 and turns[1][0]:
                results += [(f"{name}: {label}", ok, detail) for label, ok, detail in opening(turns, prompts)]
    for label, ok, detail in results:
        print(f"{'pass' if ok else 'FAIL'}  {label:74} {detail}")
    passed = sum(ok for _, ok, _ in results)
    print(f"{passed} of {len(results)} checks pass")
    sys.exit(0 if passed == len(results) else 1)


main()
