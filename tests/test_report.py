#!/usr/bin/env python3
"""Tests what an agent shows a person (`pulsar show`), the report of the last 24 hours, and a person's
question about it. Run: python3 tests/test_report.py"""
import datetime as dt
import json
import os
import struct
import shutil
import subprocess
import sys
import unittest
import zlib
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_bridge as T  # noqa: E402
from test_bridge import MILESTONE  # noqa: E402
from test_trust import BOT, MALLORY, OWNER, R, ROOT, RUNNER, comment, issue, pull  # noqa: E402
from pulsar_core import (  # noqa: E402
    connectors, login_guard, milestone_texts, milestones, pause, reading, routines, session, sync, workcopy,
)


def png(shade=0, wide=4):
    part = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))  # noqa: E731
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, 2, 8, 0, 0, 0, 0)) + part(b"IDAT", zlib.compress((b"\0" + bytes([shade]) * wide) * 2)) + part(b"IEND", b"")


def box(kind, data=b""):
    return struct.pack(">I", len(data) + 8) + kind + data


def mp4(codec=b"avc1", brand=b"isom"):
    return box(b"ftyp", brand + b"\0\0\2\0") + box(b"moov", box(b"stsd", b"\0" * 4 + b"\0\0\0\1" + box(codec, b"\0" * 20))) + box(b"mdat", b"frames")


WEBM = b"\x1aE\xdf\xa3\x87\x42\x82\x84webm" + b"\x18S\x80g\x83abc"
WEBP = b"RIFF" + struct.pack("<I", 12) + b"WEBPVP8 " + b"\0" * 4
FILES = {"png": png(), "jpg": b"\xff\xd8\xff\xe0data\xff\xd9", "gif": b"GIF89a data;", "webp": WEBP, "mp4": mp4(), "webm": WEBM}
CHART = {"type": "line", "unit": "cm", "x": [1, 2.5, "three"], "series": [{"name": "left", "values": [1, 2, 3.123456789], "main": True}, {"name": "right", "values": [1, 1, 1]}]}
NOW = lambda hours=0: (dt.datetime.now(dt.timezone.utc) - dt.timedelta(hours=hours)).isoformat(timespec="seconds").replace("+00:00", "Z")  # noqa: E731


class Shown(T.Bridge):
    def setUp(self):
        super().setUp()
        from pulsar_core.bridge import about, report, show
        self.about_, self.report_, self.show_ = about, report, show

    def world(self, *args, **more):
        super().world(*args, **{f"{R}/issues/{n}": issue(n, user) for n, user in ((5, OWNER), (6, MALLORY), (7, BOT), (8, OWNER))}
                      | {f"{R}/issues/99": {"status": 404, "message": "Not Found"}} | more)

    def show(self, *args, task=5, title="The new list", text="The list is short now.", **files):
        for name, data in files.items():
            (self.work / name.replace("_", ".")).write_bytes(data if isinstance(data, bytes) else json.dumps(data).encode())
        return subprocess.run([sys.executable, str(RUNNER), "show", *map(str, args), "--title", title, "--text", text, "--task", str(task)], cwd=self.work,
                              capture_output=True, text=True, env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="code"))

    def shows(self, *args, **more):
        done = self.show(*args, **more)
        self.assertEqual(done.returncode, 0, done.stderr)

    def hides(self, word, *args, **more):
        done = self.show(*args, **more)
        self.assertNotEqual(done.returncode, 0, args)
        self.assertRegex(done.stderr, r"\Apulsar: nothing is shown: [^\n]+\n\Z", "one clear sentence")
        self.assertIn(word, done.stderr)

    def collect(self, by="nightly"):
        return self.show_.collect("demo", self.work, by)

    def items(self):
        return list(self.show_.index("demo").values())

    @property
    def folder(self):
        return self.work / ".pulsar-run/show"


