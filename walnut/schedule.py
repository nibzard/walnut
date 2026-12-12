from dataclasses import dataclass
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo


def parse_due(value):
    instant = datetime.fromisoformat(value)
    if instant.utcoffset() is None:
        raise ValueError("the due time must include a UTC offset")
    return int(instant.timestamp())


@dataclass(frozen=True)
class Schedule:
    due_at: int
    prompt: str
    repeat_seconds: int | None = None
    cadence: str | None = None
    zone: str | None = None
    wall: str | None = None

    def __post_init__(self):
        if not self.prompt.strip():
            raise ValueError("the prompt must contain text")
        if self.repeat_seconds is not None and self.repeat_seconds <= 0:
            raise ValueError("the interval must be positive")

    def occurrence(self, now):
        if self.cadence:
            day_count = 1 if self.cadence == "daily" else 7
            zone = ZoneInfo(self.zone)
            anchor = datetime.fromisoformat(self.wall)
            today = datetime.fromtimestamp(now, zone).date()
            steps = max(0, (today - anchor.date()).days // day_count)
            due = calendar_time(anchor + timedelta(days=steps * day_count), zone)
            if due > now:
                steps -= 1
                due = calendar_time(anchor + timedelta(days=steps * day_count), zone)
            return due, calendar_time(anchor + timedelta(days=(steps + 1) * day_count), zone)
        if self.repeat_seconds is None:
            return self.due_at, None
        due = now - (now - self.due_at) % self.repeat_seconds
        return due, due + self.repeat_seconds


def calendar_time(wall, zone):
    return int(wall.replace(tzinfo=zone).timestamp())


def calendar_schedule(value, prompt, cadence, zone_name):
    zone = ZoneInfo(zone_name)
    wall = datetime.fromisoformat(value)
    if wall.utcoffset() is not None:
        raise ValueError("use local wall time without a UTC offset with --calendar")
    return Schedule(calendar_time(wall, zone), prompt, cadence=cadence, zone=zone_name, wall=wall.isoformat())
