from concurrent.futures import ThreadPoolExecutor, wait
import json
import time


def question_for(name, args):
    if name == "effort":
        return args["question"]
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
            if not isinstance(question["instructions"], str) or not question["instructions"].strip():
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
                agent.store.usage(agent.session, "luna:" + name, group[0], usage, seconds)
            for index, item in enumerate(pending[group]):
                db.execute("UPDATE _decisions SET answer=? WHERE turn=? AND call_id=? AND item=?", (answer, *key, item))
                agent.store.log(agent.session, turn, "decision",
                                {"call_id": call_id, "item": item, "cached": usage is None or index > 0})

    def ask(model, question, text):
        started = time.monotonic()
        spec = json.loads(question)
        answers, usage = agent.api.decide(model, text, [spec])
        result = answers[spec["name"]]
        fields = ("choice", "confidence") if spec["type"] == "choice" else ("probability",)
        answer = {k: result[k] for k in fields if k != "confidence" or k in result}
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
    workers = min(32, max(1, agent.cfg["luna_workers"]))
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