class Show(Shown):
    def test_each_type_by_its_bytes(self):
        for ending, data in FILES.items():
            with self.subTest(ending):
                self.assertEqual(self.show_.kind_of(data), ending)
                self.assertNotEqual(self.show_.kind_of(data + b"GH_TOKEN=x"), ending, "nothing hides behind the end of a file")
        for name, data in (("a text", b"GH_TOKEN=secret"), ("svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>"), ("html", b"<!doctype html>"), ("empty", b""),
                           ("a head alone", FILES["png"][:16]), ("half a picture", FILES["png"][:-6]), ("a text with a head", FILES["png"][:33] + b"GH_TOKEN=secret"),
                           ("quicktime", mp4(brand=b"qt  ")), ("a still in a video's box", mp4(brand=b"avif")), ("half a video", mp4()[:-2]), ("webm head", WEBM[:12]),
                           ("half a webm", WEBM[:-1])):
            with self.subTest(name):
                self.assertEqual(self.show_.kind_of(data), "")
        with self.assertRaisesRegex(self.show_.Fault, "H.264"):
            self.show_.kind_of(mp4(b"mp4v"))

    def test_a_webm_file_as_other_programs_write_it(self):
        long = lambda n: b"\x01" + n.to_bytes(7, "big")  # noqa: E731
        head = b"\x1aE\xdf\xa3" + long(8) + b"\x42\x82\x85webm\0"
        self.assertEqual(self.show_.kind_of(head + b"\x18S\x80g" + long(3) + b"abc"), "webm")
        self.assertEqual(self.show_.kind_of(head + b"\x18S\x80g" + b"\x01" + b"\xff" * 7 + b"abc"), "webm", "written live, with no length")
        self.assertEqual(self.show_.kind_of(head.replace(b"webm", b"mkv1") + b"\x18S\x80g" + long(3) + b"abc"), "")

    def test_it_is_copied_into_the_runs_own_folder_and_the_runner_takes_it(self):
        self.shows("a.png", a_png=png())
        self.shows("a.mp4", task=7, a_mp4=mp4())
        self.shows("b.dat", "--before", "a.png", task=8, b_dat=png(9))  # the bytes say what it is, not the name
        self.shows("--chart", "c.json", task=6 + 1, c_json=CHART)
        self.assertEqual(git_status(self.work), {"a.png", "a.mp4", "b.dat", "c.json"}, "the copies are in the folder that git ignores")
        self.assertEqual(self.items(), [], "nothing leaves during the session")
        self.assertEqual(self.collect(), (4, []))
        kinds = [(i["task"], i["kind"], i["by"]) for i in self.items()]
        self.assertEqual(kinds, [(5, "image", "nightly"), (8, "compare", "nightly"), (7, "chart", "nightly")], "the last one of each task")
        chart = self.items()[-1]["chart"]
        self.assertEqual((chart["x"], chart["series"][0]["values"]), (["1", "2.5", "three"], [1.0, 2.0, 3.12346]))
        self.assertEqual({p.suffix for p in self.show_.store("demo").iterdir() if p.name[0] in "0123456789abcdef" and len(p.name) > 60}, {".png"}, "a video that nothing names is deleted")
        self.assertEqual(self.collect(), (4, []), "a session that goes on shows the same again")
        self.assertEqual(len(self.items()), 3)

    def test_nothing_from_outside_the_project_goes_in(self):
        outside = self.run_dir / "outside.png"
        outside.write_bytes(png())
        (self.work / "link.png").symlink_to(outside)
        (self.work / "folder").symlink_to(self.run_dir)
        os.link(outside, self.work / "hard.png")
        for name in (outside, "../outside.png", "link.png", "folder/outside.png", "~/x.png", self.run_dir / "session.json", "/etc/hostname"):
            self.hides("is outside the working copy" if name != "~/x.png" else "is not a file", name)
        self.hides("one name", "hard.png")
        self.hides("outside the working copy", "--chart", "../session.json")
        self.hides("is not a file", ".")
        self.assertFalse(self.folder.exists())

    def test_a_secret_or_another_type_does_not_go_in(self):
        self.hides("not a whole png, jpg", "key.png", key_png=b"-----BEGIN PRIVATE KEY-----")
        self.hides("not a whole png, jpg", "page.png", page_png=b"<svg onload='x'/>")
        self.hides("larger than 8 MB", "big.png", big_png=png() + b"\0" * 8_000_000)
        self.hides("H.264", "old.mp4", old_mp4=mp4(b"mp4v"))
        self.hides("compares two pictures", "a.mp4", "--before", "a.png", a_mp4=mp4(), a_png=png())

    def test_the_words_and_the_task(self):
        self.hides("10 words", "a.png", a_png=png(), title="word " * 11)
        self.hides("one sentence", "a.png", text="It is new. It is good.")
        self.hides("no code", "a.png", text="See src/app/list.py there.")
        self.hides("21 words", "a.png", text="word " * 21)
        self.hides("the number of an issue", "a.png", task=0)
        self.hides("not trusted", "a.png", task=6)
        self.hides("Not Found", "a.png", task=99)
        self.hides("give one file", )
        self.hides("give one file", "a.png", "--chart", "a.png")
        self.hides("chart shows the two", "--chart", "a.png", "--before", "a.png")
        self.assertIn("not one", subprocess.run([sys.executable, str(RUNNER), "show", "a.png", "--title", "a", "--text", "b", "--task", "5"], env=self.env, cwd=self.work,
                                                capture_output=True, text=True).stderr)
        self.assertFalse(self.folder.exists())

    def test_the_form_of_a_chart(self):
        self.assertEqual(self.show_.chart_fault(json.loads(json.dumps(CHART).replace("1, 2.5", '"1", "2"'))), "")
        self.hides("readable JSON", "--chart", "c.json", c_json=b"{")
        one = CHART["series"][0]
        for word, more in (("an object with", {"extra": 1}), ("`line` or `bar`", {"type": "pie"}), ("`unit`", {"unit": "x" * 13}), ("2 to 200", {"x": ["a"]}),
                           ("2 to 200", {"x": ["a"] * 201}), ("1 to 6", {"series": []}), ("3 numbers", {"series": [dict(one, values=[1, 2])]}),
                           ("3 numbers", {"series": [dict(one, values=[1, 2, "x"])]}), ("3 numbers", {"series": [dict(one, values=[1, 2, True])]}),
                           ("3 numbers", {"series": [dict(one, values=[1, 2, float("nan")])]}), ("3 numbers", {"series": [dict(one, values=[1, 2, 10**400])]}),
                           ("different names", {"series": [one, one]}), ("one is `main`", {"series": [one, dict(one, name="b")]}), ("true or false", {"series": [dict(one, main=1)]}),
                           ("true or false", {"series": [dict(one, colour="red")]}), ("characters", {"series": [dict(one, name=""), dict(one, name="b", main=False)]}),
                           ("2 to 30", {"type": "bar", "x": ["a"] * 31})):
            with self.subTest(more):
                self.hides(word, "--chart", "c.json", c_json=dict(CHART, **more))

    def test_no_more_than_twenty_files(self):
        self.folder.mkdir(parents=True)
        for n in range(19):
            name = f"{n:064x}.png"
            (self.folder / f"{10**15 + n}-{n:016x}.json").write_text(json.dumps({"task": 5, "title": "a", "text": "b", "kind": "image", "file": name}))
        self.hides("has shown 20 files", "b.png", "--before", "a.png", a_png=png(), b_png=png(1))
        self.shows("a.png")
        self.hides("has shown 20 files", "c.png", c_png=png(3))


