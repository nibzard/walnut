import json


class Fake:
    def __init__(self, script, guard=0.9, worth=0.0, effort="low"):
        self.script = script
        self.guard, self.worth, self.effort = guard, worth, effort
        self.calls = []
        self.seen = 0

    def respond(self, model, instructions, input, tools, effort, cache_key, tool_choice="auto"):
        self.calls.append(("respond", effort))
        if tool_choice == "none":
            return {"output": [msg("summary of everything")], "usage": {"input_tokens": 10, "output_tokens": 5}}
        done = max(self.seen, sum(1 for i in input if i.get("type") == "function_call_output"))
        if done < len(self.script):
            self.seen = done + 1
            q = self.script[done]
            return {
                "output": [
                    {
                        "type": "function_call",
                        "call_id": f"call_{done}",
                        "name": "sql",
                        "arguments": json.dumps({"query": q}),
                    }
                ],
                "usage": {"input_tokens": 100, "output_tokens": 10},
            }
        last = next((i["output"] for i in reversed(input) if i.get("type") == "function_call_output"), "")
        return {"output": [msg(f"done: {last}")], "usage": {"input_tokens": 100, "output_tokens": 10}}

    def decide(self, model, input, questions):
        q = questions[0]
        self.calls.append(("decide", q["name"]))
        a = {
            "allowed": {"probability": self.guard},
            "worth": {"probability": self.worth},
            "effort": {"choice": self.effort, "confidence": 0.9},
        }.get(q["name"], {"probability": 0.5})
        return {q["name"]: {"name": q["name"], **a}}, {"input_tokens": 50}


def msg(text):
    return {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}
