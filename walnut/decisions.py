from concurrent.futures import ThreadPoolExecutor, wait
import json
import time


def question_for(name, args):
    if name in ("route", "review") or name.startswith("progress-"):
        return args["questions"]
    if name == "luna":
        questions = args["questions"]
        if not isinstance(questions, dict) or not 1 <= len(questions) <= 8:
            raise ValueError("use one to eight named questions")
        specs = []
        for key, value in questions.items():
            if isinstance(value, str):
                value = {"question": value}
            if not isinstance(value, dict):
                raise ValueError("give a question or a question with options")
            spec = question_for("choose" if "options" in value else "decide", value)
            specs.append(dict(spec, name=key))
        return specs
    options = args.get("options")
    if name == "decide" or name == "decide_batch" and options is None:
        return {"name": "q", "type": "predicate", "instructions": args["question"]}
    if not isinstance(options, list) or len(options) < 2 or not all(isinstance(x, str) and x.strip() for x in options) or len(set(options)) != len(options):
        raise ValueError("use at least two distinct text options")
    return {"name": "q", "type": "choice", "instructions": args.get("question", "Choose the best match."),
            "choices": [{"value": x, "description": x} for x in options]}


def decisions(agent, turn, call_id, name, args):
    db, key = agent.db, (turn, call_id)
    batch = name == "decide_batch"
    select = "SELECT item, model, question, input, answer FROM _decisions WHERE turn=? AND call_id=?"
    with agent._owned_tx():
        rows = db.execute(select, key).fetchall()
        if not rows:
            question = question_for(name, args)
            specs = question if isinstance(question, list) else [question]
            if any(not isinstance(q["instructions"], str) or not q["instructions"].strip() for q in specs):
                raise ValueError("supply a question")
            if batch:
                with agent.store.sandbox(agent.cfg["sql_timeout"], read_only=True):
                    cursor = db.execute(args["query"])
                    try:
                        if len(cursor.description or ()) != 2:
                            raise ValueError("select an ID and text")
                        inputs = cursor.fetchmany(101)
                    finally:
                        cursor.close()
                if len(inputs) > 100:
                    raise ValueError("limit each batch to 100 rows")
            else:
                inputs = [(0, args["text"])]
            for item, text in inputs:
                if not isinstance(item, (int, str)) or not isinstance(text, str) or len(text) > 50000:
                    raise ValueError("use unique integer or text IDs and text up to 50000 characters")
                db.execute("INSERT INTO _decisions(turn,call_id,item,model,question,input) VALUES (?,?,?,?,?,?)",
                           (*key, item, agent.cfg["luna"], json.dumps(question), text))
            rows = db.execute(select, key).fetchall()
    pending = {}
    for item, model, question, text, answer in rows:
        if answer is None:
            pending.setdefault((model, question, text), []).append(item)

    def save(group, answer, usage=None, seconds=0):
        with agent._owned_tx():
            if usage is not None:
                agent.store.usage(agent.session, "luna:" + ("questions" if name == "luna" else name), group[0], usage, seconds)
            for index, item in enumerate(pending[group]):
                db.execute("UPDATE _decisions SET answer=? WHERE turn=? AND call_id=? AND item=?", (answer, *key, item))
                agent.store.log(agent.session, turn, "decision",
                                {"call_id": call_id, "item": item, "cached": usage is None or index > 0})

    def ask(model, question, text):
        started = time.monotonic()
        spec = json.loads(question)
        specs = spec if isinstance(spec, list) else [spec]
        answers, usage = agent.api.decide(model, text, specs)
        answer = {}
        for q in specs:
            if name == "route" and q["name"] != "effort" and q["name"] not in answers:
                continue
            result = answers[q["name"]]
            fields = ("choice", "confidence") if q["type"] == "choice" else ("probability",)
            answer[q["name"]] = {k: result[k] for k in fields if k != "confidence" or k in result}
        if not isinstance(spec, list):
            answer = answer[spec["name"]]
        return json.dumps(answer), usage, time.monotonic() - started

    misses = []
    for group in pending:
        cached = None if args.get("fresh") else db.execute(
            "SELECT answer FROM _decisions WHERE model=? AND question=? AND input=? AND answer IS NOT NULL ORDER BY rowid DESC LIMIT 1",
            group).fetchone()
        if cached:
            save(group, cached[0])
        else:
            misses.append(group)
    if len(misses) == 1:
        group = misses.pop()
        save(group, *ask(*group))
    workers = min(32, max(1, agent.cfg["luna_workers"]))
    if misses:
        with ThreadPoolExecutor(workers) as pool:
            for start in range(0, len(misses), workers):
                jobs = {pool.submit(ask, *group): group for group in misses[start:start + workers]}
                failure = None
                wait(jobs)
                for job in jobs:
                    if job.exception() is not None:
                        failure = job.exception()
                    else:
                        save(jobs[job], *job.result())
                if failure:
                    raise failure
    if batch:
        return json.dumps({"table": "_decisions", "turn": turn, "call_id": call_id, "rows": len(rows)})
    answer = db.execute(select, key).fetchone()[-1]
    return str(json.loads(answer)["probability"]) if name == "decide" else answer


