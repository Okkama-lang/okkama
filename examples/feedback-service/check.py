#!/usr/bin/env python3
"""Build and exercise the feedback server in a disposable project (Linux CI/Docker).

OKKAMA=/path/to/okkama BLADE=/path/to/blade python3 examples/feedback-service/check.py
On macOS run inside Docker, or explicitly opt in with OKKAMA_ALLOW_HOST_NETWORK=1.
"""
import http.client
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.parse

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent


def check():
    if sys.platform == "darwin" and os.environ.get("OKKAMA_ALLOW_HOST_NETWORK") != "1":
        raise SystemExit("Run this server check in Docker on macOS (or set OKKAMA_ALLOW_HOST_NETWORK=1).")
    okkama = Path(os.environ.get("OKKAMA", ROOT / "okkama-rs/target/release/okkama")).resolve()
    blade = Path(os.environ.get("BLADE", okkama.with_name("blade"))).resolve()
    env = dict(os.environ, OKKAMA_STDLIB_DIR=str(ROOT / "std"),
               PATH=str(okkama.parent) + os.pathsep + os.environ.get("PATH", ""))
    with tempfile.TemporaryDirectory(prefix="feedback-service-") as scratch:
        project = Path(scratch) / "project"
        shutil.copytree(HERE, project, ignore=shutil.ignore_patterns("target", "*.db", "__pycache__"))
        subprocess.run([str(blade), "build"], cwd=project, env=env, check=True, timeout=180)
        # Bind port zero to select a free port; readiness retries also detect a race.
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        env.update(HOST="127.0.0.1", PORT=str(port), FEEDBACK_DB=str(Path(scratch) / "feedback.db"))
        with tempfile.TemporaryFile() as log:
            server = subprocess.Popen([str(okkama), "exec", str(project / "target/feedback_service.spb")],
                                      cwd=project, env=env, stdout=log, stderr=log)

            def request(method, path, values=None):
                connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                try:
                    data = urllib.parse.urlencode(values) if values is not None else None
                    headers = {"Content-Type": "application/x-www-form-urlencoded"} if data else {}
                    connection.request(method, path, data, headers)
                    response = connection.getresponse()
                    return response.status, dict(response.getheaders()), response.read().decode("utf-8")
                finally:
                    connection.close()

            try:
                deadline = time.monotonic() + 20
                while True:
                    if server.poll() is not None:
                        raise AssertionError(f"server exited with {server.returncode}")
                    try:
                        status, _, body = request("GET", "/feedback")
                        break
                    except (OSError, http.client.HTTPException):
                        if time.monotonic() >= deadline:
                            raise AssertionError("server did not become ready") from None
                        time.sleep(.05)
                assert status == 200, (status, body)
                for field in ("name", "surname", "email", "message"):
                    assert f'name="{field}"' in body, body
                status, _, body = request("POST", "/feedback", dict(name="", surname="Test", email="invalid", message="short"))
                assert status == 422, (status, body)
                for error in ("Как тебя зовут?", "Нужен настоящий email", "Напиши хотя бы пару слов"):
                    assert error in body, body
                assert 'value="invalid"' in body, body
                status, headers, body = request("POST", "/feedback", dict(name="Вася <&", surname="Тест", email="vasya@example.org", message="Спасибо за отличный сервис"))
                assert status in (302, 303), (status, body)
                location = next((value for key, value in headers.items() if key.lower() == "location"), "")
                assert re.fullmatch(r"/feedback/thanks/[1-9][0-9]*", location), headers
                status, _, body = request("GET", location)
                assert status == 200 and "Вася &lt;&amp;" in body, (status, body)
                status, headers, body = request("GET", "/assets/style.css")
                assert status == 200 and body == (project / "assets/style.css").read_text(), (status, body)
                assert any("text/css" in value for key, value in headers.items() if key.lower() == "content-type"), headers
            except BaseException:
                log.seek(0)
                print(log.read().decode("utf-8", errors="replace"), file=sys.stderr)
                raise
            finally:
                server.terminate()
                try:
                    server.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait(timeout=5)
    print("feedback-service: form, 422 validation, SQLite redirect/thanks and CSS passed")


if __name__ == "__main__":
    check()
