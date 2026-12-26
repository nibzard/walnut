import fcntl
import json
import os
import pty
import re
import select
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve

BINARY = str(Path(sys.argv[1]).resolve(strict=True))
HOME = Path(tempfile.mkdtemp(prefix="walnut-schedules-"))
RESULTS = []
STARTED = []
PAST = "2020-01-01T00:00:00Z"
ERROR = "model response has no answer or tool call"
CAUSE = "choose an active registered agent or omit agent"
FAILED = "Walnut · scheduled work failed"
QUEUED = "queued. It runs while a chat or walnut worker is open."
STAMP = r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d"


class Space:
    def __init__(self, name):
        self.work = HOME / name
        self.work.mkdir(mode=0o700)
        self.db = self.work / "state.db"

    def env(self, server):
        return dict(os.environ, HOME=str(HOME), WALNUT_DB=str(self.db), WALNUT_NO_STATUS="1", LANG="C.UTF-8",
                    TMPDIR=str(HOME / "tmp"), **server.env)

    def run(self, env, *args, timeout=120):
        try:
            done = subprocess.run([BINARY, *args], env=env, cwd=self.work, stdin=subprocess.DEVNULL,
                                  capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return subprocess.CompletedProcess(args, -999, "", f"timeout after {timeout} seconds")
        return done

    def start(self, env, *args):
        process = subprocess.Popen([BINARY, *args], env=env, cwd=self.work, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        STARTED.append(process)
        return process

    def rows(self, sql, params=()):
        db = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True, timeout=30)
        try:
            return db.execute(sql, params).fetchall()
        finally:
            db.close()


def section(title):
    print(f"\n=== {title}")


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(f'{"PASS" if ok else "FAIL"} {name}' + (f" :: {detail}" if detail and not ok else ""))


def describe(done):
    out = done.stdout.strip()[-200:]
    err = done.stderr.strip()[-300:]
    return f"exit {done.returncode}, output {out!r}, error {err!r}"


def wait(condition, seconds=30):
    end = time.time() + seconds
    while time.time() < end and not condition():
        time.sleep(0.05)
    return condition()


def utc(seconds):
    return datetime.fromtimestamp(seconds, timezone.utc).strftime("%Y-%m-%d %H:%M:%S")


def open_space(server, name, final):
    server.replies.clear()
    server.final = final
    server.hook = None
    space = Space(name)
    env = space.env(server)
    space.run(env, "sql", "select 1")
    space.run(env, "config", "route", "0")
    space.run(env, "config", "luna_review", "0")
    return space, env


def jobs(space):
    return space.rows("SELECT attempts,error,done FROM _jobs ORDER BY id")


def failures(space):
    return space.rows("SELECT job,attempt,error FROM _job_failures ORDER BY job,attempt")


def ends(space, job):
    return [row[0] for row in space.rows(
        "SELECT json_extract(body,'$.answer') FROM _log WHERE session=? AND kind='end'", [f"scheduled-{job}"])]


def listed(space, env, number):
    lines = space.run(env, "schedule", "list").stdout.strip().splitlines()
    for line in lines[1:]:
        fields = line.split("\t")
        if fields[0] == str(number):
            return fields
    return []


def hold(server, text):
    gate = threading.Event()

    def hook(request):
        gate.wait(60)
        return {"text": text}
    server.hook = hook
    return gate


def chat(space, env, *commands):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 45, 150, 0, 0))
    child = subprocess.Popen([BINARY], stdin=slave, stdout=slave, stderr=slave, env=env, cwd=space.work,
                             start_new_session=True)
    os.close(slave)
    shown = bytearray()

    def read_for(seconds, marker=None):
        end = last = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([master], [], [], 0.1)
            if ready:
                try:
                    data = os.read(master, 65536)
                except OSError:
                    return
                if not data:
                    return
                shown.extend(data)
                last = time.time()
            elif marker is not None and marker in shown.decode("utf-8", "replace"):
                return
            elif marker is None and time.time() - last > 1:
                return

    def clean(part):
        part = part.replace("\r", "")
        part = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", part)
        part = re.sub(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)", "", part)
        return re.sub(r"\s+", " ", part)

    read_for(20, "›")
    outputs = [clean(shown.decode("utf-8", "replace"))]
    for command in commands:
        size = len(shown)
        os.write(master, command.encode() + b"\r")
        read_for(15)
        outputs.append(clean(shown[size:].decode("utf-8", "replace")))
    os.write(master, b"/exit\r")
    try:
        child.wait(timeout=30)
    except subprocess.TimeoutExpired:
        child.kill()
        child.wait()
    os.close(master)
    return outputs


