#!/usr/bin/env python3
"""The language server of a packaged Okkama CLI, driven as the VS Code extension drives it (#1398).

    tools/vscode/lsp-smoke.py [--expect-version X.Y.Z] -- COMMAND...

Starts `COMMAND lsp` (COMMAND is the okkama executable, possibly behind a wrapper such as `arch -x86_64`) with the
extension's initialization options and no OKKAMA_STDLIB_DIR, so the installation must find its own std, as when
VS Code starts it. Checks: the capabilities the extension's README promises; serverInfo's version (the packaged
binary is the one under test); diagnostics on open (a type error, std's import resolved, no `missing-docs`
warning, #1382); hover, document symbols and formatting answers; shutdown and exit with status 0.
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

PROGRAM = """module app;

import "io/stdout" take Stdout;

object Box {
    Box() {}
    size() is int { 1; }
}

main() is int {
    let out = Stdout();
    let _wrong is int = "text";
    out <- "size" <- endl;
    0;
}
"""
WRONG_LINE = 11  # `let _wrong is int = "text";`, 0-based
HOVER = (10, PROGRAM.splitlines()[10].index("Stdout"))
CAPABILITIES = ["hoverProvider", "definitionProvider", "completionProvider", "signatureHelpProvider",
                "documentSymbolProvider", "referencesProvider", "renameProvider", "documentFormattingProvider"]


class Server:
    def __init__(self, command, cwd):
        env = {k: v for k, v in os.environ.items() if k not in ("OKKAMA_STDLIB_DIR", "OKKAMA_IMPORT_DIRS")}
        self.process = subprocess.Popen(command + ["lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.PIPE, cwd=cwd, env=env)
        self.next_id = 0
        self.notifications = []

    def send(self, message):
        body = json.dumps(dict(message, jsonrpc="2.0")).encode()
        self.process.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.process.stdin.flush()

    def receive(self):
        length = None
        while True:
            line = self.process.stdout.readline()
            if not line:
                raise SystemExit(f"lsp-smoke: the server closed its output; stderr: {self.stderr()}")
            line = line.strip()
            if not line:
                break
            name, _, value = line.partition(b":")
            if name.lower() == b"content-length":
                length = int(value)
        return json.loads(self.process.stdout.read(length))

    def request(self, method, params):
        self.next_id += 1
        self.send({"id": self.next_id, "method": method, "params": params})
        while True:
            message = self.receive()
            if message.get("id") == self.next_id and "method" not in message:
                if "error" in message:
                    raise SystemExit(f"lsp-smoke: {method} failed: {message['error']}")
                return message.get("result")
            if "method" in message:
                self.notifications.append(message)

    def notify(self, method, params):
        self.send({"method": method, "params": params})

    def stderr(self):
        try:
            return self.process.stderr.read().decode(errors="replace")[-2000:]
        except Exception:  # noqa: BLE001 - best effort for the message
            return ""


def run(command, expect_version):
    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        path = root / "app.ok"
        path.write_text(PROGRAM, encoding="utf-8")
        uri = path.as_uri()
        server = Server(command, root)
        # A hung server fails the step instead of the job's timeout.
        watchdog = threading.Timer(120, server.process.kill)
        watchdog.start()
        try:
            init = server.request("initialize", {
                "processId": os.getpid(), "rootUri": root.as_uri(), "capabilities": {},
                "workspaceFolders": [{"uri": root.as_uri(), "name": "smoke"}],
                "initializationOptions": {"stdlibPath": "", "importDirs": []},
            })
            capabilities = init.get("capabilities", {})
            for name in CAPABILITIES:
                if not capabilities.get(name):
                    failures.append(f"capability {name} missing")
            version = (init.get("serverInfo") or {}).get("version")
            print(f"lsp-smoke: server {(init.get('serverInfo') or {}).get('name')} {version}")
            if expect_version and version != expect_version:
                failures.append(f"server version {version}, expected {expect_version}")
            server.notify("initialized", {})
            server.notify("textDocument/didOpen", {"textDocument": {
                "uri": uri, "languageId": "okkama", "version": 1, "text": PROGRAM}})
            symbols = server.request("textDocument/documentSymbol", {"textDocument": {"uri": uri}}) or []
            names = {symbol.get("name") for symbol in symbols}
            for name in ("Box", "main"):
                if name not in names:
                    failures.append(f"document symbols lack {name}: {sorted(names)}")
            published = [n for n in server.notifications if n.get("method") == "textDocument/publishDiagnostics"
                         and n["params"]["uri"] == uri]
            if not published:
                failures.append("no diagnostics published for the opened file")
            else:
                diagnostics = published[-1]["params"]["diagnostics"]
                for d in diagnostics:
                    print(f"lsp-smoke: diagnostic line {d['range']['start']['line'] + 1} "
                          f"severity {d.get('severity')} {d.get('code', '')}: {d['message']}")
                if not any(d["range"]["start"]["line"] == WRONG_LINE and d.get("severity") == 1
                           for d in diagnostics):
                    failures.append(f"no error on line {WRONG_LINE + 1} (string assigned to int)")
                if any(d.get("code") == "missing-docs" for d in diagnostics):
                    failures.append("a missing-docs warning is published (#1382)")
                if any(d["range"]["start"]["line"] == 2 for d in diagnostics):
                    failures.append("the std import is not resolved: is std installed with the binary?")
            hover = server.request("textDocument/hover", {"textDocument": {"uri": uri},
                                                          "position": {"line": HOVER[0], "character": HOVER[1]}})
            if not hover or not hover.get("contents"):
                failures.append(f"no hover for Stdout: {hover}")
            edits = server.request("textDocument/formatting", {"textDocument": {"uri": uri},
                                                               "options": {"tabSize": 4, "insertSpaces": True}})
            if edits is not None and not isinstance(edits, list):
                failures.append(f"formatting answered {edits!r}")
            server.request("shutdown", None)
            server.notify("exit", None)
            server.process.stdin.close()
            code = server.process.wait(timeout=30)
            if code != 0:
                failures.append(f"the server exited with {code}; stderr: {server.stderr()}")
        finally:
            watchdog.cancel()
            if server.process.poll() is None:
                server.process.kill()
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--expect-version")
    parser.add_argument("command", nargs="+")
    args = parser.parse_args()
    # The server runs in a temporary directory: a relative path to the executable is made absolute first.
    command = [str(Path(arg).resolve()) if "/" in arg and Path(arg).exists() else arg for arg in args.command]
    failures = run(command, args.expect_version)
    for failure in failures:
        print(f"lsp-smoke: {failure}", file=sys.stderr)
    if failures:
        return 1
    print("lsp-smoke: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
