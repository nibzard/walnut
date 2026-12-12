import json
import os
import sys

from fake import Fake

from walnut.agent import Agent
from walnut.db import Store

db, session, point, nth, script = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), json.loads(sys.argv[5])
seen = {"n": 0}


def crash_point(p):
    if p == point:
        seen["n"] += 1
        if seen["n"] == nth:
            os._exit(9)


Agent(Store(db), session, api=Fake(script), say=lambda s: None, crash_point=crash_point).ask("add the notes")
print("finished without crashing")