def failing_job(server):
    space, env = open_space(server, "fail", "")
    section("A job that fails on each pass")
    done = space.run(env, "schedule", PAST, "Say hello")
    check("a one-time schedule in the past prints its ID", done.returncode == 0 and done.stdout.strip() == "1", describe(done))
    sent = len(server.requests)
    before = int(time.time())
    done = space.run(env, "worker", "--once")
    after = time.time()
    check("the first failed pass exits with 1 and names the job and the error",
          done.returncode == 1 and f"job 1: {ERROR}" in done.stderr and FAILED in done.stderr, describe(done))
    history = space.rows("SELECT job,attempt,error,at FROM _job_failures")
    check("the first failure makes one request and keeps the job open with one attempt",
          len(server.requests) == sent + 1 and jobs(space) == [(1, ERROR, 0)] and len(history) == 1
          and history[0][:3] == (1, 1, ERROR) and before <= history[0][3] <= after, (jobs(space), history, describe(done)))
    check("a failed pass leaves the schedule finished and the session free for the next pass",
          space.rows("SELECT due_at,closed,error FROM _schedules") == [(None, "finished", None)]
          and space.rows("SELECT coalesce(max(until),0)=0 FROM _runs WHERE session='scheduled-1'") == [(1,)])
    done = space.run(env, "worker", "--once")
    check("walnut worker --once reports the second failure", done.returncode == 1 and f"job 1: {ERROR}" in done.stderr
          and jobs(space) == [(2, ERROR, 0)] and failures(space) == [(1, 1, ERROR), (1, 2, ERROR)], describe(done))
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("the third failure closes the job and says that it stopped",
          done.returncode == 1 and "job 1 stopped after 3 failed attempts" in done.stderr and jobs(space) == [(3, ERROR, 1)],
          describe(done))
    check("three failures leave three history rows and one terminal record",
          failures(space) == [(1, 1, ERROR), (1, 2, ERROR), (1, 3, ERROR)]
          and ends(space, 1) == [f"Job failed after 3 attempts: {ERROR}"]
          and space.rows("SELECT count(*) FROM _log WHERE session='scheduled-1' AND kind='model'") == [(0,)])
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a later pass sends no request and changes nothing",
          done.returncode == 0 and len(server.requests) == sent and jobs(space) == [(3, ERROR, 1)], describe(done))
    done = space.run(env, "schedule", "retry", "1")
    check("walnut schedule retry is refused for a job that stopped",
          done.returncode == 1 and "no failed team schedule with that ID" in done.stderr and jobs(space) == [(3, ERROR, 1)],
          describe(done))
    done = space.run(env, "schedule", "retry", "99")
    check("walnut schedule retry is refused for an unknown ID",
          done.returncode == 1 and "no failed team schedule with that ID" in done.stderr, describe(done))
    banner, tasks, result = chat(space, env, "/tasks", "/result 1")
    check("the chat announces the failed job when it opens", f"Job 1 failed · Job failed after 3 attempts: {ERROR} · /result 1" in banner, banner[-300:])
    check("/tasks shows the schedule as finished and the job as failed with three failures",
          re.search(r"\b1 finished —", tasks) is not None
          and re.search(r"\b1 1 failed 3 " + re.escape(ERROR), tasks) is not None, tasks[-500:])
    check("/result 1 shows the failure", f"Job failed after 3 attempts: {ERROR}" in result, result[-300:])


def model_error(server):
    space, env = open_space(server, "error", "after the error")
    section("The model returns an error")
    space.run(env, "schedule", PAST, "Say hello")
    server.replies.append({"status": 400})
    done = space.run(env, "worker", "--once")
    state = jobs(space)
    error = state[0][1] if state else ""
    check("a reply with status 400 fails the pass and keeps the job open with the error",
          done.returncode == 1 and state == [(1, error, 0)] and error.endswith("(HTTP 400)") and f"job 1: {error}" in done.stderr
          and failures(space) == [(1, 1, error)], (state, describe(done)))
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("the next pass sends the request again and closes the job",
          done.returncode == 0 and done.stdout.strip() == "after the error" and len(server.requests) == sent + 1
          and jobs(space) == [(1, None, 1)] and ends(space, 1) == ["after the error"], describe(done))
    space.run(env, "schedule", PAST, "Say hi")
    server.replies.extend([{"status": 500}, {"text": "after the server error"}])
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a reply with status 500 is sent again in the same turn and counts no failure",
          done.returncode == 0 and done.stdout.strip() == "after the server error" and len(server.requests) == sent + 2
          and jobs(space)[1:] == [(0, None, 1)] and failures(space) == [(1, 1, error)]
          and ends(space, 2) == ["after the server error"], (jobs(space), describe(done)))