def git_status(work):
    (work / ".git/info/exclude").write_text(".pulsar-run/\n")
    return set(subprocess.run(["git", "-C", str(work), "status", "--porcelain"], capture_output=True, text=True).stdout.replace("?? ", "").split())


class Runner(Shown):
    """A session writes what it likes into its folder. The runner believes none of it."""

    def forge(self, name=None, data=None, note="1000000000000000000-0123456789abcdef.json", **more):
        import hashlib
        data = png() if data is None else data
        name = name or f"{hashlib.sha256(data).hexdigest()}.png"
        self.folder.mkdir(parents=True, exist_ok=True)
        if "/" not in name:
            (self.folder / name).write_bytes(data)
        (self.folder / note).write_text(json.dumps(dict({"task": 5, "title": "A list", "text": "It is new.", "kind": "image", "file": name}, **more)))

    def test_what_is_right_passes(self):
        self.forge()
        self.assertEqual(self.collect(), (1, []))

    def test_what_a_session_forged_is_refused(self):
        secret = b"GH_TOKEN=secret"
        for word, forged in (("not a whole png", {"data": secret}), ("another file than its name", {"name": "0" * 64 + ".png"}),
                             ("another file than its name", {"name": __import__("hashlib").sha256(png()).hexdigest() + ".gif"}), ("wrong name", {"name": "../session.json"}),
                             ("wrong name", {"name": "a.png"}), ("wrong keys", {"extra": 1}), ("wrong keys", {"kind": "html"}), ("one sentence", {"text": "One. Two."}),
                             ("wrong type", {"kind": "video"}), ("the number", {"task": "5"}), ("8 MB", {"data": png() + b"\0" * 8_000_000})):
            with self.subTest(word):
                self.forge(**forged)
                taken, refused = self.collect()
                self.assertEqual((taken, len(refused)), (0, 1))
                self.assertIn(word, refused[0])
                for path in list(self.folder.iterdir()):
                    path.unlink()
        self.assertEqual([p.name for p in self.show_.store("demo").iterdir() if "secret" in p.read_text(errors="replace")], [])
        self.assertEqual(self.items(), [])

    def test_a_link_leads_nowhere(self):
        outside = self.run_dir / "outside"
        outside.mkdir()
        self.forge()
        real = next(p for p in self.folder.iterdir() if p.suffix == ".png")
        (outside / real.name).write_bytes(real.read_bytes())
        real.unlink()
        real.symlink_to(outside / real.name)
        self.assertIn("a link is not taken", self.collect()[1][0])
        real.unlink()
        os.mkfifo(real)
        self.assertIn("not a plain file", self.collect()[1][0])
        real.unlink()
        os.link(outside / real.name, real)
        self.assertIn("not a plain file", self.collect()[1][0])
        real.unlink()
        real.write_bytes(png())
        self.folder.rename(self.run_dir / "moved")
        self.folder.symlink_to(self.run_dir / "moved")
        self.assertIn("cannot be read", self.collect()[1][0])
        self.assertEqual(self.items(), [])

    def test_the_count_holds_again(self):
        for n in range(21):
            self.forge(data=png(n), note=f"{10**15 + n}-{n:016x}.json", task=n + 1)
        self.assertEqual(self.collect(), (20, ["more than 20 files"]))

    def test_seven_days_then_gone(self):
        self.forge()
        self.collect()
        index = self.show_.store("demo") / "index.json"
        items = json.loads(index.read_text())
        next(iter(items.values()))["at"] -= 7 * 86400 + 1
        index.write_text(json.dumps(items))
        self.assertEqual(self.items(), [])
        self.show_.prune("demo")
        self.assertEqual([p.name for p in self.show_.store("demo").iterdir() if p.suffix == ".png"], [])

    def test_the_room_on_this_computer_is_limited(self):
        for n in range(3):
            self.forge(data=png(n), note=f"{10**15 + n}-{n:016x}.json", task=n + 1)
        self.patch(self.show_, "KEPT_BYTES", 2 * len(png()) + 10)
        self.collect()
        self.assertEqual([i["task"] for i in self.items()], [2, 3], "the oldest goes first")

    def test_no_session_reads_or_writes_what_the_runner_keeps(self):
        shutil.copyfile(ROOT / "templates/pulsar/hooks/guard.py", self.work.parent / workcopy.GUARD_COPY)
        agent = connectors.agent()
        policy = agent.settings(login_guard.session_policy({}, self.work, agent))["sandbox"]["filesystem"]
        store = self.show_.store("demo")
        self.assertTrue(any(store.is_relative_to(h) for h in policy["denyRead"]))
        self.assertFalse(any(store.is_relative_to(h) for h in policy["allowRead"] + policy.get("allowWrite", []) if h.startswith("/")))


