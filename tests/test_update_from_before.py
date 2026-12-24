#!/usr/bin/env python3
"""The files that 0.3.16 left on a computer work with this version: its results, notes, runs and pauses, in the form that
it wrote. Run: python3 tests/test_update_from_before.py"""
import json
import shutil
import subprocess
import sys
import time
import unittest
import uuid
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_bridge as T  # noqa: E402
import test_locks as L  # noqa: E402
from test_desk import URL  # noqa: E402
from test_trust import BOT, RUNNER, comment  # noqa: E402
from pulsar_core import common, history, passes, pause, routines, sync  # noqa: E402

STARTED = {"id": "demo-builder", "started": "2026-12-20T01:10:00", "outcome": "success", "resumed": False, "ended": "2026-12-20T01:40:00", "exit_code": 0,
           "session_id": "s1", "cost_usd": 1.5, "summary": "Did #7."}
PASS = {"id": "demo-nightly", "started": "2026-12-20T01:00:00", "ended": "2026-12-20T02:00:00", "outcome": "success", "summary": "builder: success",
        "sessions": [{"agent": "builder", "outcome": "success", "line": "Did #7.", "started": "2026-12-20T01:10:00", "ended": "2026-12-20T01:40:00", "cost_usd": 1.5}],
        "cost_usd": 1.5, "run": {"mode": "timer", "n": 1, "of": 1}}


class Before(L.Sessions):
    def setUp(self):
        super().setUp()
        home, old, now = common.STATE, str(uuid.uuid4()), time.time()
        shutil.copyfile(L.B.ROOT / "templates/pulsar/hooks/guard.py", self.checkout / ".skills/pulsar/hooks/guard.py")
        self.files({})
        shutil.rmtree(home / "spent", ignore_errors=True)
        for kept in (home / "setup").glob("*.accepted.json"):
            kept.unlink()
        self.old = old
        state = self.statebox.StateBox(T.STATE_REPO).folder.name
        trouble = {"report": {"text": "A report failed", "since": "2026-12-20T02:00:00"}}
        whole = {
            "page/demo/results.json": [{"id": old, "ok": True, "text": "Paused."}, {"id": str(uuid.uuid4()), "ok": False, "text": "No such agent."}],
            "page/demo/seen.json": {old: {"at": now - 60, "done": True}, str(uuid.uuid4()): {"at": now - 90, "done": False}},
            "page/demo/declined.json": {"8": T.SHA}, "page/demo/planner.json": {"since": now - 9000}, "page/demo/trouble.json": trouble,
            "page/demo/github.json": {"asks": [], "milestones": [], "tasks": [], "merged": [], "methods": {}, "work": {}, "timezone": "Europe/Rome"},
            "page/demo/github.note": {"at": now - 9000, "runs": ""}, "page/demo/media/index.json": {"a" * 16 + ".png": {"at": now - 9000, "task": 7, "asked": False, "by": "demo-builder"}},
            f"page/{state}/look.json": {"head": "", "again": 0, "written": now - 9000, "marks": {}, "delete": [], "etag": "", "waits_since": now - 9000, "more": False},
            "page/computer.json": {"id": "0123456789abcdef", "name": "desk"}, "watch/demo.json": {"id": 5}, "locks/demo.seen.json": {"issue-7": ["a" * 40, now - 90]},
            "milestones/demo-3.json": ["Export", "x", None, "open"], "resume/demo-builder.json": {"work": str(home / "runs/gone/work"), "session_id": "s1", "attempts": 1, "locks": []},
            "runs/demo-builder/20261220-011000/meta.json": STARTED, "runs/demo-nightly/20261220-010000/meta.json": PASS,
        }
        for name, value in whole.items():
            path = home / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(value))
        for name, text in {"names/demo": "acme/demo\n", "accounts/demo": "default\n", "locks/demo-nightly.lock": ""}.items():
            (home / name).parent.mkdir(parents=True, exist_ok=True)
            (home / name).write_text(text)
        for path in (home / "routines").glob("demo-*.json"):  # keys that are new since then
            routine = json.loads(path.read_text())
            keys = ("id repo url constellation description agents loop max_rounds schedule target runs prefer enabled agent can prompt method model effort "
                    "max_minutes max_tasks about own local").split()
            path.write_text(json.dumps({k: v for k, v in routine.items() if k in keys}))

    def look_(self):
        self.look(force=True)
        self.assertEqual([t["text"] for t in self.state()["troubles"] if "request" in t["text"].lower()], [])

    def test_the_page_takes_each_request(self):
        self.world([comment(BOT, T.question(), "01:00")])
        self.look_()
        self.assertEqual({r["id"] for r in self.state()["results"]} & {self.old}, {self.old})
        self.assertTrue(self.does("pause")[0])
        self.assertTrue(pause.on("demo"))
        self.assertTrue(self.does("resume")[0])
        self.assertFalse(pause.on("demo"))
        self.assertTrue(self.does("answer", ask="issue-5", value="yes")[0])

    def test_an_empty_pause_flag_is_the_persons_pause(self):
        flag = pause.flag("demo")
        flag.parent.mkdir(exist_ok=True)
        flag.touch()
        self.look_()
        self.assertTrue(self.state()["paused"])
        self.assertTrue(self.does("resume")[0])
        self.assertFalse(flag.exists())

    def test_a_sync_and_one_pass(self):
        self.assertEqual(sync.sync_quietly("demo", URL), "")
        self.assertTrue((common.STATE / "setup/demo.accepted.json").is_file(), "it takes the settings that it finds, once")
        self.does_.write_text("import json\nprint(json.dumps({'result': 'ok', 'session_id': 's', 'is_error': False}))\n")
        worked, failed, paused = passes.run_pass(routines.load_routine("demo-nightly"))
        meta = history.last_meta("demo-nightly")
        self.assertEqual((worked, failed, paused, meta["outcome"]), (True, False, False, "success"), meta)
        self.look_()
        self.assertEqual({r["outcome"] for r in self.state()["runs"]}, {"ok"})

    def test_what_a_person_types(self):
        for command in (["status", "demo"], ["doctor", str(self.checkout)], ["page"], ["pause", "demo"], ["status", "demo"], ["resume", "demo"]):
            with self.subTest(command):
                done = subprocess.run([sys.executable, str(RUNNER), *command], env=self.env, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=100)
                self.assertNotIn("Traceback", done.stdout + done.stderr)
                if command[0] not in ("doctor", "page"):
                    self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()
