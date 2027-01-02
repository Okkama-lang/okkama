#!/usr/bin/env python3
"""F5 in a real VS Code (#1871): installs a VSIX of the extension into a profile of its own and runs debug-smoke/index.js there.

    tools/vscode/debug-smoke.py VSIX OKKAMA --code PATH [--stdlib DIR]

PATH is VS Code's command line (`bin/code`). On Linux without a display run this under `xvfb-run`; on a desktop a window shows for a moment.
Nothing of the user's VS Code is read or changed. Exits 1 with the reason when the check fails.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

LIMIT = 300
MAIN = """module main;
import "money" take Price;
import "cli/arguments" take ProcessArguments;
import "io/stdout" take Stdout;
main() is int {
    let price = Price(cents: 250);
    let doubled = price.times(2);
    Stdout().writeln(`{doubled} {ProcessArguments().strings()[0]}`);
    0;
}
"""
MONEY = """module money;
object Price {
    has cents is int;
    Price(:cents);
    times(count is int) is int {
        let all = cents * count;
        all;
    }
}
test "times" {
    test.is(Price(cents: 1).times(3), 3);
}
"""
MANIFEST = '[module]\nname = "shop"\n[run]\nargs = ["one"]\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("vsix", type=Path)
    parser.add_argument("okkama", type=Path)
    parser.add_argument("--code", required=True)
    parser.add_argument("--stdlib", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="okkama-vscode-", ignore_cleanup_errors=True) as made:
        top = Path(made).resolve()
        project, user = top / "shop", top / "user"
        for file, text in {"blade.toml": MANIFEST, "src/main.ok": MAIN, "src/money.ok": MONEY}.items():
            (project / file).parent.mkdir(parents=True, exist_ok=True)
            (project / file).write_text(text)
        settings = {"okkama.serverPath": str(args.okkama.resolve()), "security.workspace.trust.enabled": False, "telemetry.telemetryLevel": "off",
                    "update.mode": "none", "extensions.autoUpdate": False, "workbench.startupEditor": "none"}
        if args.stdlib:
            settings["okkama.stdlibPath"] = str(args.stdlib.resolve())
        (user / "User").mkdir(parents=True)
        (user / "User/settings.json").write_text(json.dumps(settings))
        profile = [f"--user-data-dir={user}", f"--extensions-dir={top / 'extensions'}"]
        subprocess.run([args.code, *profile, "--install-extension", str(args.vsix.resolve())], check=True, stdout=subprocess.DEVNULL)
        result, smoke = top / "result", Path(__file__).resolve().parent / "debug-smoke"
        run = [args.code, *profile, "--disable-gpu", "--skip-welcome", "--skip-release-notes",
               f"--extensionDevelopmentPath={smoke}", f"--extensionTestsPath={smoke / 'index.js'}", str(project)]
        env = dict(os.environ, OKKAMA_DEBUG_SMOKE=json.dumps({"root": str(project), "result": str(result)}))
        if os.environ.get("CI"):
            run.insert(1, "--no-sandbox")
        # The command line may return before the window closes: the check says itself when it is over.
        with open(top / "log", "w+") as log:
            code = subprocess.Popen(run, env=env, stdout=log, stderr=subprocess.STDOUT)
            until = time.monotonic() + LIMIT
            while time.monotonic() < until and not (result.is_file() and result.read_text()):
                time.sleep(0.2)
            log.seek(0)
            answer = result.read_text() if result.is_file() else f"the check did not run:\n{log.read()[-4000:]}"
        try:
            code.wait(30)
        except subprocess.TimeoutExpired:
            code.kill()
        time.sleep(2)  # its other processes write to the profile until they end
    if answer != "ok":
        print(f"debug-smoke: {answer}", file=sys.stderr)
        return 1
    print("debug-smoke: F5 and attach work")
    return 0


if __name__ == "__main__":
    sys.exit(main())
