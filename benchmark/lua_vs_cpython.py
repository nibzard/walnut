import argparse
import csv
import json
import os
import sqlite3
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

WORKLOADS = [
    {
        "name": "1_noop_arith",
        "lua": "return 12 * 12",
        "python": "12 * 12",
    },
    {
        "name": "2_sqlite_expenses",
        "lua": (
            'local rows = walnut.sql_query(\'SELECT Category, "Amount (EUR)" AS amount FROM expenses\')\n'
            "local totals = {}\n"
            "for _, r in ipairs(rows) do\n"
            "  local c = r.Category\n"
            "  totals[c] = (totals[c] or 0) + r.amount\n"
            "end\n"
            "for k, v in pairs(totals) do\n"
            "  totals[k] = math.floor(v * 100 + 0.5) / 100\n"
            "end\n"
            "return totals"
        ),
        "python": (
            'rows = walnut.query(\'SELECT Category, "Amount (EUR)" AS amount FROM expenses\')\n'
            "totals = {}\n"
            "for r in rows:\n"
            '    c = r["Category"]\n'
            '    totals[c] = totals.get(c, 0.0) + float(r["amount"])\n'
            "{k: round(v, 2) for k, v in sorted(totals.items())}"
        ),
    },
    {
        "name": "3_workspace_transform",
        "lua": (
            "local text = walnut.fs_read('/input.txt')\n"
            "if text:sub(-1) == '\\n' then text = text:sub(1, -2) end\n"
            "local out = {}\n"
            "local n = 0\n"
            "for line in (text .. '\\n'):gmatch('(.-)\\n') do\n"
            "  n = n + 1\n"
            "  out[n] = string.format('%03d: %s', n, string.upper(line))\n"
            "end\n"
            "local body = table.concat(out, '\\n')\n"
            "walnut.fs_write('/transformed.txt', body)\n"
            "return { bytes = #body, lines = n }"
        ),
        "python": (
            "with open('/workspace/input.txt', 'r', encoding='utf-8') as f:\n"
            "    lines = f.read().splitlines()\n"
            "out = [f'{i+1:03d}: {line.upper()}' for i, line in enumerate(lines)]\n"
            "body = '\\n'.join(out)\n"
            "with open('/workspace/transformed.txt', 'w', encoding='utf-8') as f:\n"
            "    f.write(body)\n"
            "{'bytes': len(body.encode('utf-8')), 'lines': len(out)}"
        ),
    },
    {
        "name": "4_svg_bar_chart",
        "lua": (
            'local rows = walnut.sql_query(\'SELECT Category, round(sum("Amount (EUR)"), 2) AS total FROM expenses GROUP BY Category ORDER BY total DESC\')\n'
            "local max_v = 1\n"
            "for _, r in ipairs(rows) do if r.total > max_v then max_v = r.total end end\n"
            "local h = 40 + #rows * 32\n"
            "local parts = { string.format('<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"520\" height=\"%d\">', h) }\n"
            "for i, r in ipairs(rows) do\n"
            "  local y = 20 + (i - 1) * 32\n"
            "  local w = math.floor((r.total / max_v) * 300)\n"
            "  parts[#parts + 1] = string.format('<text x=\"10\" y=\"%d\" font-size=\"12\">%s</text><rect x=\"110\" y=\"%d\" width=\"%d\" height=\"20\" fill=\"#2b6cb0\"/><text x=\"%d\" y=\"%d\" font-size=\"12\">%.2f</text>', y + 15, r.Category, y, w, 118 + w, y + 15, r.total)\n"
            "end\n"
            "parts[#parts + 1] = '</svg>'\n"
            "local svg = table.concat(parts, '\\n')\n"
            "walnut.fs_write('/chart.svg', svg)\n"
            "return { bars = #rows, bytes = #svg }"
        ),
        "python": (
            'rows = walnut.query(\'SELECT Category, round(sum("Amount (EUR)"), 2) AS total FROM expenses GROUP BY Category ORDER BY total DESC\')\n'
            "max_v = max((float(r['total']) for r in rows), default=1.0)\n"
            "h = 40 + len(rows) * 32\n"
            "parts = [f'<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"520\" height=\"{h}\">']\n"
            "for i, r in enumerate(rows):\n"
            "    y = 20 + i * 32\n"
            "    w = int((float(r['total']) / max_v) * 300)\n"
            "    parts.append(f'<text x=\"10\" y=\"{y+15}\" font-size=\"12\">{r[\"Category\"]}</text><rect x=\"110\" y=\"{y}\" width=\"{w}\" height=\"20\" fill=\"#2b6cb0\"/><text x=\"{118+w}\" y=\"{y+15}\" font-size=\"12\">{float(r[\"total\"]):.2f}</text>')\n"
            "parts.append('</svg>')\n"
            "svg = '\\n'.join(parts)\n"
            "with open('/workspace/chart.svg', 'w', encoding='utf-8') as f:\n"
            "    f.write(svg)\n"
            "{'bars': len(rows), 'bytes': len(svg.encode('utf-8'))}"
        ),
    },
    {
        "name": "5_overdue_procedure",
        "lua": (
            "local client = 'Lumen Books d.o.o.'\n"
            "local cutoff = '2026-12-01'\n"
            "local rows = walnut.sql_query('SELECT number, due, status, total FROM invoices WHERE client = ?1 ORDER BY number', { client })\n"
            "local overdue_total = 0\n"
            "local overdue_n = 0\n"
            "for _, r in ipairs(rows) do\n"
            "  if r.status ~= 'paid' and r.status ~= 'overdue' and r.status ~= 'sent' then\n"
            "    return { fallback = true, reason = 'unknown status ' .. tostring(r.status) }\n"
            "  end\n"
            "  if r.status == 'overdue' or (r.status ~= 'paid' and r.due < cutoff) then\n"
            "    overdue_total = overdue_total + r.total\n"
            "    overdue_n = overdue_n + 1\n"
            "  end\n"
            "end\n"
            "local hold = overdue_total >= 1000\n"
            "return { client = client, count = overdue_n, fallback = false, hold = hold, overdue_total = overdue_total }"
        ),
        "python": (
            "client = 'Lumen Books d.o.o.'\n"
            "cutoff = '2026-12-01'\n"
            "rows = walnut.query('SELECT number, due, status, total FROM invoices WHERE client = ? ORDER BY number', [client])\n"
            "overdue_total = 0.0\n"
            "overdue_n = 0\n"
            "res = None\n"
            "for r in rows:\n"
            "    if r['status'] not in ('paid', 'overdue', 'sent'):\n"
            "        res = {'fallback': True, 'reason': 'unknown status ' + str(r['status'])}\n"
            "        break\n"
            "    if r['status'] == 'overdue' or (r['status'] != 'paid' and r['due'] < cutoff):\n"
            "        overdue_total += float(r['total'])\n"
            "        overdue_n += 1\n"
            "res if res is not None else {'client': client, 'count': overdue_n, 'fallback': False, 'hold': overdue_total >= 1000, 'overdue_total': overdue_total}"
        ),
    },
]


