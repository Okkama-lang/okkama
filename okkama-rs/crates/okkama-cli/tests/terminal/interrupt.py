"""Interrupt programs in the terminal debugger under a pseudo-terminal (#1875).

    python3 interrupt.py <okkama>

Types commands and Ctrl-C to `okkama debug` for waits.ok and blocked.ok of the current directory, each when the terminal shows what
it waits for. Exit 0 when everything came and the debugger ended with the status it should.
"""
import fcntl
import os
import pty
import re
import select
import struct
import sys
import termios
import time

OKKAMA = sys.argv[1]
CTRL_C = "\x03"
# The same, once the program is in the call that reads the pipe.
BLOCKED = "blocked"
PROMPT = r"\(debug\) "
# What the terminal shows, as a pattern, and then what is typed.
SESSIONS = [
    # At the prompt the line is dropped. A program that waits is paused, or one that is about to.
    ("waits.ok", [(PROMPT, "fly" + CTRL_C), (PROMPT, "c\r"), ("waits\r\n", CTRL_C), (r"The program waits for|main, waits\.ok:6", ""), (PROMPT, "where\r"), (r"> \d main", ""), (PROMPT, "q\r")], 0),
    # A program in a call that cannot be interrupted is ended by the second, and can be started again.
    ("blocked.ok", [(PROMPT, "c\r"), ("blocked\r\n", BLOCKED), ("Ctrl-C ends the program.", CTRL_C), ("The program was ended.", ""), (PROMPT, "r\r"), ("blocked.ok:5", ""), (PROMPT, "q\r")], 0),
    ("blocked.ok", [(PROMPT, "c\r"), ("blocked\r\n", BLOCKED), ("Ctrl-C ends the program.", CTRL_C), ("The program was ended.", ""), (PROMPT, "q\r")], 130),
]


def fail(pid, what, shown):
    os.kill(pid, 9)
    os.waitpid(pid, 0)
    sys.exit("%s, after:\n%s" % (what, shown))


writers = []


def writer(deadline):
    """The other end of the pipe: it opens when the program has opened its own, which then waits for a text."""
    while True:
        try:
            return os.open("pipe", os.O_WRONLY | os.O_NONBLOCK)
        except OSError:
            if time.monotonic() > deadline:
                raise
            time.sleep(0.01)


def talk(program, steps, status):
    pid, master = pty.fork()
    if pid == 0:
        os.environ["TERM"] = "xterm-256color"
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 200, 0, 0))
        os.execv(OKKAMA, [OKKAMA, "debug", program])
    shown, seen, deadline = "", 0, time.monotonic() + 30
    steps = list(steps)
    while True:
        while steps and (found := re.compile(steps[0][0]).search(shown, seen)):
            _, typed = steps.pop(0)
            seen = found.end()
            if typed == BLOCKED:
                writers.append(writer(deadline))
                typed = CTRL_C
            if typed:
                # What is shown now belongs to what was typed before.
                os.write(master, typed.encode())
        if time.monotonic() > deadline:
            fail(pid, "%s: nothing more came; awaited %r" % (program, steps[:1]), shown)
        if not select.select([master], [], [], 0.05)[0]:
            continue
        try:
            chunk = os.read(master, 4096)
        except OSError:
            break
        if not chunk:
            break
        shown += re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", chunk.decode("utf-8", "replace"))
    _, ended = os.waitpid(pid, 0)
    if steps or os.waitstatus_to_exitcode(ended) != status or "fly`" in shown:
        sys.exit("%s ended with %d, awaited %r, after:\n%s" % (program, os.waitstatus_to_exitcode(ended), steps[:1], shown))


for session in SESSIONS:
    talk(*session)