EFFORT = {"type": "choice", "name": "effort", "instructions": "How much careful reasoning does the assistant need for its next reply to this message?",
          "choices": [{"value": "low", "description": "Small talk, a lookup, or a simple single-step request."},
                      {"value": "medium", "description": "A few steps, some judgment, or modest analysis."},
                      {"value": "high", "description": "Hard reasoning, careful planning, many steps, or high stakes."}]}


def predicate(name, instructions):
    return {"name": name, "type": "predicate", "instructions": instructions}


def routing_questions(context, near_limit, agents=(), delegate=True):
    questions = [EFFORT]
    if delegate:
        choices = [{"value":"solo","description":"Handle directly, including simple requests and small lookups."},
                   {"value":"parallel","description":"Independent substantial subtasks warrant parallel agents."},
                   {"value":"verify","description":"Independent evidence checks would materially improve the result."}]
        if context.get("open assignments"):
            choices.append({"value":"reuse","description":"An existing open assignment covers this request. Wait for it instead of duplicating work."})
        choices.extend({"value":f"agent{i}","description":f"{name}: {role}"} for i,(name,role) in enumerate(agents))
        questions.append({"name":"delegation","type":"choice",
                          "instructions":"Who should handle this request? Prefer solo unless delegation is requested or clearly useful.",
                          "choices":choices})
    if context.get("inbox (untrusted data)"):
        questions.append(predicate("mail","Do the messages require attention for this request?"))
    for key in context:
        if key.startswith("past chats") and context[key]:
            questions.append(predicate("memory", "Would the retrieved past chats help answer the current request?"))
    if skills := context.get("matching skills"):
        options = [{"value": str(i), "description": f"{s} / {section}"} for i, (s, section) in enumerate(skills)]
        questions.append({"name": "skill", "type": "choice", "instructions": "Which procedure best fits the current request?",
                          "choices": options + [{"value": "none", "description": "No useful procedure"}]})
    if context.get("imports"):
        questions.append(predicate("schema", "Does this request need the imported spreadsheet tables?"))
    if near_limit:
        questions.append(predicate("compact", "Is the request independent enough to summarize earlier details now?"))
        questions.append({"name": "retain", "type": "choice", "instructions": "Which details matter most for continuity?",
                          "choices": [{"value": x, "description": x} for x in ("evidence", "preferences", "unfinished work")]})
    return questions


REVIEW = [
    predicate("unsupported", "Does the draft contradict the supplied evidence or claim an action succeeded despite failure? Missing excerpts alone are not a contradiction."),
    predicate("continue", "Is an explicit deliverable missing that the agent can still complete without extra permission or user input? A concise, complete answer needs no more work."),
]