def run_cmd(binary, env, *args):
    t0 = time.perf_counter()
    res = subprocess.run(
        [binary, *args],
        env=env,
        stdin=subprocess.DEVNULL,
        text=True,
        capture_output=True,
        timeout=120,
    )
    dt_us = (time.perf_counter() - t0) * 1e6
    if res.returncode != 0:
        raise RuntimeError(f"command {args} failed:\n{res.stdout}\n{res.stderr}")
    return dt_us, res.stdout


def seed_workspace(binary, db_path):
    env = dict(os.environ, WALNUT_DB=str(db_path))
    run_cmd(binary, env, "sql", "select 1")
    run_cmd(binary, env, "fs", "import", str(ROOT / "examples" / "travel-policy.md"), "/input.txt")
    con = sqlite3.connect(db_path)
    with open(ROOT / "examples" / "expenses.csv", newline="", encoding="utf-8") as f:
        reader = csv.DictReader(f)
        con.execute(
            'CREATE TABLE expenses(ID INT, Date TEXT, Project TEXT, Category TEXT, Vendor TEXT, Description TEXT, "Amount (EUR)" REAL, "Paid by" TEXT, Receipt TEXT, Status TEXT)'
        )
        for row in reader:
            con.execute(
                'INSERT INTO expenses VALUES (?,?,?,?,?,?,?,?,?,?)',
                (
                    int(row["ID"]),
                    row["Date"],
                    row["Project"],
                    row["Category"],
                    row["Vendor"],
                    row["Description"],
                    float(row["Amount (EUR)"]),
                    row["Paid by"],
                    row["Receipt"],
                    row["Status"],
                ),
            )
    inv = json.loads((ROOT / "examples" / "invoices.json").read_text(encoding="utf-8"))
    con.execute("CREATE TABLE invoices(number TEXT, client TEXT, due TEXT, status TEXT, total REAL)")
    for item in inv["invoices"]:
        con.execute(
            "INSERT INTO invoices VALUES (?,?,?,?,?)",
            (item["number"], item["client"], item["due"], item["status"], float(item["total"])),
        )
    con.commit()
    con.close()
    return env


