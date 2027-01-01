"""Announces a loopback port that refuses connections.

The port lies below the ranges Linux and macOS hand out for port 0 and for outgoing connections, so no server of a
case that runs beside this one is given it. It is not held: macOS lets a connection to a bound port that does not
listen wait instead of refusing it."""
import random
import socket
import time


def closed_port():
    while True:
        port = random.randrange(20000, 30000)
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
            try:
                s.bind(("127.0.0.1", port))
            except OSError:
                continue  # somebody has it
            return port


print("READY port=%d" % closed_port(), flush=True)
while True:
    time.sleep(3600)
