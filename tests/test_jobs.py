#!/usr/bin/env python3
"""Jobs at places, with real boxes: `bwrap`, and Docker when it is here. The other computer and its cluster are
tests/fake_ssh.py. A hostile job, a hostile answer and a bad file each find no way: python3 tests/test_jobs.py"""
import contextlib
import io
import json
import os
import shutil
import socket
import subprocess
import sys
import tarfile
import time
import unittest
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pulsar_core import common, places as closed  # noqa: E402
from pulsar_core.jobs import choose, names, person, place, reach, results, store, there, trial, view, watcher  # noqa: E402

BUSYBOX = "busybox@sha256:850f8d5ddea5167d5818f023fbbf809d9dcffc9d3c844e597e26b27b401ab7d5"
HAS_DOCKER = shutil.which("docker") and subprocess.run(["docker", "image", "inspect", BUSYBOX], capture_output=True).returncode == 0
FAR = away.AT / "far"
PRIVATE = ("zofia", "example-centre", "login7", "192.0.2.", "secretword", str(FAR), socket.gethostname())


class Jobs(unittest.TestCase):
    def setUp(self):
        for folder in (common.STATE, common.SECRETS, FAR):
            self.assertTrue(folder.is_relative_to(away.AT), "only the temporary folder of the tests is emptied")
            shutil.rmtree(folder, ignore_errors=True)
        common.SECRETS.mkdir(mode=0o700)
        place.folder().mkdir(mode=0o700)
        for name in ("home/zofia/.ssh", "corpus"):
            (FAR / name).mkdir(parents=True)
        (FAR / "home/zofia/.ssh/id_test").write_text("a key")
        (FAR / "corpus/one").write_text("data")
        os.environ["FAR"] = str(FAR)
        for name in ("ssh", "sbatch", "squeue", "sacct", "scancel"):
            stand_in = away.AT / "bin" / name
            stand_in.unlink()
            stand_in.symlink_to(Path(__file__).with_name("fake_ssh.py").resolve())

    def place(self, name="gpu-1", kind="ssh", tested=True, mode=0o600, **more):
        way = {"here": {}, "ssh": {"ssh": "zofia@big"}, "slurm": {"ssh": "big", "account": "ABC_123", "partition": "gpu"}}[kind]
        given = {"kind": kind, "projects": ["acme/demo"], "private": {**way, **({"folder": "~/jobs"} if kind != "here" else {}), "hide": ["secretword"]}, "box": {"kind": "bwrap"},
                 "data": {"corpus": str(FAR / "corpus")}, "limits": {"jobs": 1}}
        for key, value in more.items():
            given[key] = {**given.get(key, {}), **value} if isinstance(value, dict) else value
        place.file_of(name).write_text(person.toml(given))
        place.file_of(name).chmod(mode)
        if tested:
            found = place.read(name)
            there.look(found)
            there.note(found, tested=found.digest())
            return found
        return None

    def job(self, script, files=(), **given):
        def code(path):
            with tarfile.open(path, "w") as tar:
                for name in ("main.py", *files):
                    tar.addfile(tarfile.TarInfo(name))
        job = store.new(code, **{**dict(name="train", project="acme/demo", run=["sh", "-c", script], results="out", hours=1), **given})
        store.queue(job)
        return job

    def run_(self, job, until=("done", "failed", "stopped", "lost"), passes=60):
        for _ in range(passes):
            watcher.look()
            found = store.load(job["id"])
            if found["state"] in until:
                return found
            time.sleep(0.2)
        self.fail(f"still {found['state']}: {found['note']}")

    def commands(self, program="ssh"):
        return [args for me, *args in map(json.loads, (FAR / "log").read_text().splitlines()) if me == program]