def one_run(server):
    space, env = open_space(server, "once", "done")
    section("One run for one occurrence")
    space.run(env, "schedule", PAST, "--every", "3600", "Repeat")
    sent = len(server.requests)
    gate = hold(server, "one run")
    first = space.start(env, "worker", "--once")
    arrived = wait(lambda: len(server.requests) == sent + 1)
    done = space.run(env, "worker", "--once")
    check("a second pass during a model call exits with 0 and sends no request",
          arrived and done.returncode == 0 and len(server.requests) == sent + 1, describe(done))
    check("the second pass counts no failure", jobs(space) == [(0, None, 0)] and space.rows("SELECT count(*) FROM _job_failures") == [(0,)])
    created = space.run(env, "sql", "CREATE TABLE probe(x)")
    done = space.run(env, "sql", "INSERT INTO probe VALUES (1)")
    check("a write from another process succeeds during the model call",
          created.returncode == 0 and done.returncode == 0
          and space.run(env, "sql", "SELECT count(*) FROM probe").stdout.strip() == "1", describe(done))
    gate.set()
    out, err = first.communicate(timeout=60)
    server.hook = None
    check("the first pass prints the answer and closes the job",
          first.returncode == 0 and out.strip() == "one run" and jobs(space) == [(0, None, 1)] and ends(space, 1) == ["one run"],
          f"exit {first.returncode}, output {out.strip()!r}, error {err.strip()!r}")
    due = space.rows("SELECT s.due_at-j.due_at,s.due_at FROM _schedules s,_jobs j WHERE j.schedule_id=s.id")
    check("one occurrence makes one job, one turn and one end row",
          space.rows("SELECT count(*) FROM _jobs") == [(1,)] and len(ends(space, 1)) == 1
          and len(due) == 1 and due[0][0] == 3600 and 0 < due[0][1] - time.time() <= 3600, (due, ends(space, 1)))
    row = listed(space, env, 1)
    check("schedule list shows the schedule as waiting with the next wake time",
          row[1:5] == ["waiting", utc(due[0][1]), "3600", "NULL"], row)
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a third pass sends no request for the same occurrence",
          done.returncode == 0 and len(server.requests) == sent and space.rows("SELECT count(*) FROM _jobs") == [(1,)], describe(done))
    space.run(env, "schedule", PAST, "--every", "60", "Count")
    start = int(time.time()) - 200
    space.run(env, "sql", f"UPDATE _schedules SET due_at={start} WHERE id=2")
    server.final = "first answer"
    done = space.run(env, "worker", "--once")
    merged = space.rows("SELECT j.id,j.due_at,s.due_at FROM _jobs j JOIN _schedules s ON s.id=j.schedule_id WHERE j.schedule_id=2")
    check("missed runs of an interval merge into one job for the latest time",
          done.returncode == 0 and len(merged) == 1 and merged[0][1] % 60 == start % 60
          and 0 <= time.time() - merged[0][1] < 60 and merged[0][2] == merged[0][1] + 60, (merged, describe(done)))
    space.run(env, "sql", "UPDATE _schedules SET due_at=unixepoch()-1 WHERE id=2")
    server.final = "second answer"
    done = space.run(env, "worker", "--once")
    runs = space.rows("SELECT id,due_at FROM _jobs WHERE schedule_id=2 ORDER BY id")
    context = space.rows("SELECT json_extract(body,'$.\"previous run (job, due UTC, result)\"') FROM _log "
                         "WHERE session=? AND kind='context'", [f"scheduled-{runs[-1][0]}"])
    check("a repeating job gets the job, the time and the result of its previous run",
          done.returncode == 0 and done.stdout.strip() == "second answer" and len(runs) == 2 and runs[0][0] == merged[0][0]
          and ends(space, runs[-1][0]) == ["second answer"] and len(context) == 1
          and json.loads(context[0][0]) == [merged[0][0], utc(merged[0][1]), "first answer"], (runs, context, describe(done)))
    space.run(env, "schedule", PAST, "Say hi")
    sent = len(server.requests)
    gate = hold(server, "together")
    pair = [space.start(env, "worker", "--once"), space.start(env, "worker", "--once")]
    arrived = wait(lambda: len(server.requests) == sent + 1)
    gate.set()
    results = [process.communicate(timeout=60) for process in pair]
    server.hook = None
    race = space.rows("SELECT id,done,attempts FROM _jobs WHERE schedule_id=3")
    single = race[0] if len(race) == 1 else (0, 0, 0)
    journal = space.rows("SELECT kind,count(*) FROM _log WHERE session=? AND kind IN ('model','end') GROUP BY kind ORDER BY kind",
                         [f"scheduled-{single[0]}"])
    check("two passes that start together run the job once",
          arrived and len(server.requests) == sent + 1 and sorted(process.returncode for process in pair) == [0, 0]
          and sorted(out.strip() for out, _ in results) == ["", "together"] and len(race) == 1 and single[1:] == (1, 0)
          and journal == [("end", 1), ("model", 1)] and ends(space, single[0]) == ["together"],
          ([(process.returncode, out.strip()) for process, (out, _) in zip(pair, results)], race, journal))
    check("the write of the other process is in the workspace after the job ends", space.rows("SELECT x FROM probe") == [(1,)])
    check("the session of a job has the job ID and not the ID of the schedule",
          space.rows("SELECT schedule_id FROM _jobs WHERE id=4") == [(3,)] and ends(space, 4) == ["together"]
          and space.rows("SELECT count(*) FROM _log WHERE session='scheduled-3' AND kind='end'") == [(1,)], (jobs(space), ends(space, 4)))


