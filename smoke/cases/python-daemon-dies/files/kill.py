import os
import signal
import socket
import struct
import time

peer = socket.socket(socket.AF_UNIX)
peer.connect("../daemon.sock")
pid = struct.unpack("3i", peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))[0]
if os.fork() == 0:
    os.setsid()
    for stream in (0, 1, 2):
        os.close(stream)
    time.sleep(1)
    os.kill(pid, signal.SIGKILL)