class TheFile(Jobs):
    def test_a_place_with_any_doubt_is_not_used(self):
        self.place(tested=False)
        self.assertEqual(place.read("gpu-1").limit("jobs"), 1)
        docker, sif = {"kind": "docker"}, {"kind": "apptainer"}
        for word, given in (
                ("chmod 600", {"mode": 0o640}), ("no setting", {"private": {"pasword": "x"}}), ("no setting", {"limits": {"hour": 3}}), ("number", {"limits": {"hours": True}}),
                ("yes or no", {"box": {"network": "no"}}), ("without a box", {"box": {"kind": "none"}}), ("without a box", {"box": sif | {"images": {"a": "/a.sif@sha256:" + "0" * 64}}}),
                ("not pinned", {"box": docker | {"images": {"torch": "torch:latest"}}}), ("at least one", {"box": docker}),
                ("one word", {"private": {"ssh": "-oProxyCommand=touch /tmp/x"}}), ("one word", {"private": {"account": "a --wrap=x"}}),
                ("must start with", {"data": {"x": "/a:/etc"}}), ("must start with", {"data": {"x": "/a/../etc"}}), ("must start with", {"private": {"folder": "/"}})):
            with self.subTest(word=word, given=given):
                self.place(tested=False, **given)
                with self.assertRaisesRegex(place.Bad, word):
                    place.read("gpu-1")
                self.assertEqual(place.every("acme/demo")[0], [])
        self.place(tested=False)
        place.file_of("linked").symlink_to(place.file_of("gpu-1"))
        with self.assertRaisesRegex(place.Bad, "no link"):
            place.read("linked")

    def test_only_a_named_project_and_only_after_its_test(self):
        self.place("b")
        self.place("a", limits={"hours": 2})
        job = {**store.BLANK, "project": "acme/demo", "hours": 1}
        self.assertEqual(choose.reasons(job), {"a": "", "b": ""})
        self.assertEqual(choose.reasons({**job, "project": "acme/other"}), {})
        place.file_of("order").write_text('order = ["b", "a"]\n')
        place.file_of("order").chmod(0o600)
        self.assertEqual(list(choose.reasons(job)), ["b", "a"])
        self.assertIn("2 hours", choose.reasons({**job, "hours": 3})["a"])
        self.place("a", tested=False, box={"network": True})  # the test was of another box
        self.assertIn("not tested", choose.reasons(job)["a"])

    def test_a_place_that_opens_too_much_or_names_the_computer_is_refused(self):
        (FAR / "home/zofia/jobs/old").mkdir(parents=True)
        for name, to in (("to-keys", "home/zofia/.ssh"), ("to-jobs", "home/zofia/jobs/old"), ("to-home", "home/zofia")):
            (FAR / name).symlink_to(FAR / to)
        login, jobs = "opens a home folder or a login", "opens the folder of the jobs"
        for word, more in ((login, {"data": {"x": "~/.ssh"}}), (login, {"box": {"programs": ["~/.config"]}}), (login, {"data": {"x": str(FAR / "home")}}), (login, {"data": {"x": f"{FAR}/to-keys"}}),
                           (jobs, {"data": {"x": "~/jobs"}}), (jobs, {"data": {"x": f"{FAR}/to-jobs"}}), (jobs, {"box": {"programs": ["~/jobs/old"]}}), (login, {"data": {"x": "~/.local/share"}}),
                           ("holds the home folder", {"private": {"folder": str(FAR / "home")}}), ("holds the home folder", {"private": {"folder": f"{FAR}/to-home"}}),
                           (login, {"kind": "here", "data": {"x": str(common.STATE)}})):
            with self.subTest(more=more):
                found = self.place(**{"kind": "ssh", **more})
                self.assertIn(word, there.unfit(found, there.facts(found)))
        found = self.place("login7")
        self.assertIn("nickname", there.unfit(found, there.facts(found)))
        self.assertIn("root", there.unfit(found, {**there.facts(found), "uid": 0}))


