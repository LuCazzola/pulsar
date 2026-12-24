#!/usr/bin/env python3
"""The real page (web/) in a headless Chrome and the real loop of the runner, with tests/fake_github.py
between them: what the page sends is what the runner takes, and the other way round.
Run: python3 tests/test_page_to_computer.py (it needs web/ and Chrome or Chromium: CHROME=<path> names one)"""
import base64
import datetime as dt
import json
import re
import subprocess
import time
import unittest
import urllib.error
import urllib.request

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import BOT, OWNER, R, ROOT, SHA, comment, issue, pull
from helpers_bridge import ASK, CONTEXT, DRAFT, EFFECTS, Interview, MERGE, asked_text, reply_block

from pulsar_core.bridge import inbox, signin  # noqa: E402
from pulsar_core.jobs import store  # noqa: E402

try:
    import browser
except ImportError:
    browser = None
WEB, TOKEN = ROOT / "web", "github_pat_" + "x1" * 20
# A picture or a short video that the browser itself makes, as base64.
DRAW = """(async type => {
  const c = document.createElement('canvas'), g = c.getContext('2d'), wait = ms => new Promise(r => setTimeout(r, ms * window.speed));
  c.width = 64; c.height = 48;
  const draw = n => { g.fillStyle = `rgb(${n * 20 %% 255}, 90, 200)`; g.fillRect(0, 0, 64, 48); };
  draw(0);
  let blob = await new Promise(r => c.toBlob(r, type));
  if (type.startsWith('video')) {
    const m = new MediaRecorder(c.captureStream(20), {mimeType: type}), parts = [];
    m.ondataavailable = e => parts.push(e.data);
    m.start();
    for (let n = 0; n < 30; n++) { draw(n); await wait(40); }
    await new Promise(r => { m.onstop = r; m.stop(); });
    blob = new Blob(parts);
  }
  return btoa(String.fromCharCode(...new Uint8Array(await blob.arrayBuffer())));
})('%s')"""
OPEN = {"Access-Control-Allow-Origin": "*", "Access-Control-Expose-Headers": "ETag"}


