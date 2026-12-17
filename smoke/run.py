import argparse
import difflib
import hashlib
import json
import os
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
from fake_provider import serve

DEFAULT_CONFIG = {"route": "0", "luna_review": "0"}


def runtime():
    valid = lambda folder: (folder / "python.wasm").is_file() and (folder / "lib").is_dir()
    candidates = [Path.home() / ".cache" / "walnut" / "cpython-wasi"]
    if os.environ.get("WALNUT_CPYTHON_WASM"):
        candidates.insert(0, Path(os.environ["WALNUT_CPYTHON_WASM"]))
    for path in candidates:
        folder = path.parent if path.is_file() else path
        if valid(folder):
            return folder
    return None


RUNTIME = runtime()


def connect(path):
    con = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    con.create_function("walnut_sha256", 1, lambda v: None if v is None else hashlib.sha256(
        v if isinstance(v, bytes) else str(v).encode()).hexdigest(), deterministic=True)
    return con


def rows(path, sql, requests):
    con = connect(path)
    try:
        con.create_function("walnut_requests", 0, lambda: json.dumps(requests))
        out = []
        for statement in filter(str.strip, sql.split(";\n")):
            for row in con.execute(statement):
                out.append("\t".join("NULL" if v is None else str(v) for v in row))
        return "\n".join(out) + "\n"
    finally:
        con.close()


def layout(path, skip=()):
    con = connect(path)
    try:
        out = [f"user_version {con.execute('PRAGMA user_version').fetchone()[0]}"]
        for kind, name in con.execute("SELECT type, name FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name"):
            if name in skip:
                continue
            out.append(f"{kind} {name}")
            if kind in ("table", "view"):
                for col in con.execute("SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_xinfo(?) ORDER BY name", [name]):
                    out.append(f"  {name}.{col[0]} {col[1]} notnull={col[2]} default={col[3]} pk={col[4]}")
        return "\n".join(out) + "\n"
    finally:
        con.close()


def fresh_layout(binary, tmp):
    db = Path(tmp) / "fresh.db"
    subprocess.run([binary, "sql", "select 1"], env=dict(os.environ, WALNUT_DB=str(db), HOME=tmp), cwd=tmp,
                   check=True, capture_output=True, timeout=120)
    return layout(db)


def fill(value, binary):
    if isinstance(value, str):
        return value.replace("$BINARY", binary)
    if isinstance(value, list):
        return [fill(item, binary) for item in value]
    if isinstance(value, dict):
        return {key: fill(item, binary) for key, item in value.items()}
    return value


