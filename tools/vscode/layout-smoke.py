#!/usr/bin/env python3
"""Check compact layouts through the CLI and VS Code's formatting request (#1812).

    python3 tools/vscode/layout-smoke.py [--shows] -- COMMAND...

Use --shows with the 0.13 view syntax. COMMAND may include a wrapper.
"""
import argparse
import difflib
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import threading

HERE = Path(__file__).resolve().parent
Server = runpy.run_path(str(HERE / "lsp-smoke.py"))["Server"]


def fixture(name, shows):
    text = (HERE / "fixtures" / name).read_text(encoding="utf-8")
    return text.replace("cap Summary", "shows Summary") if shows else text


def editor(command, path, source, expected):
    server = Server(command, path.parent)
    timer = threading.Timer(60, server.process.kill)
    timer.start()
    try:
        server.request("initialize", {
            "processId": os.getpid(), "rootUri": path.parent.as_uri(), "capabilities": {},
            "initializationOptions": {"stdlibPath": "", "importDirs": []},
        })
        server.notify("initialized", {})
        uri = path.as_uri()
        server.notify("textDocument/didOpen", {"textDocument": {
            "uri": uri, "languageId": "okkama", "version": 1, "text": source}})
        params = {"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": True}}
        edits = server.request("textDocument/formatting", params)
        # The server replaces the entire document. Both fixtures end in a newline.
        span = {"start": {"line": 0, "character": 0}, "end": {"line": source.count("\n"), "character": 0}}
        if edits != [{"range": span, "newText": expected}]:
            raise SystemExit(f"Editor and CLI formatting differ: {edits!r}")
        server.notify("textDocument/didChange", {
            "textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": expected}]})
        if server.request("textDocument/formatting", params) != []:
            raise SystemExit("Editor formatting is not idempotent")
        server.request("shutdown", None)
        server.notify("exit", None)
        server.process.stdin.close()
        if server.process.wait(timeout=30):
            raise SystemExit(server.stderr())
    finally:
        timer.cancel()
        if server.process.poll() is None:
            server.process.kill()
            server.process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shows", action="store_true")
    parser.add_argument("command", nargs="+")
    args = parser.parse_args()
    command = [str(Path(arg).resolve()) if "/" in arg else arg for arg in args.command]
    source = fixture("layout.before", args.shows)
    expected = fixture("layout.after", args.shows)
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp).resolve() / "app.ok"
        path.write_text(source, encoding="utf-8")
        subprocess.run(command + ["check", path], check=True, timeout=60)
        subprocess.run(command + ["fmt", "-w", path], check=True, timeout=60)
        actual = path.read_text(encoding="utf-8")
        if actual != expected:
            raise SystemExit("".join(difflib.unified_diff(
                expected.splitlines(True), actual.splitlines(True), "layout.after", "okkama fmt")))
        subprocess.run(command + ["check", path], check=True, timeout=60)
        subprocess.run(command + ["fmt", "--check", path], check=True, timeout=60)
        editor(command, path, source, actual)
    print("layout-smoke: checked before and after, CLI and LSP match and are idempotent")


if __name__ == "__main__":
    main()
