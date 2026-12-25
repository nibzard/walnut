# ABOUTME: Replay local events through Walnut in a temporary workspace.
# ABOUTME: Check duplicate detection and recovery with competing workers.
from pathlib import Path
import os
import subprocess
import sys
import tempfile


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    adapter = Path(__file__).with_name("import_event.py")
    with tempfile.TemporaryDirectory() as home:
        db = Path(home) / "inbox.db"
        env = dict(PATH=os.environ["PATH"], HOME=home, WALNUT_DB=str(db))
        receiver = [sys.executable, adapter, "--walnut", binary, "--db", db, "message.received"]

        def run(*args, data=""):
            result = subprocess.run(args, input=data, text=True, capture_output=True, env=env)
            assert result.returncode == 0, result.stderr
            assert not result.stderr or result.stderr == f"Created workspace {db}\n", result.stderr
            return result.stdout.strip()

        run(*receiver, "example", data='{"severity":1}')
        rule = Path(home) / "priority.sql"
        rule.write_text("SELECT c2 AS id FROM input WHERE json_extract(c3,'$.severity') >= 3")
        run(binary, "routine", "load", "priority", rule)
        run(binary, "routine", "preview", "priority", "1")
        run(binary, "routine", "enable", "priority", "1", "message.received.csv")
        run(*receiver, "m2", data='{"severity":4,"text":"urgent"}')
        run(*receiver, "m2", data='{"text":"urgent", "severity":4}')
        run(*receiver, "m3", data='{"severity":1}')
        jobs = [
            subprocess.Popen([binary, "worker", "--once"], env=env, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            for _ in range(2)
        ]
        outputs = []
        for job in jobs:
            out, err = job.communicate(timeout=30)
            assert job.returncode == 0 and not err, err
            outputs.append(out)
        assert "".join(outputs).count("m2") == 1, outputs
        assert run(binary, "sql", "SELECT state,attempts FROM walnut_runs ORDER BY id") == "alert\t1\nquiet\t1"
        assert not run(binary, "worker", "--once")
        bad = subprocess.run([*receiver, "m4"], input="{", capture_output=True, text=True, env=env)
        assert bad.returncode == 2 and "error:" in bad.stderr and not bad.stdout
        assert run(binary, "sql", "SELECT count(*) FROM walnut_runs") == "2"


if __name__ == "__main__":
    main()
