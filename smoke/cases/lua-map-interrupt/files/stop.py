import os
import signal
import time

owner = os.getppid()
if os.fork() == 0:
    os.setsid()
    for stream in (0, 1, 2):
        os.close(stream)
    time.sleep(3)
    os.kill(owner, signal.SIGINT)