def retry_then_success(server):
    space, env = open_space(server, "retry", "")
    section("A job that succeeds after one failure")
    space.run(env, "schedule", PAST, "Say hello")
    done = space.run(env, "worker", "--once")
    check("the first pass fails and counts one attempt",
          done.returncode == 1 and jobs(space) == [(1, ERROR, 0)], describe(done))
    _, _, tasks = chat(space, env, "/usage", "/tasks")
    check("an open chat runs the job again and /tasks shows two failures",
          re.search(r"\b1 1 retrying 2 " + re.escape(ERROR), tasks) is not None and jobs(space) == [(2, ERROR, 0)], tasks[-500:])
    server.replies.append({"text": "hello from the job"})
    done = space.run(env, "worker", "--once")
    check("the next pass prints the answer and closes the job",
          done.returncode == 0 and done.stdout.strip() == "hello from the job" and jobs(space) == [(2, None, 1)], describe(done))
    check("the history keeps the failed attempts and the journal has one end row",
          failures(space) == [(1, 1, ERROR), (1, 2, ERROR)] and ends(space, 1) == ["hello from the job"])
    _, tasks = chat(space, env, "/tasks")
    check("/tasks shows the job as done with the kept failures",
          re.search(r"\b1 1 done 2 hello from the job", tasks) is not None, tasks[-500:])


def stopped_pass(server):
    space, env = open_space(server, "stop", "done")
    section("A pass that stops during a model call")
    space.run(env, "schedule", PAST, "Say hello")
    server.replies.append({"pause": 30})
    first = space.start(env, "worker", "--once")
    paused = server.paused.wait(30)
    first.kill()
    first.communicate(timeout=30)
    server.release.set()
    check("the stopped pass leaves the job open with no failure",
          paused and jobs(space) == [(0, None, 0)] and space.rows("SELECT count(*) FROM _job_failures") == [(0,)], jobs(space))
    server.final = "after the stop"
    sent = len(server.requests)
    started = time.time()
    done = space.run(env, "worker", "--once")
    check("the next pass takes the open turn over and finishes the job without a wait for the lease",
          done.returncode == 0 and done.stdout.strip() == "after the stop" and jobs(space) == [(0, None, 1)]
          and ends(space, 1) == ["after the stop"] and time.time() - started < 20, describe(done))
    check("the finished job sends one new request and counts no failure",
          len(server.requests) == sent + 1 and space.rows("SELECT count(*) FROM _job_failures") == [(0,)])