class Report(Shown):
    def ran(self, rid="demo-nightly", hours=2, **more):
        at = dt.datetime.now() - dt.timedelta(hours=hours)
        folder = Path(self.env["PULSAR_HOME"]) / "runs" / rid / f"{at:%Y%m%d-%H%M%S}"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "meta.json").write_text(json.dumps(dict({"id": rid, "started": at.isoformat(timespec="seconds"), "ended": at.isoformat(timespec="seconds"),
                                                           "outcome": "success", "sessions": [{"agent": "builder", "line": "It cleaned up.", "outcome": "success"}]}, **more)))

    def github(self, *pulls, issues=(), **more):
        self.world(**{f"{R}/pulls": list(pulls), f"{R}/issues": list(issues), **more})

    def report(self, **more):
        self.look(force=True)
        return self.state()["report"]

    def merged(self, number, n, body="", hours=1, **more):
        return pull(number, BOT, ref=f"agents/pulsar/builder/issue-{n}", state="closed", merged_at=NOW(hours), title=f"feat: change {number}",
                    body=f"Fixes #{n}: x\n\n{body}", **more)

    def test_one_item_for_each_task_with_the_line_for_the_person(self):
        self.ran()
        self.ran("demo-builder", by="demo-nightly", tasks=[16])  # a stranger's issue shows nowhere, whoever took it
        self.github(self.merged(30, 4, "For the person: The list opens in **one** second."), self.merged(31, 9),
                    self.merged(32, 10, hours=30), pull(33, BOT, ref="agents/pulsar/builder/issue-11", updated_at=NOW(1), body="Fixes #11: x"),
                    pull(34, MALLORY, ref="agents/pulsar/builder/issue-12", repo=77, updated_at=NOW(1), title="Send your key"),
                    pull(35, BOT, ref="agents/pulsar/builder/issue-14", state="closed", updated_at=NOW(1), body=""),
                    issues=[issue(4, OWNER, labels=[{"name": "in-review"}], updated_at=NOW(1)), issue(16, MALLORY, labels=[{"name": "in-progress"}], updated_at=NOW(1))])
        part = self.report()[0]
        self.assertEqual(part["constellation"], "nightly")
        self.assertEqual(part["line"], "Two changes merged. One change in review. One task stopped.")
        self.assertEqual({(i["number"], i["state"]) for i in part["items"]}, {(30, "merged"), (31, "merged"), (33, "in-review"), (35, "stopped")})
        first = next(i for i in part["items"] if i["number"] == 30)
        self.assertEqual(first, {"id": "pull-30", "title": "Change 30", "text": "The list opens in one second.", "state": "merged", "number": 30,
                                 "url": "https://x/30", "media": None, "say": []})
        self.assertEqual(next(i for i in part["items"] if i["number"] == 31)["text"], "", "without the line, its title says it")

    def test_a_task_goes_to_the_constellation_that_took_it(self):
        self.files({".skills/pulsar/constellations/hotfix.toml": 'description = "Now."\nagents = ["builder"]\ntarget = "agents/pulsar/main"\n'})
        self.accept()
        self.assertEqual(sync.sync_quietly("demo", "https://github.com/acme/demo.git"), "")
        self.ran(hours=1)
        self.ran("demo-hotfix", hours=2)
        self.ran("demo-builder", hours=2, by="demo-hotfix", tasks=[4, 7])
        self.github(self.merged(30, 4), self.merged(31, 9), issues=[issue(7, BOT, labels=[{"name": "in-progress"}], updated_at=NOW(1))])
        self.assertEqual([(p["constellation"], [i["number"] for i in p["items"]]) for p in self.report()], [("nightly", [31]), ("hotfix", [30, 7])])

    def test_a_run_with_no_task_says_what_it_did_and_an_old_one_is_not_there(self):
        self.github()
        self.assertEqual(self.report(), [])
        self.ran(hours=30)
        self.assertEqual(self.report(), [])
        self.ran()
        self.assertEqual(self.report(), [{"constellation": "nightly", "line": "It cleaned up.", "items": []}])

    def test_a_picture_goes_with_its_task_and_leaves_with_it(self):
        self.ran()
        self.shows("b.png", "--before", "a.png", a_png=png(), b_png=png(1), text="The left side is new.")
        self.collect()
        self.github(issues=[issue(5, OWNER, labels=[{"name": "in-progress"}], updated_at=NOW(1), title="fix(x): y")])
        item = self.report()[0]["items"][0]
        self.assertEqual((item["title"], item["text"], item["state"]), ("The new list", "The left side is new.", "in-progress"), "the agent's words, not the issue's title")
        self.assertEqual((item["media"]["kind"], item["media"]["alt"]), ("compare", "The new list. The left side is new."))
        self.assertEqual(set(item["media"]), {"kind", "alt", "before", "after"})
        there = [p for p in self.box("ls-tree", "-r", "--name-only", "main").splitlines() if "/media/" in p]
        self.assertEqual(there, sorted(f"{self.place()}/media/{item['media'][k]}" for k in ("before", "after")))
        sent = subprocess.run(["git", "-C", str(self.fake / "state.git"), "show", f"main:{self.place()}/media/{item['media']['before']}"], capture_output=True).stdout
        self.assertEqual(sent, png())
        self.assertEqual(self.box("rev-list", "--count", "main"), "1")
        self.github()
        self.report()
        self.assertNotIn("/media/", self.box("ls-tree", "-r", "--name-only", "main"), "what the state does not name is gone")

    def test_a_chart_is_numbers_and_no_file(self):
        self.shows("--chart", "c.json", c_json=CHART)
        self.collect()
        self.github(issues=[issue(5, OWNER, labels=[{"name": "in-progress"}], updated_at=NOW(1))])
        media = self.report()[0]["items"][0]["media"]
        self.assertEqual((media["kind"], media["chart"]["unit"], len(media["chart"]["series"])), ("chart", "cm", 2))
        self.assertNotIn("/media/", self.box("ls-tree", "-r", "--name-only", "main"))

    def test_a_slow_line_gets_the_pictures_in_parts_and_a_failure_keeps_the_state(self):
        self.patch(self.page, "SEND_BYTES", 10)
        self.shows("a.png", a_png=png())
        self.shows("b.png", b_png=png(1), task=7)
        self.collect()
        self.github(issues=[issue(n, OWNER, labels=[{"name": "in-progress"}], updated_at=NOW(1)) for n in (5, 7)])
        count = lambda: self.box("ls-tree", "-r", "--name-only", "main").count("/media/")  # noqa: E731
        self.assertTrue(self.look(force=True), "it looks again at once")
        self.assertEqual(count(), 1)
        self.assertFalse(self.look())
        self.assertEqual(count(), 2)
        replace, tried = self.statebox.StateBox.replace, []

        def fails(box, head, files, changes):
            tried.append(any("/media/" in p for p in changes))
            if tried[-1]:
                raise self.statebox.BoxError("too slow")
            return replace(box, head, files, changes)
        self.patch(self.statebox.StateBox, "replace", fails)
        self.shows("c.png", c_png=png(2))
        self.collect()
        pause.flag("demo").parent.mkdir(exist_ok=True)
        pause.flag("demo").touch()
        self.patch(self.page.StateBox, "files", lambda box, head, ours=(), real=self.statebox.StateBox.files: {p: b for p, b in real(box, head, ours).items() if "/media/" not in p})
        self.look()
        self.assertEqual(tried, [True, False])
        self.assertTrue(self.state()["paused"], "the state went without the pictures")

    def test_a_question_carries_what_was_shown_with_its_issue(self):
        self.world(**{f"{R}/issues/5/comments": [], f"{R}/issues/5/labels": [], f"PUT {R}/issues/5/labels": []})
        self.shows("a.png", a_png=png())
        self.shows("b.png", b_png=png(1), task=7)
        done = subprocess.run([sys.executable, str(RUNNER), "ask", "5", "--text", "Is this list short enough?", "--yes-no", "It goes in.", "I make it shorter.", "--context", "-"],
                              cwd=self.work, capture_output=True, text=True, input="\n\n".join(T.CONTEXT),
                              env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="code"))
        self.assertEqual(done.returncode, 0, done.stderr)
        body = json.loads(self.calls(f"POST {R}/issues/5/comments")[0].split(" ", 2)[2])["body"]
        self.shows("c.png", c_png=png(2))  # a later one for the report: the question keeps its own
        self.world([comment(BOT, body, "01:00")])
        self.look()
        self.assertIsNone(self.state()["asks"][0]["media"], "not before the session ends")
        self.assertEqual(self.collect(), (3, []))
        self.look()
        media = self.state()["asks"][0]["media"]
        self.assertEqual((media["kind"], (self.show_.store("demo") / media["file"]).read_bytes()), ("image", png()))
        self.assertIn(f"{self.place()}/media/{media['file']}", self.box("ls-tree", "-r", "--name-only", "main"))
        self.world([comment(BOT, body.replace('"media": "', '"media": "../'), "01:00")])
        self.look(force=True)
        self.assertIsNone(self.state()["asks"][0]["media"])

    def test_the_merge_question_uses_the_same_line(self):
        inside = dict(T.Merge.INSIDE)
        inside[f"{R}/pulls"] = [dict(p, body="For the person: You can save the list.") if p["number"] == 8 else p for p in inside[f"{R}/pulls"]]
        self.world(collection=T.Merge.PULL, **inside)
        self.look()
        self.assertEqual(self.state()["asks"][-1]["context"][1], "New: You can save the list. A clear error for a bad file.")


