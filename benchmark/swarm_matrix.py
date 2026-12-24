import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

GRIDS = {
    "rw": ("shared_wal_rw", {}),
    "ro": ("shared_wal_ro_batch", {}),
    "copy": ("isolated_copy", {}),
    "rw-walnut": ("shared_wal_rw", {"backoff": "walnut"}),
    "rw-walnut-pool": ("shared_wal_rw", {"backoff": "walnut", "pool": True}),
    "ro-pool": ("shared_wal_ro_batch", {"pool": True}),
    "rw-nomemstat": ("shared_wal_rw", {"memory_stats": False}),
    "rw-walnut-nomemstat": ("shared_wal_rw", {"backoff": "walnut", "memory_stats": False}),
    "ro-nomemstat": ("shared_wal_ro_batch", {"memory_stats": False}),
    "copy-nomemstat": ("isolated_copy", {"memory_stats": False}),
}
DEFAULT_GRIDS = [
    "rw", "ro", "copy",
    "rw-walnut", "rw-walnut-pool", "ro-pool",
    "rw-nomemstat", "rw-walnut-nomemstat", "ro-nomemstat",
]
LEVELS = [1, 4, 8, 16, 32]
KEYS = [
    "wall_ms",
    "actors_per_sec",
    "p50_us",
    "p99_us",
    "max_us",
    "setup_p50_us",
    "instantiate_p50_us",
    "exec_p50_us",
    "merge_p50_us",
    "commit_ms",
    "busy_retries",
    "busy_timeouts",
    "busy_wait_ms",
    "peak_rss_bytes",
    "rss_before_bytes",
    "instance_peak_bytes",
    "workspace_bytes",
    "copy_bytes",
    "write_bytes",
    "disk_write_bytes",
    "fuel_p50",
]


def runs_of(binary, spec_path, db_path):
    env = dict(os.environ, WALNUT_DB=str(db_path))
    result = subprocess.run(
        [binary, "--benchmark", "swarm-bench", str(spec_path)],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        sys.exit(f"{spec_path.stem} failed:\n{result.stderr}")
    return [json.loads(line) for line in result.stdout.splitlines()]


def shared_table(cell):
    mb = 2**20
    return (f"{cell['wall_ms']:>10.1f}{cell['actors_per_sec']:>10.0f}"
            f"{cell['p50_us']:>9.0f}{cell['p99_us']:>10.0f}{cell['max_us'] / 1000:>9.1f}"
            f"{cell['setup_p50_us']:>10.0f}{cell['exec_p50_us']:>10.0f}{cell['commit_ms']:>11.2f}"
            f"{cell['busy_retries']:>8.0f}{cell['busy_timeouts']:>9.0f}{cell['busy_wait_ms']:>9.0f}"
            f"{cell['write_bytes'] / mb:>8.1f}{cell['peak_rss_bytes'] / mb:>9.1f}")


def copy_table(cell):
    mb = 2**20
    return (f"{cell['wall_ms']:>10.1f}{cell['actors_per_sec']:>10.0f}"
            f"{cell['p50_us']:>9.0f}{cell['p99_us']:>10.0f}{cell['setup_p50_us']:>10.0f}"
            f"{cell['exec_p50_us']:>10.0f}{cell['merge_p50_us']:>11.0f}"
            f"{cell['copy_bytes'] / mb:>9.1f}{cell['write_bytes'] / mb:>10.1f}"
            f"{cell['disk_write_bytes'] / mb:>9.1f}{cell['peak_rss_bytes'] / mb:>9.1f}")


SHARED_HEADER = (f"{'actors':>7}{'threads':>9}{'wall_ms':>10}{'actors/s':>10}{'p50_us':>9}{'p99_us':>10}"
                 f"{'max_ms':>9}{'conn_p50':>10}{'exec_p50':>10}{'commit_ms':>11}{'busy':>8}{'timeout':>9}"
                 f"{'wait_ms':>9}{'write_MB':>8}{'peak_MB':>9}")
COPY_HEADER = (f"{'actors':>7}{'threads':>9}{'wall_ms':>10}{'actors/s':>10}{'p50_us':>9}{'p99_us':>10}"
               f"{'fork_p50':>10}{'exec_p50':>10}{'merge_p50':>11}{'copy_MB':>9}{'write_MB':>10}"
               f"{'disk_MB':>9}{'peak_MB':>9}")


def grid(binary, work, mode, extra, actors_all, levels, repeat):
    print(f"\n{mode}" + "".join(f"  {k}={json.dumps(v)}" for k, v in extra.items()))
    copy = mode == "isolated_copy"
    print(COPY_HEADER if copy else SHARED_HEADER)
    cells = []
    for actors in actors_all:
        for threads in levels:
            name = f"{mode}-{actors}-t{threads}" + "".join(f"-{k}{v}" for k, v in extra.items())
            spec_path = work / f"{name}.json"
            spec_path.write_text(json.dumps({
                "mode": mode,
                "actors": [actors],
                "threads": [threads],
                "repeat": repeat,
                "db": str(work / f"{name}.db"),
                **extra,
            }))
            runs = runs_of(binary, spec_path, spec_path.with_suffix(".db"))
            if any(run["errors"] or run["result_rows"] != actors * 10 for run in runs):
                sys.exit(f"{spec_path.stem}: {json.dumps(runs[-1], indent=1)}")
            cell = {key: statistics.median(run[key] for run in runs if run[key] is not None)
                    if any(run[key] is not None for run in runs) else None for key in KEYS}
            cell.update(mode=mode, actors=actors, threads=min(threads, actors), extra=extra, runs=runs)
            cells.append(cell)
            print(f"{actors:>7}{threads:>9}"
                  + (copy_table(cell) if copy else shared_table(cell)))
    return cells


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default="target/ci/walnut")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--actors", type=int, nargs="+", default=[100, 500, 1000])
    parser.add_argument("--threads", type=int, nargs="+", default=LEVELS)
    parser.add_argument("--grids", nargs="+", default=DEFAULT_GRIDS, choices=list(GRIDS))
    parser.add_argument("--dir", type=Path, help="parent directory for the workspaces")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()

    tempfile.tempdir = str(args.dir) if args.dir else None
    if args.dir:
        args.dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="walnut-swarm-matrix-") as tmp:
        work = Path(tmp)
        cells = []
        for name in args.grids:
            mode, extra = GRIDS[name]
            actors_all = [50] if mode == "isolated_copy" else args.actors
            cells += grid(args.bin, work, mode, extra, actors_all, args.threads, args.repeat)
    if args.out:
        args.out.write_text(json.dumps(cells, indent=1))
        print(f"\nwrote {args.out}")


if __name__ == "__main__":
    main()