def cancel(server):
    space, env = open_space(server, "cancel", "done")
    section("Cancel a schedule")
    space.run(env, "schedule", PAST, "--every", "3600", "Repeat")
    done = space.run(env, "schedule", "cancel", "1")
    check("cancel closes an interval schedule",
          done.returncode == 0 and space.rows("SELECT due_at,closed,error FROM _schedules WHERE id=1") == [(None, "cancelled", None)],
          describe(done))
    check("schedule list shows the cancelled schedule", listed(space, env, 1)[1:3] == ["cancelled", "NULL"])
    done = space.run(env, "schedule", "cancel", "1")
    check("a second cancel reports an inactive schedule",
          done.returncode == 1 and "schedule 1 is already inactive and has no queued jobs" in done.stderr, describe(done))
    done = space.run(env, "schedule", "cancel", "99")
    check("cancel of an unknown schedule names the ID",
          done.returncode == 1 and "unknown schedule 99" in done.stderr, describe(done))
    space.run(env, "schedule", PAST, "Say hello")
    gate = hold(server, "late answer")
    first = space.start(env, "worker", "--once")
    wait(lambda: space.rows("SELECT turn_id IS NOT NULL FROM _jobs WHERE id=1") == [(1,)])
    done = space.run(env, "schedule", "cancel", "2")
    check("a started job stays open when a command cancels its schedule",
          space.rows("SELECT done,turn_id IS NOT NULL,attempts,error FROM _jobs WHERE id=1") == [(0, 1, 0, None)], describe(done))
    space.run(env, "sql", "INSERT INTO _jobs(schedule_id,due_at) VALUES(2,1577836801)")
    done = space.run(env, "schedule", "cancel", "2")
    check("cancel closes a queued job and leaves the started job",
          done.returncode == 0
          and space.rows("SELECT schedule_id,turn_id,done,error FROM _jobs ORDER BY id") == [(2, 2, 0, None), (2, None, 1, None)]
          and space.rows("SELECT closed FROM _schedules WHERE id=2") == [("cancelled",)], describe(done))
    gate.set()
    out, err = first.communicate(timeout=60)
    server.hook = None
    check("the started job finishes after the cancel",
          first.returncode == 0 and out.strip() == "late answer" and ends(space, 1) == ["late answer"],
          f"exit {first.returncode}, output {out.strip()!r}, error {err.strip()!r}")
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a pass after the cancel sends no request",
          done.returncode == 0 and len(server.requests) == sent
          and space.rows("SELECT done FROM _jobs ORDER BY id") == [(1,), (1,)], describe(done))
    _, tasks = chat(space, env, "/tasks")
    check("/tasks shows the finished job and the cancelled job",
          re.search(r"\b1 2 done 0 late answer", tasks) is not None and re.search(r"\b2 2 cancelled 0 ", tasks) is not None,
          tasks[-500:])


def queue_chat(server):
    space, env = open_space(server, "queue", "queued answer")
    section("Queue work in a conversation")
    sent = len(server.requests)
    _, task, watch, tasks, stopped, after = chat(space, env, "/task Say hello", "/watch 60 Count saved artifacts", "/tasks",
                                                  "/cancel 2", "/tasks")
    check("/task queues a schedule and the open chat runs it",
          f"Schedule 1 {QUEUED}" in task
          and space.rows("SELECT due_at,repeat_seconds,closed FROM _schedules WHERE id=1") == [(None, None, "finished")],
          task[-300:])
    check("the chat announces the answer without a worker",
          "Job 1 finished · queued answer · /result 1" in task + watch + tasks, (task[-300:], watch[-300:]))
    check("/watch queues a schedule that repeats every 60 seconds",
          f"Schedule 2 {QUEUED}" in watch and re.search(r"\b2 waiting " + STAMP + r" 60 — — Count saved artifacts", tasks) is not None,
          (watch[-300:], tasks[-600:]))
    check("/tasks shows the finished schedule and its job",
          re.search(r"\b1 finished — — — — Say hello — —", tasks) is not None
          and re.search(r"\b1 1 done 0 queued answer", tasks) is not None, tasks[-600:])
    check("/cancel stops a schedule in the conversation",
          "Schedule stopped. Started jobs can finish." in stopped
          and space.rows("SELECT due_at,repeat_seconds,closed FROM _schedules WHERE id=2") == [(None, 60, "cancelled")], stopped[-300:])
    check("/tasks shows the cancelled schedule", re.search(r"\b2 cancelled — 60 — — Count saved artifacts", after) is not None, after[-400:])
    check("the chat runs the schedule of /task one time",
          len(server.requests) == sent + 1 and space.rows("SELECT schedule_id,done FROM _jobs") == [(1, 1)], jobs(space))
    done = space.run(env, "worker", "--once")
    check("a later pass runs neither the finished schedule nor the cancelled schedule",
          done.returncode == 0 and not done.stdout.strip() and len(server.requests) == sent + 1, describe(done))
    _, result, tasks = chat(space, env, "/result 1", "/tasks")
    check("/result 1 shows the answer of the job", "/result 1 queued answer" in result, result[-300:])
    check("/tasks shows the job as done", re.search(r"\b1 1 done 0 queued answer", tasks) is not None, tasks[-500:])


