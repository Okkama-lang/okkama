#!/usr/bin/env python3
"""A web server under load for a while: does it answer right, how fast, and does it keep memory?

    bench/soak/soak.py [--okkama BIN] [--seconds N] [--clients N] [--mix NAME,...] [--json FILE]

Starts server.ok, warms it up, loads it in windows of equal length and lets it rest. Every answer is checked. For each
window it prints the requests done, the latency (p50, p95, p99), the memory and the open files of the server; after the
run, what the runtime says is alive. A server that keeps something for each request grows from window to window: the run
fails when the last one has a tenth more memory than the first, as it does when an answer is wrong.
macOS has room for 128 connections that wait, so more new clients at once than that are refused by the system.
"""
import argparse, collections, json, multiprocessing, os, random, signal, socket, struct, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
FILE = bytes(random.Random(7).randbytes(200_000))
UPLOAD = bytes(65536)


class Connection:
    def __init__(self, port):
        self.port, self.socket, self.rest, self.closed = port, None, b"", 0

    def open(self):
        if self.socket is None:
            self.socket = socket.create_connection(("127.0.0.1", self.port), timeout=20)
            self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.rest = b""

    def close(self):
        """Three of four closes are resets: a port closed in order stays taken for a minute, and there are not that many."""
        if self.socket is not None:
            self.closed += 1
            if self.closed % 4:
                try: self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                except OSError: pass  # the server has closed it already
            self.socket.close()
            self.socket = None

    def until(self, mark):
        while mark not in self.rest:
            self.more()
        found, self.rest = self.rest.split(mark, 1)
        return found

    def more(self):
        part = self.socket.recv(262144)
        if not part:
            raise ConnectionError("closed early")
        self.rest += part

    def take(self, size):
        while len(self.rest) < size:
            self.more()
        found, self.rest = self.rest[:size], self.rest[size:]
        return found

    def ask(self, method, path, body=b"", kind=None):
        self.open()
        head = f"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{self.port}\r\n"
        if method == "POST":
            head += f"Content-Type: {kind}\r\nContent-Length: {len(body)}\r\n"
        self.socket.sendall(head.encode() + b"\r\n" + body)
        lines = self.until(b"\r\n\r\n").decode("latin-1").split("\r\n")
        fields = dict(line.lower().split(": ", 1) for line in lines[1:])
        if fields.get("transfer-encoding") == "chunked":
            content = b""
            while size := int(self.until(b"\r\n"), 16):
                content += self.take(size)
                self.take(2)
            self.take(2)
        else:
            content = self.take(int(fields.get("content-length", 0)))
        if fields.get("connection") == "close":
            self.close()
        return int(lines[0].split()[1]), content


def expect(found, status, content=None):
    assert found[0] == status and (content is None or found[1] == content), (found[0], found[1][:200])


def plain(c, n): expect(c.ask("GET", "/plain"), 200, b"hello")
def made(c, n): expect(c.ask("GET", "/json?n=50"), 200, b'{"size":50,"last":2401}')
def count(c, n): expect(c.ask("GET", f"/count/key{n % 1000}"), 200)
def form(c, n): expect(c.ask("POST", "/form", b"name=ada&message=" + b"x" * 500, "application/x-www-form-urlencoded"), 200, b"ada500")
def upload(c, n): expect(c.ask("POST", "/upload", UPLOAD, "application/octet-stream"), 200, b"65536")
def file(c, n): expect(c.ask("GET", "/files/data.bin"), 200, FILE)
def slow(c, n): expect(c.ask("GET", "/slow"), 200, b"late")
def missing(c, n): expect(c.ask("GET", f"/nothing/{n}"), 404)
def fail(c, n): expect(c.ask("GET", "/fail"), 500)


def events(c, n):
    found = c.ask("GET", "/events?n=8")
    expect(found, 200)
    assert found[1].count(b"data: ") == 8, found[1]


