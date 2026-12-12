import http.client
import json
import time

from .schedule import Schedule, parse_due
from .schedule_sqlite import ScheduleStore
from .sources import fetch

STR = {"type": "string"}


def tool(tool_name, description, **properties):
    return {
        "type": "function",
        "name": tool_name,
        "description": description,
        "strict": True,
        "parameters": {
            "type": "object",
            "properties": properties,
            "required": list(properties),
            "additionalProperties": False,
        },
    }


TOOLS = [
    tool(
        "exec",
        "Use reads for semicolon-separated read-only SQL queries (all results), sql for atomic writes (last result), lua for Lua 5.4 or skill for a saved program name. Send independent exec calls together. Lua can ask Luna several decisions in one call: return request('luna',{text='evidence',questions={valid='Is it supported?',next={question='Next step?',options={'finish','continue'}}}}).",
        language={"type": "string", "enum": ["sql", "reads", "lua", "skill"]},
        code=STR,
    ),
]


def prepare(name, args, search, approve=None):
    if name == "schedule":
        if not approve:
            raise PermissionError("schedule work in interactive chat or use walnut schedule")
        when = args.get("when", "now")
        due = int(time.time()) if when == "now" else parse_due(when)
        every = args.get("every")
        if every is not None and type(every) is not int:
            raise ValueError("use whole seconds")
        if not isinstance(args["prompt"], str):
            raise ValueError("use a text prompt")
        schedule = Schedule(due, args["prompt"], every)
        repeat = f"every {every} seconds" if every else "once"
        if not approve(f"Queue {ascii(schedule.prompt)} at {ascii(when)}, {repeat}. Each run uses model tokens."):
            raise PermissionError("schedule declined")
        return schedule
    if name == "search_sources":
        return search(args["query"])
    if name == "fetch_source":
        try:
            return fetch(args["url"])
        except http.client.HTTPException as error:
            raise ValueError(str(error)) from error
    return None


def apply(workspace, name, args, prepared, session, turn):
    match name:
        case "schedule":
            number = ScheduleStore(workspace.store).add(prepared)
            return f"Queued schedule {number}. Run uv run walnut worker or tick. Check /tasks and stop with /cancel {number}."
        case "read_local" | "search_local" | "edit_local" | "command":
            return prepared
        case "search_sources":
            result, usage, model, seconds = prepared
            workspace.store.usage(session, "search", model, usage, seconds)
            return result
        case "fetch_source":
            url, content = prepared
            artifact = workspace.save(url[:200], "txt", content.encode(), session, turn, url)
            return f"Source artifact {artifact}\nURL: {url}\n{content[:6000]}"
        case "list_artifacts":
            return json.dumps(workspace.artifacts(), ensure_ascii=False)
        case "read_artifact":
            content = workspace.read(args["artifact_id"]).decode(errors="replace")
            offset = args["offset"]
            if offset < 0:
                raise ValueError("use a non-negative offset")
            return content[offset : offset + 6000]
        case "save_artifact":
            format_ = args["format"]
            if format_ not in {"md", "txt", "csv", "json", "svg", "html"}:
                raise ValueError("use Markdown, plain text, CSV, JSON, SVG, or HTML")
            content = args["content"]
            if format_ == "json":
                json.loads(content)
            artifact = workspace.save(args["name"], format_, content.encode(), session, turn, inputs=args["inputs"])
            return f"Saved artifact {artifact}"
        case "sleep_until":
            due = parse_due(args["when"])
            if due <= time.time():
                raise ValueError("choose a future wake time")
            workspace.wait(turn, due)
            return f"Paused until {args['when']}"
        case _:
            raise ValueError(f"unknown tool {name}")