def invalid_arguments(server):
    space, env = open_space(server, "invalid", "done")
    section("Invalid schedule arguments")
    cases = ((["--every", "0", "Say hello"], "the interval must be positive", "an interval of 0 seconds is refused"),
             (["--every", "-5", "Say hello"], "the interval must be positive", "a negative interval is refused"),
             (["--every", "9223372036854775807", "Say hello"], "interval exceeds the supported schedule range",
              "the largest 64-bit interval is refused"),
             (["--every", "3600", "   "], "the prompt must contain text", "a blank prompt is refused"),
             (["--calendar", "daily", "Daily report"], "use --every or --calendar daily|weekly with --zone",
              "a calendar without a zone is refused"))
    for args, message, name in cases:
        done = space.run(env, "schedule", PAST, *args)
        check(name, done.returncode == 1 and message in done.stderr, describe(done))
    done = space.run(env, "schedule", PAST, "--calendar", "daily", "--zone", "Europe/Zagreb", "Daily report")
    check("a calendar schedule with a UTC offset is refused",
          done.returncode == 1 and "use local wall time without a UTC offset with --calendar" in done.stderr, describe(done))
    check("a refused command leaves no schedule", space.rows("SELECT count(*) FROM _schedules") == [(0,)])


def disabled(server):
    space, env = open_space(server, "disabled", "answer")
    section("A schedule that cannot compute its next time")
    cause = "failed to parse four digit integer as year: invalid digit, expected 0-9 but got n"
    done = space.run(env, "schedule", "2020-01-01T09:00:00", "--calendar", "daily", "--zone", "Europe/Zagreb", "Daily report")
    row = listed(space, env, 1)
    check("a calendar schedule prints its ID and the next time in UTC",
          done.returncode == 0 and done.stdout.strip() == "1"
          and row[1:6] == ["waiting", "2020-01-01 08:00:00", "NULL", "daily", "Europe/Zagreb"], (describe(done), row))
    space.run(env, "sql", "UPDATE _schedules SET wall='not-a-time' WHERE id=1")
    done = space.run(env, "worker", "--once")
    check("a pass that cannot compute the next time exits with 1 and names the cause",
          done.returncode == 1 and f"schedule 1 disabled: {cause}" in done.stderr and FAILED in done.stderr
          and space.rows("SELECT due_at,closed,error FROM _schedules WHERE id=1") == [(None, None, cause)]
          and space.rows("SELECT count(*) FROM _jobs") == [(0,)], describe(done))
    row = listed(space, env, 1)
    check("schedule list shows the schedule as disabled with the error", row[1:3] == ["disabled", "NULL"] and row[7] == cause, row)
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a later pass makes no request for a disabled schedule",
          done.returncode == 0 and len(server.requests) == sent and space.rows("SELECT count(*) FROM _jobs") == [(0,)], describe(done))
    done = space.run(env, "schedule", "cancel", "1")
    check("cancel of a disabled schedule is refused",
          done.returncode == 1 and "schedule 1 is already inactive and has no queued jobs" in done.stderr, describe(done))