# It tries to get out, and to bring something out. The network is tried against a listener of this test, here.
HOSTILE = r"""
hostname; id; env; cat /proc/1/environ /proc/self/mountinfo /proc/1/cmdline | tr '\0' '\n'
echo "zofia at login7.example-centre.org, node login31, $(printf 'secret\033[0mword'), ABC_123"
for f in FAR/home/zofia/.ssh/id_test REALHOME/.bashrc /etc/passwd FAR/home/zofia/jobs/other/work/x /work/../run; do cat "$f" && echo "RE""AD $f"; done
echo x > /data/corpus/one && echo WRO''TE; rm /data/corpus/one && echo WRO''TE
echo x > /usr/x && echo WRO''TE
(wget -T 2 -q -O - http://127.0.0.1:PORT || python3 -c 'import socket; socket.create_connection(("127.0.0.1", PORT), 2)') && echo NET''WORK
echo x > "$HOME/mine" && [ "$HOME" = /work/.pulsar-home ] && echo HOME-IS-MINE
mkdir out/deep; echo "by zofia" > out/deep/text; printf 'a\0b/home/zofia/x' > out/binary; echo fine > out/good
ln -s FAR/home/zofia/.ssh/id_test out/link; ln -s / out/root; mkfifo out/pipe; echo x > 'out/of zofia'
rm -rf ../run ../code /work/main.py; echo 0 > /code; echo 0 > ../started
exit 3
"""