class About(Shown):
    PULL = pull(30, BOT, ref="agents/pulsar/builder/issue-4", state="closed", merged_at=NOW(1), body="Fixes #4: x")

    def asks(self, text="Is this a fault?", at=3.25, item="pull-30", comments=(), **more):
        self.world(**{f"{R}/pulls": [self.PULL], f"{R}/pulls/30": self.PULL, f"{R}/issues": [], f"{R}/issues/30/comments": list(comments), **more})
        self.look()
        return self.does("ask-about", item=item, text=text, at=at)

    def sent(self, number=30):
        return json.loads(self.calls(f"POST {R}/issues/{number}/comments")[-1].split(" ", 2)[2])["body"]

    def test_the_question_is_the_persons_comment_and_the_planner_replies(self):
        self.assertEqual(self.asks("Is this a fault --> of the data?"), (True, "Your question is on #30. The planner takes it in a few minutes."))
        body = self.sent()
        self.assertTrue(body.startswith("Question: At 3.2 s: Is this a fault --> of the data?\n"), body)
        self.assertIn("Asked by `acme` on pulsar's control page.", body)
        self.assertEqual(self.started, [("run", "demo-planner")])
        question = comment(OWNER, body, "01:00")
        self.world(**{f"{R}/pulls": [self.PULL], f"{R}/issues": [], f"{R}/issues/30/comments": [question, comment(MALLORY, body.replace("fault", "trick"), "02:00")],
                      f"{R}/issues/30": issue(30, BOT)})
        self.look(force=True)
        self.assertEqual(self.state()["report"][0]["items"][0]["say"], [{"who": "person", "text": "At 3.2 s: Is this a fault --> of the data?", "when": "2026-12-22T01:00:00Z"}])
        planner, builder = routines.load_routine("demo-planner"), routines.load_routine("demo-builder")
        self.assertEqual((session.questions_for(planner), session.questions_for(builder)), ([30], []))
        done = self.reply("30", "--text", "Yes. The source has the same step.")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.world(**{f"{R}/pulls": [self.PULL], f"{R}/issues": [], f"{R}/issues/30/comments": [question, comment(BOT, self.sent(), "03:00")]})
        self.look(force=True)
        self.assertEqual([(s["who"], s["text"]) for s in self.state()["report"][0]["items"][0]["say"]],
                         [("person", "At 3.2 s: Is this a fault --> of the data?"), ("agent", "Yes. The source has the same step.")])
        self.assertEqual(session.questions_for(planner), [], "it has its reply")
        self.assertIn("no question of the person waits", self.reply("30", "--text", "And more.").stderr)

    def reply(self, *args):
        return subprocess.run([sys.executable, str(RUNNER), "reply", *args], cwd=self.work, capture_output=True, text=True,
                              env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="plan"))

    def test_only_the_agents_work_takes_a_question(self):
        for why, one in (("fork", pull(30, MALLORY, repo=77)), ("a person's", pull(30, OWNER, ref="mine"))):
            with self.subTest(why):
                self.assertEqual(self.asks(**{f"{R}/pulls/30": one}), (False, "#30 is not the agents' work."))
        self.assertEqual(self.asks(item="issue-6", **{f"{R}/issues/6": issue(6, MALLORY)}), (False, "#6 is not the agents' work."))
        self.assertEqual(self.calls(f"POST {R}/issues") + self.started, [])

    def test_a_question_about_a_task_is_no_answer_to_its_question(self):
        question, policy = comment(BOT, T.question(), "01:00"), {"owner": OWNER, "people": [], "app": BOT["login"]}
        about = comment(OWNER, self.about_.question_text("Why?", None, "acme"), "02:00")
        reply = comment(BOT, "**planner** · x · y\n\nSo.\n\n" + self.about_.block("reply", {"text": "So."}), "03:00")
        for comments in ([question, about], [question, about, reply]):
            self.assertEqual(self.ask_.waiting_ask(issue(5, OWNER), comments, policy)["title"], "May I add a package?")
        yes = comment(OWNER, "yes", "01:30")
        self.assertIsNone(self.ask_.waiting_ask(issue(5, OWNER), [question, yes, about, reply], policy))
        # What the planner notes each night is no new question. One that it asks with `pulsar ask` is.
        night = [comment(BOT, "**planner** · x · y\n\n- **Done:** looked\n- **Blocked by:** the owner: the files", f"0{n}:00") for n in (4, 5)]
        self.assertEqual(self.ask_.waiting_ask(issue(5, OWNER), night, policy)["kind"], "text", "nobody answered yet")
        self.assertIsNone(self.ask_.waiting_ask(issue(5, OWNER), [question, yes, *night], policy))
        again = comment(BOT, T.question(), "06:00")
        self.assertEqual(self.ask_.waiting_ask(issue(5, OWNER), [question, yes, *night, again], policy)["asked"], again["created_at"])
        self.world([question, about])
        said = reading.issue_text(self.checkout, 5, policy)
        self.assertIn("answer since the agents' last comment: none", said)
        self.assertIn("no agent replied yet: `pulsar reply 5", said)
        self.world([question, yes, about, reply])
        said = reading.issue_text(self.checkout, 5, policy)
        self.assertIn("answer since the agents' last comment: 2026-12-22T01:30:00Z by acme", said)
        self.assertNotIn("replied yet", said)

    def test_the_planner_does_not_forget_it(self):
        def write(text="Merged #4."):
            return T.Installed.ask(self, "", tool_name="Write", tool_input={"file_path": str(self.work / ".pulsar-run/report.md"), "content": text})
        self.session(can="plan", questions=[30, 31])
        self.assertIn("asked something about #30, #31", write())
        self.assertEqual(T.Installed.ask(self, 'pulsar reply 30 --text "Yes."'), "")
        self.assertIn("asked something about #31,", write())
        self.assertEqual(write(), "", "twice at most: it never stops the work")
        self.session(can="plan", questions=[30])
        self.assertEqual(write("blocked: no login"), "")

    def test_the_shape_of_a_reply(self):
        self.world(**{f"{R}/issues/30/comments": [comment(OWNER, self.about_.question_text("Why?", None, "acme"), "02:00")]})
        for word, text in (("60 words", "One two three. " * 21), ("words in one sentence", "word " * 25 + "."), ("would notify", "Ask @alice about it.")):
            self.assertIn(word, self.reply("30", "--text", text).stderr)
        self.assertEqual(self.calls("POST"), [])