def pct(samples, p):
    s = sorted(samples)
    idx = round((len(s) - 1) * p)
    return round(s[idx], 2)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=str(ROOT / "target" / "release" / "walnut"))
    ap.add_argument("--iters-lua", type=int, default=50)
    ap.add_argument("--iters-fresh-py", type=int, default=10)
    ap.add_argument("--iters-warm-py", type=int, default=50)
    ap.add_argument("--iters-cli", type=int, default=15)
    args = ap.parse_args()

    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)

        db_inproc = tmp / "inproc.db"
        env_inproc = seed_workspace(args.bin, db_inproc)
        spec_path = tmp / "spec.json"
        spec_path.write_text(
            json.dumps(
                {
                    "iters_lua": args.iters_lua,
                    "iters_fresh_py": args.iters_fresh_py,
                    "iters_warm_py": args.iters_warm_py,
                    "workloads": WORKLOADS,
                }
            ),
            encoding="utf-8",
        )
        _, inproc_out = run_cmd(args.bin, env_inproc, "--benchmark", "lua-bench", str(spec_path))
        inproc = json.loads(inproc_out)

        db_cli = tmp / "cli.db"
        env_cli = seed_workspace(args.bin, db_cli)
        env_daemon = dict(env_cli, WALNUT_CPYTHON_DAEMON="1")
        env_nodaemon = dict(env_cli, WALNUT_CPYTHON_DAEMON="0")

        replay_checks = []
        cli_results = []

        run_cmd(args.bin, env_daemon, "wasm", "daemon", "start")
        try:
            for w in WORKLOADS:
                lua_times = []
                last_lua_out = ""
                for _ in range(args.iters_cli):
                    dt, out = run_cmd(args.bin, env_nodaemon, "wasm", "exec", "lua", w["lua"])
                    lua_times.append(dt)
                    last_lua_out = out

                if w["name"] != "1_noop_arith":
                    hdr = last_lua_out.splitlines()[0].split()
                    turn = hdr[0].split("=")[1]
                    cid = hdr[1].split("=")[1]
                    dt_rep, rep_out = run_cmd(args.bin, env_nodaemon, "wasm", "replay", turn, cid)
                    lines = [l for l in rep_out.splitlines() if l.startswith(("replayed:", "recorded:"))]
                    replayed = lines[0].split(": ", 1)[1]
                    recorded = lines[1].split(": ", 1)[1]
                    assert replayed == recorded, f"replay mismatch on {w['name']}: {replayed} != {recorded}"
                    replay_checks.append(
                        {
                            "workload": w["name"],
                            "turn": int(turn),
                            "call_id": cid,
                            "parity": replayed == recorded,
                            "replay_us": round(dt_rep, 2),
                        }
                    )

                cold_py_times = []
                for _ in range(min(args.iters_cli, 7)):
                    dt, _ = run_cmd(args.bin, env_nodaemon, "wasm", "exec", "python", w["python"])
                    cold_py_times.append(dt)

                run_cmd(args.bin, env_daemon, "wasm", "exec", "python", w["python"])
                daemon_py_times = []
                for _ in range(args.iters_cli):
                    dt, _ = run_cmd(args.bin, env_daemon, "wasm", "exec", "python", w["python"])
                    daemon_py_times.append(dt)

                cli_results.append(
                    {
                        "name": w["name"],
                        "cli_lua_p50_ms": round(pct(lua_times, 0.50) / 1000.0, 2),
                        "cli_lua_p99_ms": round(pct(lua_times, 0.99) / 1000.0, 2),
                        "cli_cold_py_p50_ms": round(pct(cold_py_times, 0.50) / 1000.0, 2),
                        "cli_cold_py_p99_ms": round(pct(cold_py_times, 0.99) / 1000.0, 2),
                        "cli_daemon_py_p50_ms": round(pct(daemon_py_times, 0.50) / 1000.0, 2),
                        "cli_daemon_py_p99_ms": round(pct(daemon_py_times, 0.99) / 1000.0, 2),
                    }
                )
        finally:
            subprocess.run(
                [args.bin, "wasm", "daemon", "stop"],
                env=env_daemon,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=30,
            )

        print(json.dumps({"inproc": inproc, "cli": cli_results, "replay": replay_checks}, indent=2))


if __name__ == "__main__":
    main()