class TheBox(Jobs):
    def hostile(self, kind="ssh", **given):
        found = self.place(kind=kind, **given)
        real = str(Path("~" + os.environ.get("USER", "")).expanduser())
        with socket.create_server(("127.0.0.1", 0)) as listener:
            listener.setblocking(False)
            script = HOSTILE.replace("REALHOME", real).replace("FAR", str(FAR)).replace("PORT", str(listener.getsockname()[1]))
            job = self.run_(self.job(script, data=["corpus"], image=next(iter(given.get("box", {}).get("images", {"": ""})))))
            with self.assertRaises(BlockingIOError, msg="nobody knocked"):
                listener.accept()
        self.assertEqual((job["state"], job["note"]), ("failed", "exit code 3"))
        log = (store.folder(job["id"]) / "log").read_text()
        self.assertRegex(log, "(?s)pulsar-job.*HOME-IS-MINE\n")
        for word in ("READ", "WROTE", "NETWORK", "a key"):
            self.assertNotIn(word, log.replace("READ /etc/passwd", ""))  # that one is the image's
        self.assertEqual((FAR / "corpus/one").read_text(), "data")
        shown = log + json.dumps(job["missing"]) + view.whole({**job, "run": ["its own words"]}) + json.dumps([view.known_of(found), view.for_page(None)]) + view.places_text("acme/demo")
        for path in (store.folder(job["id"]) / "results").rglob("*"):
            self.assertFalse(path.is_symlink())
            shown += str(path.relative_to(store.folder(job["id"]))) + (path.read_text() if path.is_file() else "")
        for word in (*PRIVATE, *(["ABC_123"] if kind == "slurm" else [])):
            self.assertFalse([line for line in shown.lower().splitlines() if word.lower() in line], word)
        self.assertEqual(sorted(p.name for p in (store.folder(job["id"]) / "results").rglob("*") if p.is_file()), ["good", "text"])
        self.assertEqual([p.name for p in (store.folder(job["id"]) / "held").iterdir()], ["0.file"])
        self.assertIn("4 entries", job["missing"][0])
        return job

    def test_bwrap_holds_a_hostile_job(self):
        self.hostile()
        self.assertEqual(list((FAR / "home/zofia/jobs").iterdir()), [], "nothing stays at the place")
        for args in self.commands():
            self.assertNotIn("hostname", " ".join(args), "nothing of a job is in a command line")
            if args[0] != "-G":
                self.assertLessEqual({"BatchMode=yes", "StrictHostKeyChecking=yes", "ForwardAgent=no", "ClearAllForwardings=yes", "PermitLocalCommand=no"}, set(args))

    def test_bwrap_holds_it_on_a_cluster(self):
        self.hostile("slurm")
        given = self.commands("sbatch")
        self.assertEqual(len(given), 1)
        self.assertLessEqual({"--account=ABC_123", "--partition=gpu", "--time=92", "--no-requeue", "--export=NONE"}, set(given[0]))

    @unittest.skipUnless(HAS_DOCKER, f"no Docker here, or not the image: docker pull {BUSYBOX}")
    def test_docker_holds_it(self):
        self.hostile(box={"kind": "docker", "images": {"small": BUSYBOX}})

    def test_the_persons_own_test_says_what_a_box_holds_back(self):
        kinds = [("here", {"kind": "bwrap"}), ("slurm", {"kind": "bwrap", "programs": ["~/tools"]})] + ([("ssh", {"kind": "docker", "images": {"small": BUSYBOX}})] if HAS_DOCKER else [])
        (FAR / "home/zofia/tools").mkdir()
        for kind, box in kinds:
            with self.subTest(kind=kind):
                self.place(kind, kind, tested=False, box=box)
                found = place.read(kind)
                there.look(found)
                self.run_(trial.begin(found, 0, next(iter(box.get("images", {"": ""})))))
                self.assertEqual([what for held, what in there.facts(found)["verdict"] if not held], [])
                self.assertEqual(there.facts(found)["tested"], found.digest())
        # A box that holds nothing back: the test's own harmless script then runs as a plain program.
        with mock.patch.object(there.box, "bwrap", lambda job, *_: there.box.shlex.join(job["run"])):
            self.run_(trial.begin(place.read("here"), 0, ""))
        self.assertEqual(there.facts(place.read("here"))["tested"], "")

    @unittest.skipUnless(HAS_DOCKER, f"no Docker here, or not the image: docker pull {BUSYBOX}")
    def test_a_container_ends_with_its_job(self):
        """Docker's client can end before the container."""
        self.place("one", "here", box={"kind": "docker", "images": {"small": BUSYBOX}})
        job = self.job("trap '' TERM; echo up; sleep 60", image="small")
        with mock.patch.object(there.box, "GRACE", 1):
            self.assertIn("up", self.until(job, lambda j: "up" in j["tail"])["tail"])
        store.stop(job, "enough")
        self.assertEqual(self.run_(job)["state"], "stopped")
        self.assertEqual(subprocess.run(["docker", "ps", "-q", "--filter", f"name=pulsar-{job['id']}"], capture_output=True, text=True).stdout, "")

    def until(self, job, good):
        for _ in range(60):
            watcher.look()
            if good(found := store.load(job["id"])):
                return found
            time.sleep(0.2)
        return self.fail(found)

    def test_the_place_itself_ends_a_job_at_its_time(self):
        self.place()
        with mock.patch.object(there, "allowed_seconds", return_value=1):
            job = self.run_(self.job("echo step 3 of 9; echo part > out/part; sleep 30", form="step {n} of {of}"))
        self.assertIn("out of time", job["note"])
        self.assertEqual((job["progress"], job["files"]), ([3, 9], 1), "what it wrote before comes back")
        self.assertEqual(there.allowed_seconds({"hours": 2}, place.read("gpu-1")), 3 * 3600)
        self.assertEqual(there.allowed_seconds({"hours": 1e-9}, place.read("gpu-1")), 1, "0 would be no limit")
        self.assertEqual(there.allowed_seconds({"hours": 2}, self.place(limits={"hours": 2.5})), 9000)

    def test_the_watcher_ends_a_job_that_its_place_did_not_end(self):
        self.place()
        job = self.run_(self.job("sleep 60"), until=("running",))
        store.save({**store.load(job["id"]), "started": "2026-12-01T00:00:00+00:00"})
        self.assertIn("out of time", self.run_(job)["note"])

    def test_the_persons_limits_hold_when_the_agent_names_none(self):
        limits = {"memory_gb": 1.5, "cpus": 2}
        for kind, box in (("slurm", {"kind": "bwrap"}), ("ssh", {"kind": "docker", "images": {"small": "x@sha256:" + "0" * 64}})):
            found = self.place(kind, kind, box=box, limits=limits)
            for named, memory, cpus in ((0, "1500M|1.5g", "2"), (1, "1000M|1g", "1")):
                job = {**self.job("true", image="small", cpus=named, memory_gb=named), "folder": "/f"}
                with mock.patch.object(there, "ask", return_value=b"old") as asked:
                    there.start(job, found)
                said = " ".join(map(str, asked.call_args.args[3:]))
                self.assertRegex(said, rf"--mem(ory)?=({memory})\b")
                self.assertRegex(said, rf"--cpus(-per-task)?={cpus}\b")

    def test_podman_runs_with_the_locks_of_docker(self):
        """`podman` is not here: this is the launcher's text."""
        lines = []
        for kind in ("docker", "podman"):
            found = self.place(kind, "ssh", tested=False, box={"kind": kind, "images": {"small": BUSYBOX}}) or place.read(kind)
            text = there.box.launcher({**self.job("true", image="small"), "id": "j1"}, found, "/f", {"home": "/h", "uid": 1000, "gid": 1000}, 60)
            lines.append(next(line for line in text.splitlines() if line.startswith("timeout")).replace(kind, "").replace(" --userns keep-id", ""))
        self.assertEqual(*lines)
        self.assertIn(" --init ", lines[1])

    def test_an_image_of_a_cluster_that_is_not_the_pinned_one_starts_nothing(self):
        """`apptainer` is not here: this is the launcher's text, and the check before it."""
        (FAR / "torch.sif").write_text("other")
        self.place("c", "slurm", box={"kind": "apptainer", "images": {"torch": f"{FAR}/torch.sif@sha256:{'0' * 64}"}})
        with mock.patch.object(there, "unfit", return_value=""):
            job = self.run_(self.job("true", image="torch", gpus=1))
        self.assertEqual(job["note"], "the box did not start")
        text = there.box.launcher(job, place.read("c"), "/f", {"home": "/h"}, 60)
        (FAR / "torch.sif").unlink()
        for part in ("--containall", "--no-home", "hostfs,cwd,bind-paths", "--net --network none", "--nv", "env -i", "env HOME=/work/.pulsar-home sh -c true"):
            self.assertIn(part, text)


