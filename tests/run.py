#!/usr/bin/env python3
"""All suites, in parts that run at the same time: `python3 tests/run.py [suite ...] [--jobs N]`.

A part is a class, or some tests of a class that has many. The last line counts what ran, and each failure is shown
above it. A test that this computer cannot run is counted as skipped, and named: it proves nothing here."""
import argparse
import ast
import concurrent.futures
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
SLOW = ("test_runner.sh", "test_page.py", "test_bridge.py", "test_setup.py")  # these start first
SIZE = 6  # tests in a part, for a class with more than twice as many
LIMIT = 600  # seconds for one part
# What an agent's sandbox cannot run: a browser, a box in a box, `curl` to a server here, a run in a run. `--boxed`
# leaves it out and says so. GitHub runs all, on each pull request.
OUTSIDE = {
    "test_page.py", "test_page_to_computer.py", "test_runner.sh", "test_install.py", "test_jobs.py", "test_jobs_asked.py",
    "test_trust.py:Box", "test_trust.py:Login", "test_trust.py:Resumed", "test_package.py:Package.test_git_ignores_no_file_of_the_plugin",
}


def parts(suite, boxed=False):
    """[(suite, names)]: no name means the whole file."""
    if boxed and suite.name in OUTSIDE:
        return []
    if suite.suffix == ".sh":
        return [(suite.name, ())]
    classes = [n for n in ast.parse(suite.read_text()).body if isinstance(n, ast.ClassDef)]
    tests = {c.name: [m.name for m in c.body if isinstance(m, ast.FunctionDef) and m.name.startswith("test")] for c in classes}
    found = []
    for c in classes:
        parents = [getattr(b, "attr", getattr(b, "id", "")) for b in c.bases]
        inherits, own = any(tests.get(p) for p in parents), tests[c.name]
        left = [t for t in own if not {f"{suite.name}:{c.name}", f"{suite.name}:{c.name}.{t}"} & OUTSIDE] if boxed else own
        whole, own = left == own, left
        # a class with no base only lends its tests to others
        if not c.bases or not (own or inherits):
            continue
        count = -(-len(own) // SIZE) if len(own) > 2 * SIZE and not inherits else 1
        found += [(suite.name, tuple(f"{c.name}.{t}" for t in own[i::count]) if count > 1 or not whole else (c.name,)) for i in range(count)]
    return found or ([] if classes else [(suite.name, ())])


def run(part):
    suite, names = part
    start = time.monotonic()
    command = ["bash", suite] if suite.endswith(".sh") else [sys.executable, suite, "-v", *names]
    try:
        done = subprocess.run(command, cwd=HERE, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace", timeout=LIMIT)
        code, said = done.returncode, done.stdout + done.stderr
    except subprocess.TimeoutExpired as error:
        code, said = 124, f"{(error.stdout or b'').decode(errors='replace')}\nit did not end in {LIMIT} s"
    return part, code, said, time.monotonic() - start


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("suites", nargs="*", help="such as test_page.py; none means all")
    parser.add_argument("--jobs", type=int, default=max(2, min(10, (os.cpu_count() or 4) // 2)), help="parts at the same time")
    parser.add_argument("--boxed", action="store_true", help="only what an agent's sandbox can run")
    parser.add_argument("--share", default="1/1", metavar="N/ALL", help="one share of the parts, for several computers")
    parser.add_argument("--no-skips", action="store_true", help="a skipped test is a failure: for a computer that has all")
    args = parser.parse_args()
    suites = [HERE / Path(s).name for s in args.suites] or sorted([*HERE.glob("test_*.py"), *HERE.glob("test_*.sh")])
    if missing := [s.name for s in suites if not s.is_file()]:
        sys.exit(f"no such suite: {', '.join(missing)}")
    todo = [part for suite in sorted(suites, key=lambda s: s.name not in SLOW) for part in parts(suite, args.boxed)]
    share, shares = map(int, args.share.split("/"))
    todo = todo[share - 1::shares]
    start, tests, failed, skipped = time.monotonic(), 0, 0, []
    with concurrent.futures.ThreadPoolExecutor(max(1, args.jobs)) as pool:
        for (suite, names), code, said, took in pool.map(run, todo):
            tests += sum(map(int, re.findall(r"^Ran (\d+) tests? in", said, re.M)))
            skipped += [f"{suite}: {line}" for line in re.findall(r"^(.* \.\.\. skipped .*)$", said, re.M)]
            if code:
                failed += 1
                lines = [line for line in said.splitlines() if suite.endswith(".py") or not line.startswith("ok")]
                print(f"--- FAILED (exit {code}, {took:.0f} s): {suite} {' '.join(names)}", *lines[-60:], sep="\n", flush=True)
    for line in skipped:
        print("skipped", line)
    if args.boxed:
        print("not run, only GitHub can:", ", ".join(sorted(OUTSIDE)))
    failed += bool(args.no_skips and skipped)
    print(f"{'FAILED' if failed else 'passed'}: {len(todo)} parts, {failed} failed, {tests} Python tests, {len(skipped)} skipped, {time.monotonic() - start:.0f} s")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
