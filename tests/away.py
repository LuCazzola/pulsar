"""The first import of each suite: it moves the tests away from this computer.

The code reads its places from the environment, and some of them when it is loaded. So this comes before
`pulsar_core`. A test sets its own places as before; one that it forgets, or a patch that no longer reaches the
code, then hits a temporary folder, and not the person's timers, state, keys or logins. tests/away.sh is the
same for the shell suites, and tests/test_package.py proves that each suite begins with one of them."""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

if "pulsar_core" in sys.modules:
    raise ImportError("tests/away.py must come before pulsar_core: the code has read the real environment")

if "PULSAR_TESTS_AT" not in os.environ:  # a suite that another suite starts stays where it is
    _holder = tempfile.TemporaryDirectory(prefix="pulsar-tests-", ignore_cleanup_errors=True)  # gone with this process
    os.environ["PULSAR_TESTS_AT"] = _holder.name
    _said = subprocess.run(["bash", "-c", '. "$1" && env -0', "-", str(Path(__file__).with_suffix(".sh"))],
                           check=True, capture_output=True, text=True).stdout
    _new = dict(line.split("=", 1) for line in _said.split("\0") if line)
    os.environ.clear()
    os.environ.update(_new)

AT = Path(os.environ["PULSAR_TESTS_AT"])