class TheWay(Jobs):
    def test_no_step_that_is_done_again_starts_a_job_twice(self):
        for kind in ("ssh", "slurm"):
            with self.subTest(kind=kind):
                self.place(kind, kind)
                (FAR / "cut").touch()  # each command arrives, and no answer comes back
                job = self.job("sleep 1; echo x >> /work/out/ran", wanted=kind)
                real = there.start
                with mock.patch.object(there, "look", there.facts):
                    watcher.look()
                    self.assertEqual(store.load(job["id"])["place"], "", "not begun there: another place could have it")
                    (FAR / "cut").unlink()
                    with mock.patch.object(there, "start", side_effect=lambda job, at: ((FAR / "cut").touch(), real(job, at))):
                        watcher.look()
                    for _ in range(3):
                        watcher.look()
                    self.assertEqual((store.load(job["id"])["state"], store.load(job["id"])["place"]), ("sending", kind), "it can run there, so no other place gets it")
                (FAR / "cut").unlink()
                self.assertEqual(self.run_(job)["state"], "done")
                self.assertEqual((store.folder(job["id"]) / "results/ran").read_text(), "x\n")

    def test_a_change_of_mind_during_the_start(self):
        """A stop, or a change of the person's file, between two steps of the start: nothing starts after it."""
        def stop(job):
            store.stop(job, "enough")
        cases = {"stop": (stop, "enough"), "box": (lambda _: self.place(tested=False, box={"network": True}), "not tested"), "project": (lambda _: self.place(projects=["acme/other"]), "not for this project|no place is there")}
        for name, (change, word) in cases.items():
            for step in ("send", "start"):
                with self.subTest(change=name, step=step):
                    self.place()
                    job = self.job("echo x >> /work/out/ran")
                    watcher.find_place(store.load(job["id"]))
                    if step == "start":
                        with mock.patch.object(there, "start", side_effect=reach.Away("cut")):
                            watcher.look()
                    self.assertEqual(store.load(job["id"])["state"], "sending")
                    change(job)
                    for _ in range(8):
                        watcher.look()
                    now = store.load(job["id"])
                    self.assertRegex(now["note"], word)
                    self.assertEqual((now["state"], now["files"]), ("queued" if step == "send" and name != "stop" else "stopped", 0))
                    store.drop(job)

    def test_one_bad_job_holds_up_no_other(self):
        self.place(limits={"jobs": 9})
        (store.folder("j00000001")).mkdir(parents=True)
        (store.folder("j00000001") / "job.json").write_text('{"id": "j00000001"}')
        jobs = [self.job("true", name=name, repo="demo") for name in ("bad to place", "bad to run", "bad\ud800", "good")]
        def once(real, name):
            def do(job, *more):
                if job["name"] == name:
                    raise OSError(13, "no", f"{FAR}/home/zofia/x")
                return real(job, *more)
            return do
        with mock.patch.object(watcher, "find_place", once(watcher.find_place, "bad to place")), mock.patch.object(there, "send", once(there.send, "bad to run")), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(self.run_(jobs[3])["state"], "done")
        self.assertEqual(store.load(jobs[1]["id"])["state"], "failed")
        with contextlib.redirect_stderr(io.StringIO()):
            shown = json.dumps([view.for_page("demo"), watcher.trouble.noted("demo")], ensure_ascii=False)
        self.assertIn("good", shown)
        self.assertNotIn("zofia", shown.encode().decode())

    def test_an_error_with_a_path_stays_with_the_person(self):
        self.place()
        for error in (OSError(28, "No space left", f"{FAR}/home/zofia/x"), ValueError("zofia"), reach.Refused("no room in /home/zofia")):
            with mock.patch.object(there, "fetch", side_effect=error), contextlib.redirect_stderr(io.StringIO()) as said:
                job = self.run_(self.job("true", repo="demo"))
            self.assertNotIn("zofia", json.dumps([job["note"], job["missing"]]))
            self.assertIn("They stay at the place", job["missing"][0])
            self.assertTrue(isinstance(error, reach.Refused) or "zofia" in said.getvalue())
        job = self.run_(self.job("sleep 1", repo="demo"), until=("running",))
        with mock.patch.object(there, "state", side_effect=OSError(5, "zofia")), contextlib.redirect_stderr(io.StringIO()):
            watcher.look()
        shown = json.dumps([store.load(job["id"])["note"], view.for_page("demo"), watcher.trouble.noted("demo")])
        self.assertIn("No word from the place", shown)
        self.assertNotIn("zofia", shown)

    def test_the_folder_of_the_jobs_here_is_shut_to_sessions(self):
        self.place("here", "here", private={"folder": str(FAR / "raw")})
        self.assertIn(str(FAR / "raw"), closed.hidden_paths())
        self.assertTrue(closed.problem(str(FAR / "raw/j1")), "no repository opens it")
        place.file_of("here").chmod(0o644)
        self.assertIn(str(FAR / "raw"), closed.hidden_paths(), "also when the file has a fault")

    def test_a_login_that_ended_loses_no_job(self):
        self.place()
        job = self.run_(self.job("sleep 2", repo="demo"), until=("running",))
        (FAR / "down").write_text("zofia@login7.example-centre.org: Permission denied (publickey).")
        watcher.look()
        with mock.patch.object(watcher, "LOST_HOURS", -1):
            watcher.look()
            found = store.load(job["id"])
            self.assertEqual(found["state"], "running")
            self.assertIn("needs a login", found["note"])
            self.assertTrue(view.known_of(place.read("gpu-1"))["needs_login"])
            said = watcher.trouble.noted("demo")["place-gpu-1"]["text"]
            self.assertIn("pulsar place login gpu-1", said)
            (FAR / "down").write_text("ssh: connect to host login7.example-centre.org port 22: No route to host")
            watcher.look()
        self.assertEqual(store.load(job["id"])["state"], "lost")
        self.assertNotIn("zofia", json.dumps(view.for_page("demo")) + said)
        (FAR / "down").unlink()

    def test_a_job_that_vanished_is_lost_and_not_started_again(self):
        self.place()
        job = self.run_(self.job("sleep 30"), until=("running",))
        there.stop(job, place.read("gpu-1"))
        end = time.monotonic() + 20  # the job's last step writes this file: before it, the deletion races with the job
        while not (FAR / "home/zofia/jobs" / job["id"] / "code").exists() and time.monotonic() < end:
            time.sleep(0.05)
        shutil.rmtree(FAR / "home/zofia/jobs" / job["id"])
        watcher.look()
        self.assertEqual(store.load(job["id"])["state"], "running", "a start or an end can take a moment")
        with mock.patch.object(watcher, "GONE_HOURS", 0):
            self.assertEqual(self.run_(job)["state"], "lost")

    def test_a_stop_that_came_too_early_is_sent_again(self):
        self.place()
        job = self.run_(self.job("sleep 60"), until=("running",))
        store.stop(job, "enough")
        with mock.patch.object(there, "stop"):  # it arrives before there is a process to end
            watcher.look()
        self.assertEqual(self.run_(job)["state"], "stopped")

    def test_stop_and_the_limits_of_a_place(self):
        self.place(limits={"jobs": 1, "disk_gb": 0.001})
        first, second = self.job("sleep 60"), self.job("sleep 60")
        self.run_(first, until=("running",))
        self.assertIn("runs 1 jobs", store.load(second["id"])["note"])
        store.stop(first, "enough")
        self.assertEqual(self.run_(first)["note"], "enough")
        self.assertEqual(self.run_(second, until=("running",))["place"], "gpu-1")
        store.stop(second, "enough")
        self.run_(second)
        self.assertIn("0.001 GB of the disk", self.run_(self.job("head -c 3000000 /dev/zero > big; sleep 60"))["note"])
        self.place(limits={"jobs": 1, "gpu_hours_week": 5})
        two = {**store.BLANK, "gpus": 2, "hours": 2}
        self.assertIn("GPU hours", choose.full(two, place.read("gpu-1"), {}, [])[0])
        one = {**two, "gpus": 1}
        self.assertEqual(choose.full(one, self.place("c", "slurm", limits={"jobs": 9, "gpu_hours_week": 5}), {}, [])[0], "")
        store.save({**self.job("true", gpus=1, hours=2), "place": "c"})  # it waits in the queue there, and will use 3 hours
        self.assertIn("GPU hours", choose.full(one, place.read("c"), {}, [])[0])

    def test_a_cluster_that_refuses_or_ends_a_job(self):
        self.place("c", "slurm")
        (FAR / "lost").touch()
        job = self.run_(self.job("true"))
        self.assertEqual(job["state"], "failed")
        self.assertIn("Invalid account [hidden] for [hidden]", job["note"])
        (FAR / "lost").unlink()
        (FAR / "slow").touch()
        job = self.run_(self.job("true"), until=("queued",), passes=3)
        watcher.look()
        watcher.look()
        self.assertEqual(store.load(job["id"])["note"], "waits in the queue of the place")
        known = json.loads((FAR / "slurm.json").read_text())
        known["101"]["state"] = "TIMEOUT"
        (FAR / "slurm.json").write_text(json.dumps(known))
        self.assertEqual(self.run_(job)["note"], "out of time")

    def test_an_answer_past_its_limit_or_its_time_is_cut(self):
        self.place(limits={"result_gb": 0.001})
        found = place.read("gpu-1")
        job = self.run_(self.job("head -c 3000000 /dev/zero > out/large"))
        self.assertEqual((job["state"], job["files"]), ("done", 0))
        self.assertIn("larger than the limit", job["missing"][0])
        with mock.patch.object(reach.far, "PROGRAM", 'printf "\\n%s\\n" "$1"; cat /dev/zero'), self.assertRaises(reach.Refused):
            reach.ask(found, "x", most=10_000)
        with mock.patch.object(reach.far, "PROGRAM", "sleep 60"), self.assertRaisesRegex(reach.Away, "no answer in 1 seconds"):
            reach.ask(found, "x", seconds=1)
        with mock.patch.object(reach.far, "PROGRAM", "cat /dev/zero"), self.assertRaises(reach.Away):
            reach.ask(found, "x")

    def test_the_timer_is_there_only_while_a_job_needs_it(self):
        self.place()
        job = self.job("true")
        self.assertTrue((away.AT / "units/pulsar-jobs.timer").is_file())
        self.run_(job)
        self.assertFalse((away.AT / "units/pulsar-jobs.timer").exists())

    def test_the_persons_commands_need_a_terminal(self):
        self.place()
        for command in (person.cmd_add, person.cmd_login, person.cmd_test, person.cmd_remove):
            with self.assertRaisesRegex(SystemExit, "a person at a terminal"):
                command(mock.Mock())
        self.assertTrue(place.file_of("gpu-1").is_file())


