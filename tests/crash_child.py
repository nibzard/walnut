"""Run a turn and die at a chosen point, as a kill -9 would: python crash_child.py DB SESSION POINT NTH SCRIPT_JSON."""
import json
import os
import sys

sys.path[:0] = [os.path.dirname(__file__), os.path.dirname(os.path.dirname(__file__))]
from fake import Fake  # noqa: E402

from walnut.agent import Agent  # noqa: E402
from walnut.db import Store  # noqa: E402

db, session, point, nth, script = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), json.loads(sys.argv[5])
seen = {"n": 0}


def hook(p):
    if p == point:
        seen["n"] += 1
        if seen["n"] == nth:
            os._exit(9)


Agent(Store(db), session, api=Fake(script), say=lambda s: None, hook=hook).ask("add the notes")
print("finished without crashing")
