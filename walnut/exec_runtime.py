import json
import subprocess
import sys

from lupa.lua54 import LuaRuntime, lua_type


def value(item, budget, depth=0):
    budget[0] -= len(item) + 1 if isinstance(item, str) else 1
    if budget[0] < 0:
        raise ValueError("Lua result exceeds its output limit")
    if item is None or isinstance(item, (bool, int, float, str)):
        return item
    if lua_type(item) != "table" or depth == 12 or len(item) > 4000:
        raise ValueError("return a bounded Lua value or table")
    entries = {}
    for key, child in item.items():
        if not isinstance(key, (int, str)) or len(entries) >= 4000:
            raise ValueError("use string keys or sequential integer keys")
        if isinstance(key, str):
            budget[0] -= len(key)
        entries[key] = value(child, budget, depth + 1)
    if set(entries) == set(range(1, len(entries) + 1)) and entries:
        return [entries[index] for index in range(1, len(entries) + 1)]
    if not all(isinstance(key, str) for key in entries):
        raise ValueError("use string keys or sequential integer keys")
    return entries


def evaluate(code):
    lua = LuaRuntime(register_eval=False, register_builtins=False, max_memory=8_000_000)
    execute = lua.eval("""
        function(code)
            local env = {
                assert=assert, error=error, ipairs=ipairs, next=next, pairs=pairs, select=select,
                tonumber=tonumber, tostring=tostring, type=type, math=math, string=string,
                table=table, utf8=utf8,
                request=function(operation, arguments)
                    return {operation=operation, arguments=arguments}
                end
            }
            local chunk = assert(load(code, "walnut", "t", env))
            return chunk()
        end
    """)
    return value(execute(code), [128_000])


def run_lua(code):
    if not isinstance(code, str) or len(code) > 32_000:
        raise ValueError("Lua code must be at most 32000 characters")
    try:
        process = subprocess.run([sys.executable, "-m", "walnut.exec_runtime"], input=code,
                                 text=True, capture_output=True, timeout=4, env={})
    except subprocess.TimeoutExpired as error:
        raise ValueError("Lua execution exceeded 4 seconds") from error
    if process.returncode:
        raise ValueError(process.stderr.strip()[:500] or "Lua execution failed")
    return json.loads(process.stdout)


if __name__ == "__main__":
    try:
        output = json.dumps(evaluate(sys.stdin.read()), ensure_ascii=True, allow_nan=False)
        if len(output) > 256_000:
            raise ValueError("Lua result exceeds 256000 characters")
        print(output)
    except Exception as error:
        sys.exit(str(error))
