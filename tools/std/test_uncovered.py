#!/usr/bin/env python3
"""Tests of tools/std/uncovered.py: the rule of 'covered' on a tiny std tree."""
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import uncovered  # noqa: E402

MODULE = '''module demo/box v1.0.0;

object Tested {
    Tested() {}
}

object Untested {
    Untested() {}
}

hidden object Private {
    Private() {}
}

role Seen {
    ping() is void;
}

// Mentioned only in a comment and a string: not covered.
object Quoted {
    Quoted() {}
}

test "the tested one" {
    let x = Tested();
    let note = "Quoted";
    let s is Seen = x;
}
'''


def main():
    with tempfile.TemporaryDirectory() as root:
        os.makedirs(os.path.join(root, "demo"))
        os.makedirs(os.path.join(root, "runtime"))
        with open(os.path.join(root, "demo", "box.ok"), "w", encoding="utf-8") as f:
            f.write(MODULE)
        with open(os.path.join(root, "runtime", "hidden_away.ok"), "w", encoding="utf-8") as f:
            f.write("module runtime/hidden_away v1.0.0;\nobject Bare { Bare() {} }\n")
        found = sorted(uncovered.find(root))
        assert found == ["demo/box/Quoted", "demo/box/Untested"], found
    print("uncovered.py: ok")


if __name__ == "__main__":
    main()