def run_case(binary, case_dir, out_dir):
    case = json.loads((case_dir / "case.json").read_text())
    if case.get("python") and not RUNTIME:
        return None
    replies = fill(case.get("replies", []), binary)
    with tempfile.TemporaryDirectory(prefix=f"walnut-smoke-{case_dir.name}-") as tmp:
        work = Path(tmp) / "work"
        if (case_dir / "files").is_dir():
            shutil.copytree(case_dir / "files", work)
        else:
            work.mkdir()
        db = Path(tmp) / "workspace.db"
        if case.get("workspace"):
            shutil.copyfile(ROOT / "fixtures" / case["workspace"], db)
        log = []
        with serve(replies, case.get("final", "done")) as provider:
            selected = ["--db", str(db)] if case.get("db_flag") else []
            env = dict(os.environ, HOME=tmp, WALNUT_NO_STATUS="1", **provider.env)
            env.pop("WALNUT_DB", None)
            if not case.get("db_flag"):
                env["WALNUT_DB"] = str(db)
            if case.get("python"):
                env["WALNUT_CPYTHON_WASM"] = str(RUNTIME)

            def walnut(*args, status=0, interrupt=False, reply=None, error=None):
                command = [binary, *selected, *args]
                limit = case.get("timeout", 120)
                if interrupt:
                    proc = subprocess.Popen(command, env=env, cwd=work, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                            stderr=subprocess.PIPE, text=True)
                    if not provider.paused.wait(limit):
                        proc.kill()
                        raise RuntimeError(f"walnut {' '.join(args)} did not wait for the model")
                    proc.send_signal(signal.SIGINT)
                    stdout, stderr = proc.communicate(timeout=limit)
                    provider.release.set()
                    done = subprocess.CompletedProcess(command, proc.returncode, stdout, stderr)
                else:
                    done = subprocess.run(command, env=env, cwd=work, capture_output=True, text=True, timeout=limit)
                log.append(dict(args=list(args), status=done.returncode, stdout=done.stdout, stderr=done.stderr))
                if status is not None and done.returncode != status:
                    raise RuntimeError(f"walnut {' '.join(args)} exited {done.returncode}\n{done.stdout}{done.stderr}")
                if reply is not None and done.stdout.strip().splitlines()[-1:] != [reply]:
                    raise RuntimeError(f"walnut {' '.join(args)} printed {done.stdout.strip()[-300:]!r}")
                if error is not None and done.stderr.strip().splitlines()[-1:] != [error]:
                    raise RuntimeError(f"walnut {' '.join(args)} printed {done.stderr.strip()[-300:]!r} on stderr")
                return done

            walnut("sql", "select 1")
            for key, value in {**DEFAULT_CONFIG, **case.get("config", {})}.items():
                walnut("config", key, str(value))
            if case.get("setup"):
                con = sqlite3.connect(db)
                con.executescript(case["setup"])
                con.commit()
                con.close()
            for turn in case.get("turns", [case] if "prompt" in case else []):
                same = ["--session", turn["session"]] if turn.get("session") else []
                resume = ["--resume"] if turn.get("resume") else []
                walnut(*turn.get("flags", []), "run", *same, *resume, *([turn["prompt"]] if "prompt" in turn else []),
                       status=turn.get("status", 0), interrupt=turn.get("interrupt", False), reply=turn.get("reply"))
            for command in case.get("commands", []):
                result = walnut(*command["args"], status=command.get("status", 0), reply=command.get("reply"), error=command.get("error"))
                if any(text not in result.stdout for text in command.get("contains", [])) or any(
                        text in result.stdout for text in command.get("excludes", [])):
                    raise RuntimeError(f"unexpected output for {command['args']}")
            if "files" in case:
                base = Path(db).parent
                left = sorted(str(path.relative_to(base)) for path in base.rglob("*")
                              if path.is_file() and not path.name.startswith(Path(db).name))
                if left != case["files"]:
                    raise RuntimeError(f"files beside the workspace differ from {case['files']}: {left}")
            actual = rows(db, (case_dir / "expect.sql").read_text(), provider.requests)
            if case.get("same_layout_as_new"):
                upgraded, new = layout(db, case.get("extra_tables", [])), fresh_layout(binary, tmp)
                if upgraded != new:
                    diff = "".join(difflib.unified_diff(new.splitlines(True), upgraded.splitlines(True), "new", "upgraded"))
                    raise RuntimeError(f"upgraded layout differs from a new workspace\n{diff}")
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / "requests.json").write_text(json.dumps(provider.requests, indent=1))
        (out_dir / "commands.json").write_text(json.dumps(log, indent=1))
        (out_dir / "actual.txt").write_text(actual)
        return actual


def main():
    parser = argparse.ArgumentParser(description="Run scripted Walnut turns and compare journal rows.")
    parser.add_argument("cases", nargs="*", help="case names under smoke/cases (default: all)")
    parser.add_argument("--bin", default="target/release/walnut")
    parser.add_argument("--update", action="store_true", help="write the actual rows to expect.txt")
    args = parser.parse_args()
    binary = str(Path(args.bin).resolve(strict=True))
    names = args.cases or sorted(p.name for p in (ROOT / "cases").iterdir() if (p / "case.json").exists())
    failed, skipped = [], []
    for name in names:
        case_dir = ROOT / "cases" / name
        out_dir = ROOT / ".out" / name
        try:
            actual = run_case(binary, case_dir, out_dir)
        except Exception as error:
            print(f"FAIL {name}: {error}")
            failed.append(name)
            continue
        if actual is None:
            print(f"skip {name}")
            skipped.append(name)
            continue
        expect_path = case_dir / "expect.txt"
        if args.update:
            expect_path.write_text(actual)
            print(f"WROTE {name}")
            continue
        expected = expect_path.read_text() if expect_path.exists() else ""
        if actual == expected:
            print(f"ok   {name}")
        else:
            print(f"FAIL {name}: journal rows differ (evidence in {out_dir.relative_to(ROOT.parent)})")
            sys.stdout.writelines(difflib.unified_diff(expected.splitlines(True), actual.splitlines(True),
                                                       "expect.txt", "actual"))
            failed.append(name)
    print(f"{len(names) - len(failed) - len(skipped)}/{len(names)} cases passed"
          + (f", {len(skipped)} skipped" if skipped else ""))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