@unittest.skipUnless(browser and browser.CHROME and WEB.is_dir(), "it needs web/, tests/browser.py and Chrome")
class PageToComputer(Interview):
    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.address, cls.chrome = browser.serve(WEB), browser.Browser()
        cls.addClassCleanup(cls.chrome.close)

    def api(self, request):
        """What the browser asks of api.github.com goes to the fake GitHub, with the page's own token."""
        if request["method"] == "OPTIONS":
            return 204, {**OPEN, "Access-Control-Allow-Headers": "authorization, content-type, if-none-match, x-github-api-version",
                         "Access-Control-Allow-Methods": "GET, PUT"}, b""
        heads = {k: v for k, v in request["headers"].items() if k.lower() in ("authorization", "if-none-match", "content-type")}
        ask = urllib.request.Request(self.env["PULSAR_GITHUB_API"] + request["url"].removeprefix("https://api.github.com"), method=request["method"],
                                     data=request.get("postData", "").encode() or None, headers=heads)
        try:
            answer = urllib.request.urlopen(ask)
        except urllib.error.HTTPError as error:
            answer = error
        return answer.status, {**OPEN, "Content-Type": "application/json", "ETag": answer.headers.get("ETag") or ""}, answer.read()

    def signed(self):
        page = browser.Page(self.chrome, self.address + "/", self.api)
        self.addCleanup(page.close)
        page.js(f"location.hash = 's={signin.seal(TOKEN + ' 2099-01-01', 'ABCD2345', bytes(16))}'")
        page.wait("!!document.querySelector('input[name=code]')")
        page.type("input[name=code]", "ABCD2345")
        page.press("Go on")
        page.says("You sign in as acme.")
        for name in ("password", "again"):
            page.type(f"input[name={name}]", "tide pool 47 Lamp")
        page.press("Save")
        return page

    def answered(self, page, said, ok=True):
        """The page's request reaches GitHub, and the computer does it and says so."""
        for _ in range(200):
            page.js("1")
            if "/requests/" in self.box("ls-tree", "-r", "--name-only", "main"):
                break
            time.sleep(0.05)
        else:
            self.fail("the page sent nothing: " + page.text())
        self.look()
        self.assertEqual(self.state()["results"][-1]["ok"], ok, self.state()["results"][-1])
        self.assertIn(said, self.state()["results"][-1]["text"])
        self.assertEqual(page.errors, [])

    def test_an_answer_a_setting_and_a_merge(self):
        work = dict(MERGE, created_at="2099-01-01T00:00:00Z")  # the oldest question comes first
        self.world([comment(BOT, asked_text(best=0), "01:00")], work, **{f"POST {R}/statuses/{SHA}": {}})
        self.look(force=True)
        page = self.signed()
        page.says("May I add a package?")
        page.says(CONTEXT[0])
        page.says(EFFECTS[1]["effect"])
        page.press("Yes")
        page.press("Confirm")
        self.answered(page, "Your answer is on #5.")
        self.assertIn("Answer: yes", self.calls(f"POST {R}/issues/5/comments")[0])
        # The question is still in the fake's list: the comment did not change it. The merge is the next one.
        self.world([comment(BOT, asked_text(best=0), "01:00"), comment(OWNER, "yes", "02:00")], work, **{f"POST {R}/statuses/{SHA}": {}})
        self.look(force=True)
        page.says("Merge the agents' work into main?")
        self.assertEqual(page.js("[...document.links].find(a => a.textContent.startsWith('OK')).href"), "https://github.com/acme/demo/pull/20")
        page.js("document.addEventListener('click', e => e.target.closest('a[target]') && e.preventDefault())")
        page.press("OK")
        page.says("waits for your merge")
        merged = dict(work, state="closed", merged_at="2099-01-02T00:00:00Z", base={"ref": "done"})  # the person did it on GitHub. The fake lists open and closed ones together: the base keeps it out of the open ones
        self.world([comment(OWNER, "yes", "02:00")], **{f"{R}/pulls": [merged], f"{R}/pulls/20": merged})
        self.look(force=True)
        page.wait("!document.body.innerText.includes('waits for your merge')")
        self.assertEqual(self.calls("PUT /repos/acme/demo/pulls/20/merge"), [])
        page.js("location.hash = 'stars'")
        page.says("Builds at night.")
        page.press("Nightly timer")
        self.answered(page, "nightly is off.")
        self.assertFalse(self.state()["constellations"][0]["on"])

    def test_a_question_about_a_job_and_its_stop(self):
        job = store.new(lambda path: path.write_bytes(b""), name="train base", run=["true"], results="out", hours=4, repo="demo", state="running", note="", started=store.now(), tail="step 4")
        self.addCleanup(store.drop, job)
        store.save(job)
        self.look(force=True)
        page = self.signed()
        page.press("See it")
        self.says({"answer": "It is at step 4.", "stop": False})
        page.press("Ask about train base")
        page.type("textarea", "How far is it?")
        page.press("Send")
        self.answered(page, "The agent reads the log")
        for thread in list(self.talks.RUNNING.values()):
            thread.join()
        self.look()
        page.says("It is at step 4.")
        page.press("Stop train base")
        page.press("Yes, stop it")
        self.answered(page, "is being stopped")
        page.says("Is being stopped.")
        self.assertTrue(store.stopping(job))

    def test_a_report_with_each_medium_and_a_question_about_a_moment(self):
        from pulsar_core.bridge import show
        page, folder = self.signed(), self.work / ".pulsar-run/show"
        made = {kind: page.js(DRAW % kind) for kind in ("video/webm", "image/png", "image/webp")}
        folder.mkdir(parents=True)
        items = ((7, {"kind": "video", "file": "video/webm"}), (8, {"kind": "compare", "before": "image/png", "after": "image/webp"}), (9, {"kind": "image", "file": "image/webp"}),
                 (10, {"kind": "chart", "chart": {"type": "bar", "unit": "s", "x": ["old", "new"], "series": [{"name": "time", "values": [4.0, 1.5]}]}}),
                 (5, {"kind": "image", "file": "image/png"}))
        for n, (task, medium) in enumerate(items):  # as `pulsar show` leaves it, then the runner's own check
            for key, kind in medium.items():
                if key != "chart" and kind in made:
                    data = base64.b64decode(made[kind])
                    medium[key] = show.checked(data, kind)
                    (folder / medium[key]).write_bytes(data)
            item = dict({"task": task, "title": f"Result {task}", "text": f"You see number {task}."}, **medium)
            (folder / f"{10**15 + n}-{show.id_of(item)}.json").write_text(json.dumps(item))
        asked = show.attach(self.work, 5)
        self.assertEqual(show.collect("demo", self.work, "nightly"), (5, []))
        now = dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds")
        done = pull(30, BOT, ref="agents/pulsar/builder/issue-7", state="closed", merged_at=now, title="feat: x",
                      body="Fixes #7: x\n\nFor the person: The boat moves with the water.")
        issues = [issue(5, OWNER, labels=[{"name": "ready-for-human"}], updated_at=now),
                  *[issue(n, BOT, labels=[{"name": "in-progress"}], updated_at=now) for n in (8, 9, 10)]]
        question = comment(BOT, asked_text(best=0).replace("pulsar-ask {", f'pulsar-ask {{"media": "{asked}", '), "01:00")
        world = {f"{R}/issues": issues, f"{R}/pulls": [done], f"{R}/pulls/30": done}
        self.world([question], **world, **{f"{R}/issues/30/comments": []})
        self.look(force=True)
        page.says("May I add a package?")
        page.wait("document.querySelector('.one .med img')?.naturalWidth === 64")
        page.js("location.hash = 'report'")
        page.wait("!!document.querySelector('.report .res')")
        page.js("document.querySelectorAll('.report details').forEach(d => d.open = true)")
        for words in ("The boat moves with the water.", "One change merged. One task waits for you. Three tasks in progress.", "Result 8", "You see number 10."):
            page.says(words)
        page.wait("document.querySelector('video')?.videoWidth === 64")
        for wanted in ("img[alt^='Before: Result 8']", "img[alt^='After: Result 8']", "img[alt^='Result 9']"):
            page.js(f'document.querySelector("{wanted}").scrollIntoView()')
            page.wait(f'document.querySelector("{wanted}").naturalWidth === 64')
        self.assertTrue(page.js("!!document.querySelector('.cw svg')"))
        self.assertNotIn("did not load", page.js("[...document.querySelectorAll('.med')].filter(e => e.dataset.state !== 'here').map(e => e.innerText).join()"))
        page.js("document.querySelector('video').scrollIntoView()")
        page.wait("document.querySelector('video').currentTime > .2")
        page.press("Ask about it: X")
        page.type("#answer", "Is this too fast?")
        page.press("Send")
        self.answered(page, "Your question is on #30.")
        body = json.loads(self.calls(f"POST {R}/issues/30/comments")[0].split(" ", 2)[2])["body"]
        self.assertRegex(body, r"^Question: At \d+\.\d s: Is this too fast\?\n")
        self.world([question], **world, **{f"{R}/issues/30/comments": [
            comment(OWNER, body, "01:00"), comment(BOT, "**planner** · nightly 2026-12-22 02:00 · x\n\nNo.\n\n" + reply_block("No. It is as fast as the water."), "02:00")]})
        self.look(force=True)
        page.says("No. It is as fast as the water.")
        self.assertEqual(page.errors, [])

    def test_a_talk_from_the_wish_to_the_milestone(self):
        self.says(ASK, DRAFT)
        page = self.signed()
        page.js("location.hash = 'work/new'")
        page.says("What do you want?")
        page.type("#answer", "Save the list")
        page.press("Start")
        self.answered(page, "The planner reads the project.")
        page.says("The planner thinks.")
        self.settle()
        page.says("Who uses the export first?")
        page.press("A script")
        page.press("Confirm")
        self.answered(page, "")
        self.settle()
        page.says("Create this milestone?")
        page.says("A user can save the list as a file.")
        page.press("Create")
        self.answered(page, 'The milestone "Export works" is created.')
        self.assertEqual(json.loads(self.calls(f"POST {R}/milestones")[0].split(" ", 2)[2])["title"], "Export works")