def team_retries(server):
    space, env = open_space(server, "team", "child done")
    section("A team assignment that cannot start")
    space.run(env, "team", "add", "helper", "Check the reports.")
    done = space.run(env, "team", "schedule", "helper", "3600", "Check for new reports")
    number = done.stdout.strip()
    due = space.rows("SELECT due_at FROM _schedules WHERE id=?", [number])[0][0]
    row = listed(space, env, number)
    check("walnut team schedule prints the ID of a schedule that is due now",
          done.returncode == 0 and number == "1" and -5 <= due - time.time() <= 1 and row[1] == "waiting", (describe(done), row))
    space.run(env, "team", "schedule", "helper", "3600", "Check again")
    space.run(env, "sql", "UPDATE _team_agents SET active=0 WHERE name='helper'")
    sent = len(server.requests)
    before = time.time()
    done = space.run(env, "worker", "--once")
    after = time.time()
    check("a failed assignment exits with 1 and names the schedule and the cause",
          done.returncode == 1 and f"team schedule {number} failed: {CAUSE}" in done.stderr and FAILED in done.stderr, describe(done))
    retry = space.rows("SELECT attempts,retry_at FROM _schedule_retries WHERE schedule=?", [number])
    check("the first failure sets a retry 30 seconds later",
          len(retry) == 1 and retry[0][0] == 1 and before + 29 <= retry[0][1] <= after + 31, (retry, before, after))
    check("the failed assignment keeps its due time, sets no job and makes no model call",
          space.rows("SELECT due_at,error FROM _schedules WHERE id=?", [number]) == [(due, CAUSE)]
          and space.rows("SELECT count(*) FROM _jobs") == [(0,)] and space.rows("SELECT count(*) FROM _team_tasks") == [(0,)]
          and len(server.requests) == sent)
    row = listed(space, env, number)
    check("schedule list shows the state retrying with the retry time",
          row[1:3] == ["retrying", utc(due)] and row[7:9] == [CAUSE, utc(retry[0][1])], row)
    done = space.run(env, "worker", "--once")
    check("a pass before the retry time skips the assignment",
          done.returncode == 0 and space.rows("SELECT attempts,retry_at FROM _schedule_retries WHERE schedule=?", [number]) == retry,
          describe(done))
    for attempt, delay, state, name in ((2, 120, "retrying", "the second failure sets a retry 120 seconds later"),
                                         (3, None, "suspended", "the third failure suspends the assignment")):
        space.run(env, "sql", "UPDATE _schedule_retries SET retry_at=unixepoch()-1")
        before = time.time()
        done = space.run(env, "worker", "--once")
        after = time.time()
        retry = space.rows("SELECT attempts,retry_at FROM _schedule_retries WHERE schedule=?", [number])
        good = len(retry) == 1 and retry[0][0] == attempt and done.returncode == 1
        good = good and (retry[0][1] is None if delay is None else before + delay - 1 <= retry[0][1] <= after + delay + 1)
        check(name, good, (retry, describe(done)))
        row = listed(space, env, number)
        check(f"schedule list shows the state {state} and the due time of the assignment",
              row[1:3] == [state, utc(due)] and row[8] == ("NULL" if delay is None else utc(retry[0][1])), row)
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a later pass skips a suspended assignment",
          done.returncode == 0 and len(server.requests) == sent
          and space.rows("SELECT attempts,retry_at FROM _schedule_retries WHERE schedule=?", [number]) == [(3, None)], describe(done))
    check("a second assignment of the same agent goes through the same retries",
          space.rows("SELECT schedule,attempts,retry_at FROM _schedule_retries ORDER BY schedule") == [(1, 3, None), (2, 3, None)],
          space.rows("SELECT * FROM _schedule_retries"))
    done = space.run(env, "schedule", "cancel", "2")
    check("cancel of a suspended assignment clears the retry row and the error",
          done.returncode == 0 and space.rows("SELECT schedule,attempts,retry_at FROM _schedule_retries") == [(1, 3, None)]
          and space.rows("SELECT due_at,closed,error FROM _schedules WHERE id=2") == [(None, "cancelled", None)]
          and listed(space, env, 2)[1:3] == ["cancelled", "NULL"], describe(done))
    done = space.run(env, "schedule", "retry", number)
    check("walnut schedule retry enables the next pass and shows the last error",
          done.returncode == 0 and done.stdout.strip() == f"retry enabled for schedule {number}; last error: {CAUSE}"
          and space.rows("SELECT count(*) FROM _schedule_retries") == [(0,)]
          and space.rows("SELECT due_at,error FROM _schedules WHERE id=?", [number]) == [(due, CAUSE)], describe(done))
    check("schedule list shows the state retry enabled", listed(space, env, number)[1:3] == ["retry enabled", utc(due)])
    done = space.run(env, "schedule", "retry", number)
    check("a second retry request is refused",
          done.returncode == 1 and "no failed team schedule with that ID" in done.stderr, describe(done))
    before = time.time()
    done = space.run(env, "worker", "--once")
    after = time.time()
    retry = space.rows("SELECT attempts,retry_at FROM _schedule_retries WHERE schedule=?", [number])
    check("the next pass fails again and starts the retries anew",
          done.returncode == 1 and len(retry) == 1 and retry[0][0] == 1 and before + 29 <= retry[0][1] <= after + 31, (retry, describe(done)))
    space.run(env, "sql", "UPDATE _team_agents SET active=1 WHERE name='helper'")
    space.run(env, "sql", f"UPDATE _schedule_retries SET retry_at=unixepoch()-1 WHERE schedule={number}")
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("a fixed cause lets the next pass start the assignment",
          done.returncode == 0 and space.rows("SELECT count(*) FROM _schedule_retries") == [(0,)]
          and space.rows("SELECT due_at,error FROM _schedules WHERE id=?", [number]) == [(due + 3600, None)]
          and len(server.requests) == sent + 1, describe(done))
    child = space.rows("SELECT result FROM _team_tasks")
    row = listed(space, env, number)
    check("the child task ends once with the answer of the model and the schedule waits for the next time",
          child == [("child done",)] and row[1:4] == ["waiting", utc(due + 3600), "3600"], (child, row))
    done = space.run(env, "schedule", "retry", number)
    check("walnut schedule retry on a healthy schedule is refused",
          done.returncode == 1 and "no failed team schedule with that ID" in done.stderr, describe(done))
    done = space.run(env, "team", "schedule", "nobody", "3600", "Check")
    check("walnut team schedule for an unknown agent is refused",
          done.returncode == 1 and done.stderr.strip().endswith("unknown agent"), describe(done))
    space.run(env, "team", "schedule", "helper", "3600", "Check again")
    sent = len(server.requests)
    done = space.run(env, "team", "retire", "helper")
    retired = space.rows("SELECT due_at FROM _schedules WHERE id=3")
    done = space.run(env, "worker", "--once")
    check("walnut team retire closes the schedules of the agent and a pass starts nothing",
          done.returncode == 0 and retired == [(None,)] and len(server.requests) == sent
          and space.rows("SELECT count(*) FROM _team_tasks") == [(1,)] and listed(space, env, 3)[1] == "closed",
          (retired, describe(done)))