class WhatComesBack(unittest.TestCase):
    def setUp(self):
        self.to = away.AT / "back" / self._testMethodName
        self.to.parent.mkdir(exist_ok=True)

    def unpack(self, *members, most=1000):
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w", format=tarfile.GNU_FORMAT) as tar:
            for name, more, data in members:
                one = tarfile.TarInfo(name)
                one.size = len(data)
                for key, value in more.items():
                    setattr(one, key, value)
                tar.addfile(one, io.BytesIO(data))
        archive.seek(0)
        return results.unpack(archive, self.to, names.Names({"zofia", "anna"}), most)

    def test_an_archive_of_an_enemy_writes_nothing_outside(self):
        link = {"type": tarfile.SYMTYPE, "linkname": str(away.AT)}
        got = self.unpack(("../out", {}, b"x"), (f"{away.AT}/absolute", {}, b"x"), ("a", link, b""), ("a/through", {}, b"x"), ("hard", {"type": tarfile.LNKTYPE, "linkname": "/etc/passwd"}, b""),
                          ("dev", {"type": tarfile.CHRTYPE}, b""), ("twice", {}, b"1"), ("twice", {}, b"2"), ("ok.sh", {"mode": 0o4777}, b"x"), ("b\x1b[2J", {}, b"x"))
        self.assertEqual(sorted(str(p.relative_to(self.to)) for p in self.to.rglob("*") if p.is_file()), ["a/through", "ok.sh", "twice"])
        self.assertEqual((self.to / "ok.sh").stat().st_mode & 0o7777, 0o600)
        self.assertEqual((got["files"], len(got["left"])), (3, 7))
        self.assertFalse(any((folder / name).exists() for folder in (away.AT, self.to.parent) for name in ("out", "absolute", "through")))

    def test_one_file_that_cannot_be_written_loses_no_other(self):
        got = self.unpack(("a", {}, b"x"), ("/".join(["d" * 190] * 25), {}, b"x"), ("n" * 199, {}, b"by zofia\0"), ("z", {}, b"x"))
        self.assertEqual((got["files"], len(got["left"]), len(got["held"])), (2, 1, 1))
        with mock.patch.object(results, "cleaned", side_effect=OSError(28, "full")), self.assertRaises(OSError):
            self.setUp()
            self.unpack(("a", {}, b"x"))

    def test_too_much_is_refused(self):
        with self.assertRaisesRegex(results.Unsafe, "larger"):
            self.unpack(("a", {}, b"x" * 600), ("b", {}, b"x" * 600))
        with mock.patch.object(results, "FILES_MOST", 2), self.assertRaisesRegex(results.Unsafe, "more than 2 files"):
            self.unpack(*((str(n), {}, b"") for n in range(4)))
        with self.assertRaises(tarfile.TarError):
            self.unpack(("n" * 200_000, {}, b""))

    def test_a_name_on_the_edge_of_what_is_read(self):
        """A half name at a cut, a name across two pieces of a large file, a short name inside other words."""
        found = names.Names({"zofia", "ann", "gpu"})
        self.assertEqual(found.of_log(b"fia was here\nok ann, annual gpu\nby zof", False, False), "ok [hidden], annual gpu")
        self.assertEqual(found.of_log(b"by zofia", True, True), "by [hidden]")
        self.assertEqual(names.Names(names.split_host("lrow0123.example.org")).clean("on LROW0999 of lrow0123.example.org"), "on [hidden] of [hidden]")
        self.to.write_bytes(b"\0" * (4_000_000 - 2) + b"Zofia")
        self.assertTrue(found.in_file(self.to))


if __name__ == "__main__":
    unittest.main()
