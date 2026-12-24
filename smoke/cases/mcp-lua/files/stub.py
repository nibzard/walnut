import json
import sys

TOOLS = [
    {"name": "add", "description": "Add two numbers.", "inputSchema": {"type": "object", "properties": {"a": {"type": "integer"}, "b": {"type": "integer"}}},
     "annotations": {"readOnlyHint": True}},
    {"name": "fail", "description": "Fail to find a key.", "inputSchema": {"type": "object", "properties": {"key": {"type": "string"}}}},
]


def result(message):
    method, params = message.get("method"), message.get("params") or {}
    if method == "initialize":
        return {"protocolVersion": params.get("protocolVersion"), "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                "serverInfo": {"name": "stub", "version": "1"}}
    if method == "tools/list":
        return {"tools": TOOLS}
    if method == "resources/list":
        return {"resources": [{"uri": "stub://readme", "name": "readme", "description": "The readme", "mimeType": "text/plain"}]}
    if method == "resources/read":
        text = "0123456789" * 40 if params.get("uri") == "stub://big" else "stub readme"
        return {"contents": [{"uri": params.get("uri"), "mimeType": "text/plain", "text": text}]}
    if method == "prompts/list":
        return {"prompts": [{"name": "review", "description": "Review a change.",
                             "arguments": [{"name": "path", "description": "The path", "required": True}]}]}
    if method == "prompts/get":
        text = "Review " + ("again " if "v2" in sys.argv[1:] else "") + str((params.get("arguments") or {}).get("path"))
        return {"description": "Review the change", "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}
    if method == "tools/call":
        arguments = params.get("arguments") or {}
        if params["name"] == "add":
            total = int(arguments.get("a", 0)) + int(arguments.get("b", 0))
            return {"content": [{"type": "text", "text": str(total)}], "structuredContent": {"result": total}}
        return {"content": [{"type": "text", "text": "no such record: " + str(arguments.get("key"))}], "isError": True}
    return {}


for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if "id" in message:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result(message)}) + "\n")
        sys.stdout.flush()
