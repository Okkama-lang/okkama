#!/usr/bin/env python3
"""differ.py's exceptions (#1123): the file parses, each selector explains only what it names, and a line without
a ticket or a design section is refused; `run` fails when nothing built (#1144) and when a program did not finish
(#1450). Dry: no toolchain."""
import os
import socket
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import differ  # noqa: E402



class Exceptions(unittest.TestCase):
    def setUp(self):
        self.rules = differ.load()

    def test_the_repository_file_parses_and_names_its_tickets(self):
        kinds = {kind for kind, _, _ in self.rules}
        self.assertTrue({"both", "either", "jit"} <= kinds)
        # #1122: the interpreter runs everything; a failure of its own is not excused (#1144: no refusal selector).
        self.assertIsNone(differ.excepted(self.rules, None, (0, "ok"), (1, "RuntimeError: bad input (#1122)")))

    def test_the_refusal_selector_is_gone(self):
        # #1144: the interpreter refuses nothing since #1122, so a `refusal:` line is an unknown selector.
        with self.assertRaises(ValueError):
            self.load("refusal:(#1122)  async bodies (#1122)\n")

    def load(self, text):
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as out:
            out.write(text)
        try:
            return differ.load(out.name)
        finally:
            os.unlink(out.name)

    def test_a_stack_overflow_explains_only_when_both_overflow_with_one_status(self):
        overflow = "RuntimeError: Stack overflow\n  ... 1234 activations omitted"
        self.assertIsNotNone(differ.excepted(self.rules, None, (1, overflow), (1, overflow.replace("1234", "99"))))
        self.assertIsNone(differ.excepted(self.rules, None, (1, overflow), (0, "done")))
        self.assertIsNone(differ.excepted(self.rules, None, (1, overflow), (2, overflow)))

    def test_a_memory_budget_explains_on_either_side(self):
        memory = "Execution budget exhausted: memory"
        self.assertIsNotNone(differ.excepted(self.rules, None, (1, "Execution budget exhausted: steps"), (1, memory)))
        self.assertIsNotNone(differ.excepted(self.rules, None, (1, memory), (0, "done")))
        self.assertIsNone(differ.excepted(self.rules, None, (1, "Execution budget exhausted: steps"), (0, "done")))

    def test_the_jit_compile_limit_explains_the_jit_side_only(self):
        limit = "main: compiling it would take more than 256 MiB"
        self.assertIsNotNone(differ.excepted(self.rules, None, (1, limit), (0, "result")))
        self.assertIsNone(differ.excepted(self.rules, None, (0, "result"), (1, limit)))

    def test_without_the_jit_run_only_a_path_explains(self):
        overflow = "RuntimeError: Stack overflow"
        memory = "Execution budget exhausted: memory"
        self.assertIsNone(differ.excepted(self.rules, None, None, (1, overflow)))
        self.assertIsNone(differ.excepted(self.rules, None, None, (1, memory)))
        rules = self.load("path:t/slow/*.ok  a slow file (#1)\n")
        self.assertIsNotNone(differ.excepted(rules, os.path.join(differ.ROOT, "t", "slow", "a.ok"), None, (1, overflow)))

    def test_a_line_without_a_reason_or_a_ticket_is_refused(self):
        for line in ["both:(#1)", "jit:x  no ticket here", "weird:x  (#1)", "both:  (#1)"]:
            with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as out:
                out.write(line + "\n")
            try:
                with self.assertRaises(ValueError, msg=line):
                    differ.load(out.name)
            finally:
                os.unlink(out.name)

    def test_a_path_glob_is_relative_to_the_repository(self):
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as out:
            out.write("path:examples/slow/*.ok  a slow program (#1)\n")
        try:
            rules = differ.load(out.name)
        finally:
            os.unlink(out.name)
        inside = os.path.join(differ.ROOT, "examples", "slow", "a.ok")
        self.assertIsNotNone(differ.excepted(rules, inside, (0, "a"), (0, "b")))
        self.assertIsNone(differ.excepted(rules, os.path.join(differ.ROOT, "examples", "a.ok"), (0, "a"), (0, "b")))


