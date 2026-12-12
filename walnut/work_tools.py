import http.client
import json
import time

from .schedule import parse_due
from .sources import fetch

STR = {"type": "string"}


def tool(tool_name, description, **properties):
    return {"type": "function", "name": tool_name, "description": description, "strict": True,
            "parameters": {"type": "object", "properties": properties, "required": list(properties),
                           "additionalProperties": False}}


TOOLS = [
    tool("exec", "Execute an atomic SQLite batch (last result only) or a Lua 5.4 program. Lua returns a value or one workspace request. For language skill, code is the name of a saved skill with section sql or lua.",
         language={"type": "string", "enum": ["sql", "lua", "skill"]}, code=STR),
]


def prepare(name, args, search):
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
            return content[offset:offset + 6000]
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