class PageAlone(unittest.TestCase):
    """The page's own suite in JavaScript, tests/page/. It stays when Python goes, so nothing in it reads Python."""

    def test_the_browser_suite_passes_and_knows_the_requests_of_the_runner(self):
        for name, keys in json.loads((ROOT / "tests/page/requests.json").read_text()).items():
            self.assertEqual(keys, sorted(inbox.SHAPES[name]), name)
        start = time.monotonic()
        done = subprocess.run(["node", "--test", "tests/page/"], cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=300)
        broken = re.findall(r"^ *not ok .*?^ *\.\.\.$", done.stdout, re.M | re.S)  # each case that failed, whole
        said = "\n".join([*broken, done.stdout[-250:], done.stderr[-2000:], f"{time.monotonic() - start:.1f} s"])
        self.assertEqual(done.returncode, 0, said)
        count = {word: int(n) for word, n in re.findall(r"^\W*(pass|fail|skipped|todo) (\d+)$", done.stdout, re.M)}
        self.assertGreaterEqual(count["pass"], 13, said)
        self.assertEqual((count["fail"], count["skipped"], count["todo"]), (0, 0, 0), said)
        shown = []  # TEMPORARY: three timed runs in the log
        for _ in range(3):
            start = time.monotonic()
            out = subprocess.run(["node", "--test", "tests/page/"], cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=300).stdout
            shown += [f"RUN {time.monotonic() - start:.1f} s", *re.findall(r"^ *(?:not )?ok .*|^# (?:pass|fail) .*|^ *# fails without.*|^ *duration_ms.*", out, re.M)]
        self.fail("\n".join([subprocess.run(["node", "--version"], capture_output=True, text=True).stdout, *shown[:32], *[x for x in shown[32:] if x[0] in "R#"]]))


if __name__ == "__main__":
    unittest.main()