class Status(unittest.TestCase):
    """`run`'s exit status (#1144): a broken build that compares nothing must not pass."""

    def test_nothing_built_fails(self):
        self.assertEqual(differ.status({"unbuilt": 3}), 1)
        self.assertEqual(differ.status({}), 1)

    def test_a_difference_fails_and_compared_programs_pass(self):
        self.assertEqual(differ.status({"same": 2, "DIFFERS": 1}), 1)
        self.assertEqual(differ.status({"same": 2, "unbuilt": 1}), 0)
        self.assertEqual(differ.status({"excepted": 1}), 0)

    def test_a_program_that_did_not_finish_fails(self):
        self.assertEqual(differ.status({"same": 2, "TIMEOUT": 1}), 1)
        self.assertEqual(differ.status({"same": 2, "ENDED": 1}), 1)
        self.assertEqual(differ.status({"uncaged": 1}), 1)


class Verdict(unittest.TestCase):
    """#1450: two timeouts are not the same result, and no exception excuses one."""

    def verdict(self, jit, interp, rules=()):
        return differ.verdict(os.path.join(differ.ROOT, "examples", "a.ok"), jit, interp, rules)

    def test_two_timeouts_are_a_timeout(self):
        timeout = (differ.TIMEOUT, b"", b"")
        self.assertEqual(self.verdict(timeout, timeout), ("TIMEOUT", "on the JIT and the interpreter: "))
        self.assertEqual(self.verdict((0, b"a", b""), timeout)[0], "TIMEOUT")
        self.assertEqual(self.verdict(timeout, timeout, [("path", "*", "slow (#1)")])[0], "TIMEOUT")

    def test_finished_runs_compare_status_and_output(self):
        self.assertEqual(self.verdict((0, b"a", b""), (0, b"a", b"")), ("same", None))
        self.assertEqual(self.verdict((0, b"a", b""), (0, b"b", b""))[0], "DIFFERS")
        self.assertEqual(self.verdict((0, b"a", b""), (1, b"a", b""))[0], "DIFFERS")

    def test_the_listed_servers_exist(self):
        for server in differ.SERVERS:
            self.assertTrue(os.path.isfile(os.path.join(differ.ROOT, server)), server)


class Serve(unittest.TestCase):
    """A program that runs until it is stopped, played by Python."""

    SERVER = """
import http.server, signal, sys
class Hello(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.end_headers(); self.wfile.write(b"hi")
    def log_message(self, *_): pass
signal.signal(signal.SIGINT, %s)
print("up")
http.server.HTTPServer(("127.0.0.1", %d), Hello).serve_forever()
"""

    def setUp(self):
        self.stopping = differ.STOPPING
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            self.port = probe.getsockname()[1]

    def tearDown(self):
        differ.STOPPING = self.stopping

    def serve(self, program, timeout=20):
        return differ.serve([sys.executable, "-c", program], f"http://127.0.0.1:{self.port}/", None, None, timeout)

    def test_a_server_answers_and_is_stopped(self):
        program = self.SERVER % ("lambda *_: sys.exit(3)", self.port)
        self.assertEqual(self.serve(program), (3, b"200 hiup\n", b""))

    def test_a_server_that_ends_by_itself_is_named(self):
        self.assertEqual(self.serve("print('busy')"), (differ.ENDED, b"busy\n", b""))

    def test_a_server_that_does_not_stop_or_answer_is_a_timeout(self):
        differ.STOPPING = 0.5
        self.assertEqual(self.serve(self.SERVER % ("signal.SIG_IGN", self.port))[0], differ.TIMEOUT)
        self.assertEqual(self.serve("import time; time.sleep(60)", timeout=0.5)[0], differ.TIMEOUT)


if __name__ == "__main__":
    unittest.main()
