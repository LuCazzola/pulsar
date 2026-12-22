#!/usr/bin/env python3
"""The real page (web/) in a headless Chrome and the real loop of the runner, with tests/fake_github.py
between them: what the page sends is what the runner takes, and the other way round.
Run: python3 tests/test_page_to_computer.py (it needs web/ and Chrome or Chromium: CHROME=<path> names one)"""
import json
import sys
import unittest
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_bridge as T  # noqa: E402

try:
    import browser
except ImportError:
    browser = None
WEB, TOKEN = T.ROOT / "web", "github_pat_" + "x1" * 20
OPEN = {"Access-Control-Allow-Origin": "*", "Access-Control-Expose-Headers": "ETag"}


@unittest.skipUnless(browser and browser.CHROME and WEB.is_dir(), "it needs web/, tests/browser.py and Chrome")
class PageToComputer(T.Talks):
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
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
        return page

    def answered(self, page, sent):
        """The page's request reaches GitHub, the computer looks, and the page shows the outcome."""
        for _ in range(200):
            page.js("1")
            if "/requests/" in self.box("ls-tree", "-r", "--name-only", "main"):
                break
            T.time.sleep(0.05)
        else:
            self.fail("the page sent nothing: " + page.text())
        self.look()
        self.assertEqual(self.state()["results"][-1]["ok"], True, self.state()["results"][-1])
        page.says(sent)
        self.assertEqual(page.errors, [])

    def test_an_answer_a_setting_and_a_merge(self):
        work = dict(T.Merge.PULL, created_at="2099-01-01T00:00:00Z")  # the oldest question comes first
        self.world([T.comment(T.BOT, T.question(best=0), "01:00")], work, **{f"POST {T.R}/statuses/{T.SHA}": {}})
        self.look(force=True)
        page = self.signed()
        page.says("May I add a package?")
        page.says(T.CONTEXT[0])
        page.says(T.EFFECTS[1]["effect"])
        page.press("Yes")
        page.press("Confirm")
        self.answered(page, "Your answer is on #5.")
        self.assertIn("Answer: yes", self.calls(f"POST {T.R}/issues/5/comments")[0])
        # The question is still in the fake's list: the comment did not change it. The merge is the next one.
        self.world([T.comment(T.BOT, T.question(best=0), "01:00"), T.comment(T.OWNER, "yes", "02:00")], work, **{f"POST {T.R}/statuses/{T.SHA}": {}})
        self.look(force=True)
        page.says("Merge the agents' work into main?")
        page.press("Yes, merge")
        page.press("Confirm")
        self.answered(page, "#20 is merged.")
        self.assertEqual(json.loads(self.calls("PUT /repos/acme/demo/pulls/20/merge")[0].split(" ", 2)[2])["sha"], T.SHA)
        page.js("location.hash = 'stars'")
        page.says("Builds at night.")
        page.press("Nightly timer")
        self.answered(page, "nightly is off.")
        self.assertFalse(self.state()["constellations"][0]["on"])

    def test_a_talk_from_the_wish_to_the_milestone(self):
        self.says(T.ASK, T.DRAFT)
        page = self.signed()
        page.js("location.hash = 'work/new'")
        page.says("What do you want?")
        page.type("#answer", "Save the list")
        page.press("Start")
        self.answered(page, "The planner thinks.")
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
        self.assertEqual(json.loads(self.calls(f"POST {T.R}/milestones")[0].split(" ", 2)[2])["title"], "Export works")


# Only the tests above: those of the classes it builds on run in their own file.
for name in [n for n in dir(T.Talks) if n.startswith("test_")]:
    setattr(PageToComputer, name, None)
if __name__ == "__main__":
    unittest.main()
