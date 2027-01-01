"""Talk to an Okkama program under a pseudo-terminal (#1846).

    python3 talk.py <okkama> <program.ok>

Types an answer after each prompt of terminal/talk.ok and prints what the
terminal showed, with ESC for the escape character. Exit 0 when that is what is
expected, the secret was not shown, and the terminal is as it was before.
"""
import fcntl
import os
import pty
import select
import struct
import sys
import termios
import time

okkama, program = sys.argv[1:3]
TYPED = [("Name: ", "Ada\n"), ("Password: ", "s3cret\n"), ("Long: ", "abcd\n"), ("Key: ", "xyz"), ("End: ", "\x04")]
EXPECTED = (
    "ESC[1;33mcarefulESC[0m\n"
    "typed true, shown true\n"
    "size 90 by 30\n"
    "Name: Ada\n"
    "Password: \n"
    "hello Ada, your password has 6 letters\n"
    "Long: abcd\n"
    "over 3, then abcd\n"
    "another Terminal of this program uses it\n"
    "Key: key 120 and 2 more\n"
    "ESC[?1049hESC[?25lESC[2JESC[1;1HdrawnESC[JEnd: the endESC[?25hESC[?1049l"
)

pid, master = pty.fork()
if pid == 0:
    for name in ("NO_COLOR", "COLORTERM", "COLUMNS", "LINES"):
        os.environ.pop(name, None)
    os.environ["TERM"] = "xterm-256color"
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 90, 0, 0))
    # The mode of the terminal before the program and after it.
    command = 'stty -g; "$0" run "$1"; code=$?; echo; stty -g; exit $code'
    os.execv("/bin/sh", ["/bin/sh", "-c", command, okkama, program])
shown, asked, status = b"", 0, None
deadline = time.monotonic() + 30
while time.monotonic() < deadline:
    if select.select([master], [], [], 0.05)[0]:
        try:
            chunk = os.read(master, 4096)
        except OSError:
            chunk = b""
        if not chunk:
            break
        shown += chunk
        text = shown.decode("utf-8", "replace")
        if asked < len(TYPED) and TYPED[asked][0] in text:
            # The program asks before it sets the mode of a secret or a key.
            time.sleep(0.1)
            os.write(master, TYPED[asked][1].encode())
            asked += 1
    elif status is not None:
        break
    else:
        done, exited = os.waitpid(pid, os.WNOHANG)
        status = exited if done else None
if status is None:
    if time.monotonic() >= deadline:
        os.kill(pid, 9)
    _, status = os.waitpid(pid, 0)
text = shown.decode("utf-8", "replace").replace("\r\n", "\n").replace("\x1b", "ESC")
# A terminal may echo the key that ends the input.
text = text.replace("^D\b\b", "")
sys.stdout.write(text)
before, _, text = text.partition("\n")
text, _, after = text.rstrip("\n").rpartition("\n")
if os.waitstatus_to_exitcode(status) != 0 or text != EXPECTED or after != before:
    sys.stderr.write("status %s, mode kept %s, expected:\n%s\n" % (status, after == before, EXPECTED))
    sys.exit(1)
