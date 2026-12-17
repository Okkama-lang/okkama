#!/usr/bin/env python3
"""Sparrow's JIT against its interpreter on programs without expectations (#1123).

    okkama-rs/tools/engines/differ.py run [--okkama BIN] [--jobs N] [--cage] [--timeout S] [PATH ...]
    okkama-rs/tools/engines/differ.py ocs RESULTS.jsonl
    okkama-rs/tools/engines/differ.py check

`run` builds every program once (`okkama build`), runs the SPB with `okkama exec` on the JIT and with
SPARROW_CORE_INTERPRET=1, and compares standard output, standard error and the exit status byte for byte. PATH
is a file or a directory of .ok files; the default is examples/ without its archive. A difference is a defect
unless a line of interp-exceptions.txt (next to this file) explains it; the summary names each exception used.
A program that does not end within --timeout fails (TIMEOUT, #1450): two timeouts compare nothing. A program that
runs until it is stopped is listed in SERVERS with a URL: it answers one request and is stopped with Ctrl+C's
signal, and the answer, its output and its status are compared; one that ends by itself fails (ENDED: its port is
taken, or the list is stale).
`ocs` reads the results of a conformance run on the interpreter (`--adapter-env SPARROW_CORE_INTERPRET=1`): the
interpreter runs every program (#1122), so a case that did not pass is unexplained. `check` validates the
exceptions file. Exit status 0 when nothing is unexplained; `run` also fails when no program built (#1144), so a
broken build cannot pass.

The same exceptions serve tools/t/run.py's interpreter configurations (`load`, `excepted`) and the fuzz exec
target's differential mode (okkama-rs/fuzz/fuzz_targets/support/linking.rs reads the file at build time, #1144).
"""
import argparse
import concurrent.futures
import fnmatch
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
EXCEPTIONS = os.path.join(HERE, "interp-exceptions.txt")
OKKAMA = os.path.join(ROOT, "okkama-rs", "target", "release", "okkama")
CAGE = os.path.join(ROOT, "okkama-rs", "tools", "new-runtime", "caged.py")
KINDS = ("both", "either", "jit", "path")
# Programs that run until they are stopped, relative to the repository root, and a request to each (#1450).
SERVERS = {"examples/web/hello.ok": "http://127.0.0.1:8080/?name=Sparrow"}
SETTLING = 0.5  # seconds a server must outlive its answer: one whose port is taken ends instead
STOPPING = 30  # seconds it has to end after the signal
TIMEOUT = "timeout"  # the status of a run that did not end
ENDED = "ended"  # the status of a server that ended before it was stopped
FAILING = ("DIFFERS", "TIMEOUT", "ENDED")  # the verdicts that fail `run`


def load(path=EXCEPTIONS):
    """The exceptions: (kind, text, reason) in file order. A malformed line is an error."""
    rules = []
    for number, line in enumerate(open(path, encoding="utf-8"), 1):
        line = line.rstrip("\n")
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        parts = re.split(r"\t+| {2,}", line.strip(), maxsplit=1)
        if len(parts) != 2 or ":" not in parts[0]:
            raise ValueError(f"{path}:{number}: expected `SELECTOR  REASON`")
        kind, text = parts[0].split(":", 1)
        reason = parts[1].strip()
        if kind not in KINDS or not text:
            raise ValueError(f"{path}:{number}: unknown selector `{parts[0]}` (kinds: {', '.join(KINDS)})")
        if not re.search(r"#\d+|6\.3", reason):
            raise ValueError(f"{path}:{number}: the reason names no ticket (#NNNN) or design section (6.3)")
        rules.append((kind, text, reason))
    return rules


def excepted(rules, path, jit, interp):
    """The reason a difference between two runs is allowed, or None. `jit` and `interp` are
    (exit status, output); `jit` may be None when only the interpreter ran (then only a path explains)."""
    relative = os.path.relpath(os.path.abspath(path), ROOT) if path else ""
    for kind, text, reason in rules:
        if kind == "path" and fnmatch.fnmatch(relative, text):
            return reason
        if jit is None:
            continue
        if kind == "jit" and text in jit[1]:
            return reason
        if kind == "both" and text in jit[1] and text in interp[1] and jit[0] == interp[0]:
            return reason
        if kind == "either" and (text in jit[1] or text in interp[1]):
            return reason
    return None


