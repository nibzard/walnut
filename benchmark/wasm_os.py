import argparse
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve



def run_cmd(binary, env, *args):
    t0 = time.perf_counter()
    res = subprocess.run(
        [binary, *args], env=env, text=True, capture_output=True, timeout=60
    )
    dt = time.perf_counter() - t0
    if res.returncode != 0:
        raise RuntimeError(f"command {args} failed: {res.stdout}\n{res.stderr}")
    return dt, res.stdout


def bench_udf_and_vtab(binary, root):
    db_path = Path(root) / "udf.db"
    env = dict(os.environ, WALNUT_DB=str(db_path))
    wat_sum = """(module
      (func (export "sq") (param i64) (result i64)
        local.get 0 local.get 0 i64.mul))"""
    t_wat, _ = run_cmd(
        binary,
        env,
        "sql",
        f"SELECT wasm_eval(wasm_wat('{wat_sum}'), 'sq', '42')",
    )
    wat_arr = """(module
      (memory (export "memory") 2)
      (global $hp (mut i32) (i32.const 32768))
      (func (export "alloc") (param i32) (result i32)
        (local $p i32) global.get $hp local.set $p global.get $hp local.get 0 i32.add global.set $hp local.get $p)
      (func (export "range_1k") (param i32 i32) (result i64)
        (local $p i32) (local $i i32) (local $n i32)
        (local.set $p (i32.const 1024))
        (i32.store8 (local.get $p) (i32.const 91))
        (local.set $p (i32.add (local.get $p) (i32.const 1)))
        (loop $l
          (if (i32.gt_s (local.get $i) (i32.const 0)) (then
            (i32.store8 (local.get $p) (i32.const 44))
            (local.set $p (i32.add (local.get $p) (i32.const 1)))))
          (i32.store8 (local.get $p) (i32.const 49))
          (local.set $p (i32.add (local.get $p) (i32.const 1)))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br_if $l (i32.lt_s (local.get $i) (i32.const 1000))))
        (i32.store8 (local.get $p) (i32.const 93))
        (local.set $p (i32.add (local.get $p) (i32.const 1)))
        (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.extend_i32_u (i32.sub (local.get $p) (i32.const 1024))))))"""
    t_vtab, out_vtab = run_cmd(
        binary,
        env,
        "sql",
        f"SELECT count(*), sum(CAST(value AS INTEGER)) FROM wasm_vtab(wasm_wat('{wat_arr}'), 'range_1k', 'null')",
    )
    return dict(
        udf_cli_seconds=round(t_wat, 4),
        vtab_1k_cli_seconds=round(t_vtab, 4),
        vtab_1k_output=out_vtab.strip().splitlines()[-1].strip(),
    )


def bench_effects_and_branch(binary, root):
    db_path = Path(root) / "branch.db"
    env = dict(os.environ, WALNUT_DB=str(db_path))
    s1 = json.dumps(
        dict(kind="sql_exec", query="CREATE TABLE b(v INT); INSERT INTO b VALUES (7)")
    )
    s2 = json.dumps(dict(kind="fs_write", path="/b.txt", content="seven"))
    s3 = json.dumps(dict(kind="clock_now"))
    esc = lambda s: s.replace("\\", "\\\\").replace('"', '\\"')
    wat = f"""(module
      (import "walnut" "effect" (func $e (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 1024) "{esc(s1)}")
      (data (i32.const 2048) "{esc(s2)}")
      (data (i32.const 3072) "{esc(s3)}")
      (func (export "run") (result i64)
        (drop (call $e (i32.const 1024) (i32.const {len(s1)}) (i32.const 4096) (i32.const 1024)))
        (drop (call $e (i32.const 2048) (i32.const {len(s2)}) (i32.const 4096) (i32.const 1024)))
        (drop (call $e (i32.const 3072) (i32.const {len(s3)}) (i32.const 4096) (i32.const 1024)))
        (i64.const 7)))"""
    t_exec, out = run_cmd(binary, env, "wasm", "exec", "wat", wat)
    turn = out.splitlines()[0].split()[0].split("=")[1]
    cid = out.splitlines()[0].split()[1].split("=")[1]
    t_replay, replay_out = run_cmd(binary, env, "wasm", "replay", turn, cid)

    race_spec = Path(root) / "race.json"
    race_spec.write_text(
        json.dumps(
            [
                dict(
                    label="cand-1",
                    language="sql",
                    code="INSERT INTO b VALUES (1)",
                    verify_sql="SELECT sum(v)=99 FROM b",
                ),
                dict(
                    label="cand-2",
                    language="sql",
                    code="INSERT INTO b VALUES (2)",
                    verify_sql="SELECT sum(v)=99 FROM b",
                ),
                dict(
                    label="cand-win",
                    language="sql",
                    code="INSERT INTO b VALUES (92)",
                    verify_sql="SELECT sum(v)=99 FROM b",
                ),
            ]
        )
    )
    t_race, race_out = run_cmd(binary, env, "wasm", "branch", "race", str(race_spec))
    return dict(
        multi_effect_seconds=round(t_exec, 4),
        replay_seconds=round(t_replay, 4),
        replay_match="replayed: 7" in replay_out and "recorded: 7" in replay_out,
        race_3way_seconds=round(t_race, 4),
        race_winner=json.loads(race_out)["commit"]["committed"],
    )


def bench_cpython_wasi(binary, root):
    db_path = Path(root) / "cpython.db"
    env = dict(os.environ, WALNUT_DB=str(db_path))
    run_cmd(binary, env, "fs", "write", "/data.csv", "k,v\na,10\nb,25\nc,15\n")
    code = (
        "import csv, json, walnut\n"
        "with open('/workspace/data.csv') as f:\n"
        "  total = sum(int(r['v']) for r in csv.DictReader(f))\n"
        "walnut.sql(f'CREATE TABLE res(total INT); INSERT INTO res VALUES ({total})')\n"
        "with open('/workspace/out.json', 'w') as f:\n"
        "  json.dump({'total': total}, f)\n"
        "print(total)\n"
    )
    dt, out = run_cmd(binary, env, "wasm", "exec", "python", code)
    turn = out.splitlines()[0].split()[0].split("=")[1]
    _, cat_out = run_cmd(binary, env, "fs", "cat", "/out.json")
    t_undo, _ = run_cmd(binary, env, "undo", turn)
    _, tbl_cnt = run_cmd(
        binary,
        env,
        "sql",
        "SELECT count(*) FROM sqlite_schema WHERE name='res'",
    )
    return dict(
        cpython_wasi_seconds=round(dt, 4),
        out_json=json.loads(cat_out),
        undo_seconds=round(t_undo, 4),
        reverted_cleanly=tbl_cnt.strip().splitlines()[-1].strip() == "0",
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default="target/release/walnut")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as root:
        report = dict(
            udf_vtab=bench_udf_and_vtab(args.binary, root),
            effects_branch=bench_effects_and_branch(args.binary, root),
        )
        try:
            report["cpython_wasi"] = bench_cpython_wasi(args.binary, root)
        except Exception as e:
            report["cpython_wasi"] = dict(error=str(e))
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
