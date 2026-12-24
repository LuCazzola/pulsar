#!/usr/bin/env python3
"""Tests the look of the program's lines in a terminal, and that nothing else gets it.
Run: python3 tests/test_paint.py"""
import os
import pty
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from pulsar_core import paint  # noqa: E402

PRINTS = ("import sys; sys.path.insert(0, sys.argv[1]); from pulsar_core import paint; paint.start(True); "
          "print('pass  the key signs'); sys.exit('pulsar: no plan')")


def bare(words):
    return re.sub(r"\x1b\[[\d;]*m", "", words)


def in_terminal(**env):
    """What a terminal gets from a process that prints a result and then an error."""
    top, end = pty.openpty()
    with tempfile.TemporaryDirectory() as home:
        subprocess.run([sys.executable, "-c", PRINTS, str(ROOT)], stdin=end, stdout=end, stderr=end, timeout=60,
                       env={"PATH": os.environ["PATH"], "HOME": home, "TERM": "xterm", **env})
    os.close(end)
    got = b""
    try:
        while part := os.read(top, 65536):
            got += part
    except OSError:  # Linux: the other end is closed
        pass
    os.close(top)
    return got.decode().replace("\r\n", "\n")


class Paint(unittest.TestCase):
    def test_marks(self):
        for word, mark, code in (("pass ", "[PASS]", "1;32"), ("FAIL ", "[FAIL]", "1;31"), ("you  ", "[YOU ]", "1;36"),
                                 ("NOT READY ", "[FAIL]", "1;31")):
            line = paint.line_of(f"{word} files: two", 80)
            self.assertEqual(bare(line), f"  {mark}  files: two")
            self.assertIn(f"\x1b[{code}m{mark}", line)
        self.assertEqual(paint.line_of("on  demo-builder   (manual)", 80), "  \x1b[1;32mon \x1b[0m demo-builder   (manual)")
        for line in ("on  the page", "pass 3 had only failures: waiting 5 min before the next", "passes  x", "a note  x"):
            self.assertEqual(paint.line_of(line, 80), line)

    def test_a_long_line_goes_on_below_its_first_word(self):
        rows = bare(paint.line_of("FAIL  " + "word " * 30 + "`pulsar setup apply --plan 12`", 60)).split("\n")
        self.assertTrue(len(rows) > 2 and all(len(row) <= 60 for row in rows))
        self.assertTrue(all(row.startswith(" " * 10 + "w") for row in rows[1:-1]))
        self.assertIn("`pulsar setup apply --plan 12`", rows[-1])

    def test_an_address_keeps_every_character(self):
        address = "https://github.com/x?a=1&b=" + "c" * 200
        self.assertIn(address, paint.line_of(f"1. Open {address}", 60))
        self.assertEqual(paint.line_of("\x1b[38;5;1m▀", 60), "\x1b[38;5;1m▀")

    def test_only_a_terminal_gets_color(self):
        got = in_terminal()
        self.assertIn("\x1b[1;32m[PASS]\x1b[0m  the key signs\n", got)
        self.assertIn("\x1b[1;31mpulsar:\x1b[0m no plan", got)
        for env in ({"NO_COLOR": "1"}, {"TERM": "dumb"}):
            self.assertEqual(in_terminal(**env), "pass  the key signs\npulsar: no plan\n")
        piped = subprocess.run([sys.executable, "-c", PRINTS, str(ROOT)], capture_output=True, text=True, timeout=60)
        self.assertEqual((piped.stdout, piped.stderr), ("pass  the key signs\n", "pulsar: no plan\n"))


if __name__ == "__main__":
    unittest.main()