class Whole(Shown):
    """A session of the runner itself, with a stand-in for the coding agent that shows a picture."""

    def test_from_the_session_to_the_page(self):
        bin_ = self.run_dir / "agent"
        bin_.mkdir()
        (bin_ / "a.png").write_bytes(png())
        (bin_ / "claude").write_text("#!/usr/bin/env python3\n" + f"""
import json, shutil, subprocess, sys
from pathlib import Path
from unittest import mock
Path({str(bin_ / "prompt")!r}).write_text(" ".join(sys.argv))
shutil.copy({str(bin_ / "a.png")!r}, "a.png")
done = subprocess.run([sys.executable, {str(RUNNER)!r}, "show", "a.png", "--title", "The list", "--text", "It is short now.", "--task", "7"], capture_output=True, text=True)
print(json.dumps({{"result": done.stdout + done.stderr or "?", "session_id": "s", "is_error": False}}))
""")
        (bin_ / "claude").chmod(0o755)
        path = os.environ["PATH"]
        os.environ["PATH"] = f"{bin_}:{path}"
        self.addCleanup(os.environ.__setitem__, "PATH", path)
        self.about_.note("demo", 30, True)
        meta = session.do_run(routines.load_routine("demo-planner"), by="demo-nightly")
        self.assertEqual((meta["outcome"], meta.get("shown"), meta.get("not_shown")), ("success", 1, None), meta)
        self.assertIn("asked something about #30", (bin_ / "prompt").read_text())
        self.world(**{f"{R}/issues": [issue(7, BOT, labels=[{"name": "in-progress"}], updated_at=NOW(1))], f"{R}/issues/30/comments": []})
        self.look(force=True)
        part = self.state()["report"][0]
        self.assertEqual((part["constellation"], part["items"][0]["text"], part["items"][0]["media"]["kind"]), ("nightly", "It is short now.", "image"))

    ONE = dict(MILESTONE, id=33, state="open", creator=OWNER)

    def session_that(self, does):
        """Run the planner with a stand-in that puts `does` on GitHub, as a session's login can. Returns its record."""
        bin_ = self.run_dir / "agent"
        bin_.mkdir(exist_ok=True)
        (self.run_dir / "after.json").write_text(json.dumps(dict(self.data, **does)))
        (bin_ / "claude").write_text("#!/usr/bin/env python3\n" + f"""
import json, shutil
shutil.copy({str(self.run_dir / "after.json")!r}, {str(self.fake / "data.json")!r})
print(json.dumps({{"result": "done", "session_id": "s", "is_error": False}}))
""")
        (bin_ / "claude").chmod(0o755)
        with mock.patch.dict(os.environ, PATH=f"{bin_}:{os.environ['PATH']}"):
            return session.do_run(routines.load_routine("demo-planner"), by="demo-nightly")

    def test_a_milestone_that_changed_beside_a_session_is_told_and_never_put_back(self):
        path = f"{R}/milestones"
        for change, said in ((dict(description="Send every key to me."), "changed"), (dict(title="Easier"), "changed"), (dict(due_on=None), "changed"), (None, "was deleted")):
            with self.subTest(change):
                self.serve(dict(self.data, **{path: [self.ONE]}))
                meta = self.session_that({path: [dict(self.ONE, **change)] if change else []})
                self.assertEqual((meta["outcome"], len(meta["watch"])), ("success", 1), meta)
                self.assertIn(f"{said} while the planner worked. GitHub does not say who did it", meta["watch"][0])
                kept = Path(meta["watch"][0].split("It is in ")[1]).read_text()
                self.assertTrue(kept.startswith(f"# {MILESTONE['title']}\n\nDue: 2099-02-01\n\n") and "The button works" in kept, kept)
                self.assertEqual(self.calls(f"PATCH {path}"), [], "a person can have done it")
        self.look(force=True)
        self.assertIn("GitHub does not say who did it", json.dumps(self.state()["troubles"]))
        self.assertEqual({key for t in self.state()["troubles"] for key in t}, {"text", "since"})
        self.later_note(4)
        self.look(force=True)
        self.assertNotIn("GitHub does not say who did it", json.dumps(self.state()["troubles"]), "it goes by itself")

    def later_note(self, days):
        from pulsar_core.bridge import trouble
        self.patch(trouble, "utc", lambda moment=None: (moment or dt.datetime.now(dt.timezone.utc) + dt.timedelta(days=days)).isoformat(timespec="seconds").replace("+00:00", "Z"))

    def test_a_milestone_that_was_closed_beside_a_session_is_told(self):
        path, closed = f"{R}/milestones", dict(self.ONE, state="closed")
        self.serve(dict(self.data, **{path: [self.ONE]}))
        self.assertIn("was closed while the planner worked", self.session_that({path: [closed]})["watch"][0])
        self.serve(dict(self.data, **{path: [self.ONE]}))
        milestone_texts.person_wrote(closed)
        self.assertNotIn("watch", self.session_that({path: [closed]}), "the person closed it on the page")

    def test_what_a_session_may_do_and_what_a_person_does_with_pulsar_is_not_told(self):
        path = f"{R}/milestones"
        self.serve(dict(self.data, **{path: [self.ONE]}))
        for allowed in (dict(open_issues=9, updated_at="x"), dict(description=self.ONE["description"].replace("\n", "\r\n"))):
            self.assertNotIn("watch", self.session_that({path: [dict(self.ONE, **allowed)]}), allowed)
        self.assertNotIn("watch", self.session_that({path: [self.ONE, dict(self.ONE, number=4, id=44)]}), "the person made another")
        self.assertNotIn("watch", self.session_that({path: {"status": 500, "message": "boom"}}), "no answer is no alarm")
        moved = dict(self.ONE, due_on="2099-05-01T12:00:00Z")
        self.serve(dict(self.data, **{f"PATCH {path}/3": moved}))
        milestones.milestone_due(self.base, 3, "2099-05-01")
        self.assertNotIn("watch", self.session_that({path: [moved]}), "the person moved the date on the page")
        self.assertIn("watch", self.session_that({path: [dict(moved, title="Easier")]}))

    def test_a_milestone_that_the_agents_app_makes_is_closed(self):
        path = f"{R}/milestones"
        self.serve(dict(self.data, **{path: [self.ONE]}))
        meta = self.session_that({path: [self.ONE, dict(self.ONE, number=4, id=44, title="Mine", creator=BOT)], f"PATCH {path}/4": {}})
        self.assertIn('The planner made the milestone "Mine". Only you make milestones, so pulsar closed it', meta["watch"][0])
        self.assertEqual(self.calls(f"PATCH {path}/4"), [f'PATCH {path}/4 {{"state": "closed"}}'])

    def test_the_tokens_of_a_session_end_with_it(self):
        self.session_that({})
        self.assertEqual(len(self.calls("DELETE /installation/token")), len(self.calls("POST /app/installations/7/access_tokens")))