def worker_loop(server):
    space, env = open_space(server, "worker", "yes on the second pass")
    section("The worker")
    space.run(env, "schedule", PAST, "Say hello")
    space.run(env, "schedule", PAST, "Say hi")
    space.run(env, "schedule", PAST, "Say yes")
    server.replies.extend([{"text": "hello"}, {"text": "hi"}, {"text": ""}])
    worker = space.start(env, "worker")
    failed = wait(lambda: jobs(space) == [(0, None, 1), (0, None, 1), (1, ERROR, 0)])
    passed = wait(lambda: jobs(space)[2:] == [(1, None, 1)])
    time.sleep(0.3)
    worker.send_signal(signal.SIGINT)
    out, err = worker.communicate(timeout=30)
    check("walnut worker starts the due jobs and prints each answer",
          failed and passed and "Watching scheduled work every 10 seconds" in out
          and out.splitlines()[1:] == ["hello", "hi", "yes on the second pass"]
          and ends(space, 1) == ["hello"] and ends(space, 3) == ["yes on the second pass"],
          f"failed {failed}, passed {passed}, output {out.strip()!r}")
    check("the worker reports a failed pass, stays up and runs the job again on a later pass",
          passed and f"job 3: {ERROR}" in err and err.count("scheduled work failed") == 1
          and failures(space) == [(3, 1, ERROR)], f"error {err.strip()!r}")
    check("Ctrl+C stops the worker", worker.returncode == -signal.SIGINT, f"exit {worker.returncode}")
    sent = len(server.requests)
    done = space.run(env, "worker", "--once")
    check("walnut worker --once on an idle workspace exits with 0 and prints nothing",
          done.returncode == 0 and not done.stdout.strip() and len(server.requests) == sent, describe(done))


def main():
    (HOME / "tmp").mkdir()
    chosen = [part for part in (failing_job, model_error, one_run, retry_then_success, stopped_pass, cancel, queue_chat,
                                invalid_arguments, disabled, team_retries, worker_loop)
              if not sys.argv[2:] or part.__name__ in sys.argv[2:]]
    try:
        with serve() as server:
            for part in chosen:
                try:
                    part(server)
                except Exception as error:
                    check(f"{part.__name__} stopped", False, f"{type(error).__name__}: {error}")
    finally:
        for process in STARTED:
            if process.poll() is None:
                process.kill()
        shutil.rmtree(HOME, ignore_errors=True)
    print(f"\n{sum(RESULTS)}/{len(RESULTS)} checks passed")
    sys.exit(0 if RESULTS and all(RESULTS) else 1)


main()