def programs(paths):
    found = []
    for path in paths:
        path = os.path.abspath(path)
        if os.path.isdir(path):
            for directory, names, files in os.walk(path):
                names[:] = sorted(name for name in names if name != "archive")
                found += [os.path.join(directory, name) for name in sorted(files) if name.endswith(".ok")]
        else:
            found.append(path)
    return found


def environment(interpret):
    env = dict(os.environ)
    env.setdefault("OKKAMA_STDLIB_DIR", os.path.join(ROOT, "std"))
    env.pop("SPARROW_CORE_INTERPRET", None)
    if interpret:
        env["SPARROW_CORE_INTERPRET"] = "1"
    return env


def execute(args, spb, cwd, interpret):
    """(status, stdout, stderr) of a program that ends."""
    command, timeout = [args.okkama, "exec", spb], args.timeout
    if args.cage:
        command = [sys.executable, CAGE, "--cpu-seconds", str(args.timeout), "--timeout", str(args.timeout + 30),
                   "--memory-mb", "2048", "--writable", cwd, "--"] + command
        timeout += 60
    try:
        p = subprocess.run(command, cwd=cwd, env=environment(interpret), capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return (TIMEOUT, b"", b"")
    if args.cage and b"caged: wall-clock timeout" in p.stderr:
        return (TIMEOUT, p.stdout, p.stderr)
    return (p.returncode, p.stdout, p.stderr)


def request(url):
    """The answer to a GET, its status line's code first, or None when nothing answers."""
    try:
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(url, timeout=10) as reply:
            return b"%d " % reply.status + reply.read()
    except urllib.error.HTTPError as error:
        return b"%d " % error.code + error.read()
    except OSError:
        return None


def serve(command, url, cwd, env, timeout):
    """(status, answer + stdout, stderr) of a program that runs until it is stopped: it answers one request and gets
    SIGINT. TIMEOUT when it does not answer in `timeout` seconds or does not stop, ENDED when it ends first."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        p = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=err)
        answer, status = None, TIMEOUT
        try:
            deadline = time.monotonic() + timeout
            while p.poll() is None and answer is None and time.monotonic() < deadline:
                answer = request(url)
                time.sleep(0.05 if answer is None else SETTLING)
            if p.poll() is not None:
                status = ENDED
            elif answer is not None:
                p.send_signal(signal.SIGINT)
                status = p.wait(STOPPING)
        except subprocess.TimeoutExpired:
            pass
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
        out.seek(0)
        err.seek(0)
        return (status, (answer or b"") + out.read(), err.read())


def verdict(path, jit, interp, rules):
    """(verdict, detail) of one program's two runs. A run that did not finish is never `same`, and no exception
    explains it."""
    for status, name in ((TIMEOUT, "TIMEOUT"), (ENDED, "ENDED")):
        engines = [engine for engine, run in (("JIT", jit), ("interpreter", interp)) if run[0] == status]
        if engines:
            run = jit if jit[0] == status else interp
            return name, "on the " + " and the ".join(engines) + ": " + tail(run)
    if jit == interp:
        return "same", None
    text = lambda run: (run[0], (run[1] + run[2]).decode("utf-8", "replace"))
    reason = excepted(rules, path, text(jit), text(interp))
    if reason:
        return "excepted", reason
    return "DIFFERS", f"exit {jit[0]} / {interp[0]}; " + tail(interp)


def tail(run):
    return (run[2] or run[1]).decode("utf-8", "replace").strip()[-200:]


def compare(path, args, rules):
    cwd = os.path.dirname(path)
    server = SERVERS.get(os.path.relpath(path, ROOT).replace(os.sep, "/"))
    if server and args.cage:
        return path, "uncaged", None  # the cage has no network
    with tempfile.TemporaryDirectory() as scratch:
        spb = os.path.join(scratch, "program.spb")
        built = subprocess.run([args.okkama, "build", path, "-o", spb], cwd=cwd, env=environment(False), capture_output=True)
        if built.returncode != 0:
            return path, "unbuilt", None
        if server:
            jit, interp = (serve([args.okkama, "exec", spb], server, cwd, environment(interpret), args.timeout) for interpret in (False, True))
        else:
            jit, interp = (execute(args, spb, cwd, interpret) for interpret in (False, True))
    return (path, *verdict(path, jit, interp, rules))


def run(args):
    rules = load()
    paths = programs(args.paths or [os.path.join(ROOT, "examples")])
    counts, reasons = {}, {}
    # Programs of one directory run one after another: some write files next to themselves (examples/fs).
    groups = {}
    for path in paths:
        groups.setdefault(os.path.dirname(path), []).append(path)
    serial = lambda group: [compare(path, args, rules) for path in group]
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        results = [result for group in pool.map(serial, groups.values()) for result in group]
        for path, outcome, detail in results:
            counts[outcome] = counts.get(outcome, 0) + 1
            name = os.path.relpath(path, ROOT)
            if outcome == "excepted":
                reasons.setdefault(detail, []).append(name)
            elif outcome in FAILING:
                print(f"{outcome} {name}: {detail}")
    for reason, names in reasons.items():
        print(f"excepted {len(names):4}  {reason}\n         {', '.join(names[:4])}{', ...' if len(names) > 4 else ''}")
    print(f"Programs={len(paths)}, " + ", ".join(f"{key}={value}" for key, value in sorted(counts.items())))
    return status(counts)


def status(counts):
    """`run`'s exit status from its verdict counts: 1 when a program differs or did not finish as it should (#1450),
    or when nothing was compared (an empty or broken build must not pass, #1144)."""
    if any(counts.get(outcome) for outcome in FAILING):
        return 1
    if not any(count for outcome, count in counts.items() if outcome not in ("unbuilt", "uncaged")):
        print("no program built: nothing was compared", file=sys.stderr)
        return 1
    return 0


def ocs(args):
    """The cases of an interpreter conformance run that did not pass, explained or not."""
    rules = load()
    explained, unexplained = {}, []
    for line in open(args.results, encoding="utf-8"):
        result = json.loads(line)
        if result.get("status") == "PASS":
            continue
        response = result.get("response") or {}
        failure = response.get("failure") or {}
        output = "\n".join(filter(None, [result.get("stderr_text"), result.get("stdout_text"), failure.get("raw"), failure.get("message")]))
        reason = excepted(rules, None, None, (None, output))
        if reason:
            explained.setdefault(reason, []).append(result["id"])
        else:
            unexplained.append((result["id"], result.get("status"), output.strip().splitlines()[-1:] or [""]))
    for reason, ids in explained.items():
        print(f"excepted {len(ids):4}  {reason}\n         {', '.join(ids[:4])}{', ...' if len(ids) > 4 else ''}")
    for case, status, last in unexplained:
        print(f"UNEXPLAINED {case} {status}: {last[0][:200]}")
    print(f"not passed: {sum(map(len, explained.values())) + len(unexplained)}, unexplained: {len(unexplained)}")
    return 1 if unexplained else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    runner = sub.add_parser("run")
    runner.add_argument("paths", nargs="*")
    runner.add_argument("--okkama", default=os.environ.get("OKKAMA", OKKAMA))
    runner.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    runner.add_argument("--timeout", type=int, default=120)
    runner.add_argument("--cage", action="store_true")
    results = sub.add_parser("ocs")
    results.add_argument("results")
    sub.add_parser("check")
    args = parser.parse_args()
    if args.command == "check":
        print(f"{len(load())} exceptions")
        return 0
    if args.command == "ocs":
        return ocs(args)
    args.okkama = os.path.abspath(args.okkama)
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