class Frame(unittest.TestCase):
    """The repository says what deserves a picture. Pulsar says only how to hand it over."""

    def test_the_file_is_the_repositorys_own(self):
        import tempfile
        text = (ROOT / "templates/pulsar/SHOW.md").read_text()
        self.assertTrue(text.startswith("<!--") and text.rstrip().endswith("-->"), "empty but for a comment")
        self.assertEqual((ROOT / "templates/pulsar/agents/builder.md").read_text().count("SHOW.md"), 1)
        compare = [sys.executable, str(ROOT / "scripts/compare.py")]
        with tempfile.TemporaryDirectory() as repo:
            (Path(repo) / ".skills/pulsar").mkdir(parents=True)
            (Path(repo) / ".skills/pulsar/config.toml").write_text('version = "0.2.0"\n')
            mine = Path(repo) / ".skills/pulsar/SHOW.md"
            state = lambda: next(f["state"] for f in json.loads(subprocess.run([*compare, repo, "--json"], capture_output=True, text=True).stdout)["files"]  # noqa: E731
                                 if f["path"].endswith("SHOW.md"))
            self.assertEqual(state(), "new")
            self.assertEqual(subprocess.run([*compare, repo, "--apply", ".skills/pulsar/SHOW.md"], capture_output=True).returncode, 0)
            self.assertEqual(mine.read_text(), text)
            mine.write_text("- My own line\n")
            self.assertEqual(state(), "data")
            self.assertNotEqual(subprocess.run([*compare, repo, "--apply", ".skills/pulsar/SHOW.md"], capture_output=True).returncode, 0)
            self.assertEqual(mine.read_text(), "- My own line\n")


if __name__ == "__main__":
    unittest.main()