def left(c, n):
    """A client that leaves a stream of events that would go on."""
    c.close()
    c.open()
    c.socket.sendall(b"GET /events?n=1000000 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
    c.until(b"data: 2")
    c.close()


def fresh(c, n):
    c.close()
    plain(c, n)


def cut(c, n):
    """A client that goes away: in the middle of its request, or of the answer."""
    c.close()
    c.open()
    if n % 2:
        c.socket.sendall(b"POST /upload HTTP/1.1\r\nHost: x\r\nContent-Type: application/octet-stream\r\nContent-Length: 65536\r\n\r\n" + b"x" * 1000)
    else:
        c.socket.sendall(b"GET /files/data.bin HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        c.socket.recv(1000)
    c.close()


KINDS = dict(plain=plain, json=made, count=count, form=form, upload=upload, file=file, slow=slow, missing=missing, fail=fail,
             events=events, left=left, fresh=fresh, cut=cut)


def client(port, names, seed, stop, results):
    picks, connection, times, errors, n = random.Random(seed), Connection(port), [], [], seed
    while (now := time.monotonic()) < stop:
        name, n = picks.choice(names), n + 1
        try:
            KINDS[name](connection, n)
        except Exception as error:
            errors.append(f"{name}: {type(error).__name__}: {error}")
            connection.close()
        times.append((name, time.monotonic() - now))
    connection.close()
    results.put((times, errors))


def memory(pid):
    return int(subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout or 0) / 1024


def files(pid):
    if os.path.isdir(f"/proc/{pid}/fd"):
        return len(os.listdir(f"/proc/{pid}/fd"))
    return max(0, len(subprocess.run(["lsof", "-nP", "-p", str(pid)], capture_output=True, text=True).stdout.splitlines()) - 1)


def load(port, names, clients, seconds, seed):
    results, stop = multiprocessing.Queue(), time.monotonic() + seconds
    running = [multiprocessing.Process(target=client, args=(port, names, seed * 1000 + i, stop, results)) for i in range(clients)]
    for process in running: process.start()
    found = [results.get(timeout=seconds + 60) for _ in running]
    for process in running: process.join()
    return [t for times, _ in found for t in times], [e for _, errors in found for e in errors]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--okkama", default=os.path.join(ROOT, "okkama-rs/target/release/okkama"))
    parser.add_argument("--seconds", type=float, default=6, help="of each window")
    parser.add_argument("--windows", type=int, default=5)
    parser.add_argument("--clients", type=int, default=8)
    parser.add_argument("--mix", default=",".join(KINDS))
    parser.add_argument("--json")
    args = parser.parse_args()
    names = args.mix.split(",")
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    bad = 0
    with tempfile.TemporaryDirectory() as directory:
        with open(os.path.join(directory, "data.bin"), "wb") as sink: sink.write(FILE)
        log = open(os.path.join(directory, "stderr"), "w+")
        env = dict(os.environ, PORT=str(port), FILES=directory, SPARROW_CORE_STATS="1", OKKAMA_STDLIB_DIR=os.path.join(ROOT, "std"))
        server = subprocess.Popen([args.okkama, "run", os.path.join(HERE, "server.ok")], env=env, stderr=log)
        try:
            for _ in range(200):
                try: socket.create_connection(("127.0.0.1", port)).close(); break
                except OSError: time.sleep(0.05)
            rows = []
            for window in range(args.windows + 1):
                times, errors = load(port, names, args.clients, args.seconds if window else 2, window + 1)
                taken = sorted(t for _, t in times)
                at = lambda share: taken[int(share * (len(taken) - 1))] * 1000
                row = dict(window=window, requests=len(times), errors=len(errors), p50=at(.5), p95=at(.95), p99=at(.99), rss=memory(server.pid), files=files(server.pid))
                rows.append(row)
                bad += len(errors)
                print(f"{'warm' if not window else window:>4} {row['requests']:>8} requests {len(errors):>4} wrong  p50 {row['p50']:6.2f}  p95 {row['p95']:6.2f}  p99 {row['p99']:6.2f} ms  {row['rss']:7.1f} MiB {row['files']:>4} files", flush=True)
                for text, times_seen in collections.Counter(errors).most_common(5): print(f"       {times_seen} × {text}")
            time.sleep(3)
            rest = dict(rss=memory(server.pid), files=files(server.pid))
            print(f"rest {rest['rss']:.1f} MiB {rest['files']} files")
        finally:
            server.send_signal(signal.SIGTERM)
            try: status = server.wait(timeout=30)
            except subprocess.TimeoutExpired: server.kill(); status = "killed"
        log.seek(0)
        stats = {}
        for line in log:
            number, _, name = line.strip().partition(" ")
            if number.isdigit(): stats[name] = int(number)
            elif line.strip(): print("server:", line.rstrip())
        for name in stats:
            kept = name.startswith("live after the last collection ") and name.endswith(", count") and stats[name] > 200
            if kept or name in ("heap live bytes, mean after collection", "collections", "collection, microseconds", "heap pages, peak bytes"):
                print(f"{stats[name]:>14} {name}")
        print("exit", status)
        grown = args.windows > 1 and rows[-1]["rss"] > rows[1]["rss"] * 1.1
        if grown: print(f"memory has grown from {rows[1]['rss']:.1f} to {rows[-1]['rss']:.1f} MiB")
    if args.json:
        with open(args.json, "w") as sink: json.dump(dict(mix=names, clients=args.clients, seconds=args.seconds, rows=rows, rest=rest, stats=stats), sink, indent=1)
    sys.exit(bool(bad) or grown or status != 0)


if __name__ == "__main__":
    main()
