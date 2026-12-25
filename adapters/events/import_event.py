# ABOUTME: Import one event from standard input as a Walnut file.
# ABOUTME: Keep a stable event identifier in the data for duplicate checks.
import argparse
import csv
import json
import pathlib
import re
import subprocess
import sys
import tempfile


def main():
    parser = argparse.ArgumentParser(description="Import one JSON event into a workspace.")
    parser.add_argument("--db", required=True)
    parser.add_argument("--walnut", default="walnut")
    parser.add_argument("kind")
    parser.add_argument("event_id")
    args = parser.parse_args()
    if not re.fullmatch(r"[a-z][a-z0-9._-]{0,62}", args.kind):
        parser.error("use a short lowercase event name")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}", args.event_id):
        parser.error("use a stable event identifier of up to 128 characters")
    data = sys.stdin.buffer.read(1_000_001)
    if len(data) > 1_000_000:
        parser.error("the event exceeds one million bytes")
    try:
        payload = json.dumps(json.loads(data), sort_keys=True, allow_nan=False)
    except ValueError as error:
        parser.error(str(error))
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder) / f"{args.kind}.csv"
        with path.open("w", newline="", encoding="utf-8") as file:
            writer = csv.writer(file)
            writer.writerow(["kind", "id", "payload"])
            writer.writerow([args.kind, args.event_id, payload])
        return subprocess.run(
            [args.walnut, "--db", args.db, "import", str(path)],
            stdin=subprocess.DEVNULL,
        ).returncode


if __name__ == "__main__":
    sys.exit(main())
