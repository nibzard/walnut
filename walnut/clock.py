from datetime import datetime, timedelta, timezone
import os
from pathlib import Path
import re
import time


def local_stamp(at):
    return datetime.fromtimestamp(at).astimezone().isoformat(timespec="seconds")


def clock_text(requested=None):
    now = time.time()
    local = datetime.fromtimestamp(now).astimezone()
    utc = datetime.fromtimestamp(now, timezone.utc)
    zone = os.environ.get("TZ") or str(Path("/etc/localtime").resolve()).partition("/zoneinfo/")[2]
    label = local.tzname()
    if zone and re.fullmatch(r"[A-Za-z0-9_+-]+(?:/[A-Za-z0-9_+-]+)+", zone):
        label = f"{zone} ({label})"
    text = f"Local time {local:%A} {local_stamp(now)} {label} · UTC {utc:%Y-%m-%d %H:%M:%S} · Unix {int(now)}"
    if requested is not None:
        text += f"\nRequest received {local_stamp(requested)} · elapsed {int(now - requested)} seconds"
    return text


def recall_window(text, at):
    match = re.search(r"\b(today|yesterday|last week)\b", text, re.I)
    if not match:
        return None
    day = datetime.fromtimestamp(at).date()
    period = match[0].lower()
    if period == "last week":
        end = day - timedelta(days=day.weekday())
        start = end - timedelta(days=7)
    else:
        start = day - timedelta(days=period == "yesterday")
        end = start + timedelta(days=1)
    return tuple(datetime.combine(d, datetime.min.time()).timestamp() for d in (start, end))
