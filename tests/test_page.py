"""Tests the control page (web/) in a headless Chrome, against a GitHub that lives in this file.
Run: python3 tests/test_page.py [name ...]     (it needs Chrome or Chromium: CHROME=<path> names one)
     python3 tests/test_page.py --shots <folder>   also writes a picture of each screen"""
import base64
import datetime
import functools
import hashlib
import json
import pathlib
import re
import sys
import unittest

import away  # noqa: F401  (first: it moves the tests away from this computer)

import browser  # noqa: E402
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from pulsar_core import lines  # noqa: E402
from pulsar_core.bridge import signin  # noqa: E402

WEB = pathlib.Path(__file__).resolve().parents[1] / "web"
TOKEN = "github_pat_" + "x1" * 20
PASSWORD, CODE = "tide pool 47 Lamp", "ABCD2345EFGH"
SHOTS = None
HEAD = "c" * 40
# The files of the example: two pictures and a clip, under the names that a real state repository gives them.
EXAMPLE = {k[64:]: base64.b64decode(v) for k, v in re.findall(r"'(\w{64}\.\w+)': '([^']+)'", (WEB / "js/demo-media.js").read_text())}
FILES = {hashlib.sha256(v).hexdigest() + k: v for k, v in EXAMPLE.items()}
IMAGE, CLIP = next(n for n in FILES if n.endswith(".webp")), next(n for n in FILES if n.endswith(".mp4"))


def stamp(minutes=0):
    return (datetime.datetime.now(datetime.UTC) - datetime.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%SZ")


def state(**more):
    """A small state.json, each field of the contract present."""
    agent = {"id": "builder", "harness": "h1", "model": "m1", "effort": "high", "method": "lion", "methods": ["lion", "duo"], "max_minutes": 120, "max_tasks": 3}
    return {
        "v": 1, "written": stamp(), "repo": "me/app", "runner": "0.3.17", "paused": False,
        "available": {"agents": [{"id": "h1", "name": "Harness One", "ready": True, "why_not": "", "models": [{"id": "m1", "name": "Model One"}, {"id": "m2", "name": "Model Two"}], "efforts": ["high", "low"]},
                                 {"id": "h2", "name": "Harness Two", "ready": False, "why_not": "Not installed.", "models": [], "efforts": []}],
                      "accounts": [{"id": "a1", "name": "personal"}]},
        "asks": [{"id": "issue-12", "kind": "yes-no", "title": "May we?", "context": ["We tried it.", "It waits for you."], "media": None,
                  "options": [{"text": "Yes", "effect": "It goes on."}, {"text": "No", "effect": "It stops."}], "best": 0, "url": "https://github.com/me/app/issues/12", "asked": stamp(9), "head": "a" * 40}],
        "constellations": [{"id": "nightly", "does": "Builds.", "on": True, "by_hand": False, "schedule": "*-*-* 22:30:00", "timezone": "", "next": "", "rounds": 3,
                            "loop": ["builder", "reviewer"], "agents": [agent, {**agent, "id": "reviewer", "methods": ["lion"]}], "running": None}],
        "milestones": [{"number": 7, "short": "Fast", "title": "", "plain": "It is fast.", "done_when": ["It is."], "done": 1, "total": 2, "due": "2027-02-21", "url": "https://github.com/me/app/milestone/7"}],
        "tasks": [], "merged": [], "runs": [], "talks": [], "report": [], "results": [], **more}


def item(name="r1", **more):
    return {"id": name, "title": f"Title {name}", "text": "It works.", "state": "merged", "number": 5, "url": "https://github.com/me/app/pull/5", "media": None, "say": [], **more}


def report(*items):
    return [{"constellation": "nightly", "line": "One change merged.", "items": list(items)}]


def job(name="Train", **more):
    return {"id": "j0000000a", "name": name, "issue": 5, "place": "attic", "state": "running", "note": "", "gpus": 1, "progress": [4, 10], "asked": stamp(100), "started": stamp(90), "ended": "", "hours": 4, "most": 6,
            "files": 0, "stopping": False, "say": [], "thinking": False, "why": "", **more}


def spot(name="attic", **more):
    return {"name": name, "kind": "ssh", "about": "One GPU.", "jobs": 0, "jobs_most": 1, "gpus": [], "away": "", "needs_login": False, "ready": True, **more}


class GitHub:
    """The part of api.github.com that the page may use. Anything else is noted in `wrong`."""

    def __init__(self, **files):
        self.states = {k.replace("__", "/"): v for k, v in files.items()} or {"me/app": state()}
        self.requests, self.wrong, self.token, self.files, self.fetched, self.to = [], [], TOKEN, dict(FILES), [], []
        self.reads = self.unchanged = self.conflicts = self.edition = 0
        self.private = ["me/pulsar-state"]
        self.down = self.no_repo = self.empty = self.read_only = self.limited = False
        self.obey, self.login = None, "me"
        self.releases, self.asked_with = [], []  # pulsar's own public tags

    def change(self, repo="me/app", **more):
        self.states[repo].update(written=stamp(), **more)
        self.edition += 1

    def result(self, ok=True, text="Done.", at=-1, **more):
        body = self.requests[at]
        self.change(results=[*self.states["me/app"]["results"], {"id": body["id"], "ok": ok, "text": text}], **more)

    def __call__(self, request):
        method, path = request["method"], request["url"].removeprefix("https://api.github.com")
        heads = {k.lower(): v for k, v in request["headers"].items()}
        open_to_all = {"Access-Control-Allow-Origin": "*", "Access-Control-Expose-Headers": "ETag, X-RateLimit-Remaining, X-RateLimit-Reset, Retry-After"}

        def say(status, body=None, **more):
            return status, {**open_to_all, "Content-Type": "application/json", **{k.replace("_", "-"): v for k, v in more.items()}}, json.dumps(body or {}).encode()
        if self.down:
            return None
        if method == "OPTIONS":
            return 204, {**open_to_all, "Access-Control-Allow-Headers": "authorization, content-type, if-none-match, x-github-api-version", "Access-Control-Allow-Methods": "GET, POST, PATCH, PUT, DELETE"}, b""
        if path == "/repos/LuCazzola/pulsar/git/matching-refs/tags/v" and self.releases:
            self.asked_with.append(heads)
            return say(200, [{"ref": f"refs/tags/v{v}"} for v in self.releases])
        if heads.get("authorization") != f"Bearer {self.token}":
            return say(401)
        if self.limited:
            return say(403, x_ratelimit_remaining="0", x_ratelimit_reset="0")
        home = "/repos/me/pulsar-state"
        if (method, path) == ("GET", "/user"):
            return say(200, {"login": self.login})
        if (method, path) == ("GET", "/user/repos?visibility=private&per_page=100"):
            return say(200, [{"full_name": n.replace("me/", f"{self.login}/"), "private": True} for n in self.private])
        if self.no_repo:
            return say(404)
        if (method, path) == ("GET", home):
            return say(200, {})
        if (method, path) == ("GET", f"{home}/git/trees/main?recursive=1"):
            return say(409) if self.empty else say(200, {"tree": [{"path": f"{r}/state.json"} for r in self.states] + [{"path": "../../state.json"}, {"path": "README.md"}]})
        if method == "GET" and (m := re.fullmatch(home + r"/contents/([\w.]+/\w+)/state\.json\?ref=main", path)):
            self.reads += 1
            if m[1] not in self.states:
                return say(404)
            etag = f'"{m[1]}{self.edition}"'
            if heads.get("if-none-match") == etag:
                self.unchanged += 1
                return 304, {**open_to_all, "ETag": etag}, b""
            return say(200, self.states[m[1]], ETag=etag)
        if method == "GET" and (m := re.fullmatch(home + r"/contents/me/app/media/([0-9a-f]{64}\.\w+)\?ref=main", path)):
            self.fetched.append(m[1])
            return (200, {**open_to_all, "Content-Type": "text/html"}, self.files[m[1]]) if m[1] in self.files else say(404)
        if method == "PUT" and (m := re.fullmatch(home + r"/contents/([\w.]+/\w+)/requests/([0-9a-f-]{36})\.json", path)):
            if self.read_only:
                return say(403)
            if self.conflicts:
                self.conflicts -= 1
                return say(409)
            sent = json.loads(request["postData"])
            body = json.loads(base64.b64decode(sent["content"]))
            if sent.get("branch") != "main" or "sha" in sent or body["id"] != m[2]:
                self.wrong.append((method, path, sent))
            if body["id"] in [x["id"] for x in self.requests]:
                return say(422)
            self.requests.append(body)
            self.to.append(m[1])
            if self.obey:
                self.obey(body)
            return say(201)
        if method == "GET" and (m := re.fullmatch(home + r"/contents/[\w.]+/\w+/requests/([0-9a-f-]{36})\.json\?ref=main", path)):
            return say(200 if m[1] in [x["id"] for x in self.requests] else 404)
        self.wrong.append((method, path))
        return say(404)


# The requests of the contract: the keys of each, and nothing else.
KEYS = {"pause": "", "resume": "", "answer": "ask value head", "set": "constellation agent key value", "run-once": "constellation", "restless": "constellation until prefer",
        "stop": "constellation", "stop-round": "constellation", "stop-undo": "constellation", "constellation-add": "constellation does agents schedule", "constellation-agents": "constellation agents", "constellation-remove": "constellation", "constellation-back": "constellation", "task-line": "number mark", "rank": "order", "milestone-close": "number", "milestone-due": "number due", "talk-start": "talk about wish", "talk-answer": "talk count value", "talk-create": "talk", "talk-cancel": "talk", "ask-about": "item text at", "job-stop": "job", "job-ask": "job text"}


@functools.cache
def sealed(token=TOKEN, ends="2099-01-01"):
    """What follows the # in the QR code, as the computer makes it."""
    return "s=" + signin.seal(f"{token} {ends}", CODE, b"0123456789abcdef")


IPHONE_APP = "Object.defineProperty(navigator, 'standalone', {value: true}); dispatchEvent(new Event('resize'))"


class Case(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.address, cls.chrome = browser.serve(WEB), browser.Browser()

    @classmethod
    def tearDownClass(cls):
        cls.chrome.close()

    def open(self, path="/", github=None, **more):
        page = browser.Page(self.chrome, self.address + path, github, **more)
        self.addCleanup(page.close)
        return page

    def signed(self, github=None, path="/", **more):
        """A page that is signed in, with the state on it."""
        github = github or GitHub()
        page = self.open(path, github, **more)
        self.enter(page)
        page.wait("!!document.querySelector('nav')")
        if "#" in path:  # the sign-in took its place in the address
            page.js(f"location.hash = '{path.split('#')[1]}'")
        return page, github

    def enter(self, page, token=TOKEN):
        """The code from the computer, then a new password."""
        self.scan(page, token)
        self.new_password(page)

    def scan(self, page, token=TOKEN):
        page.js(f"location.hash = '{sealed(token)}'")
        page.wait("!!document.querySelector('input[name=code]')")
        page.type("input[name=code]", CODE)
        page.press("Go on")

    def new_password(self, page, pin=PASSWORD, again=None):
        page.wait("!!document.querySelector('input[name=again]')")
        page.js("document.querySelectorAll('input').forEach(e => { e.value = ''; })")
        page.type("input[name=password]", pin)
        page.type("input[name=again]", again or pin)
        page.press("Save")

    def unlock(self, page, pin=PASSWORD):
        page.wait("!!document.querySelector('input[name=password]') && !document.querySelector('.sign .go').disabled")
        page.type("input[name=password]", pin)
        page.press("Unlock")

    def sent(self, page, github, count=1, lacks=()):
        """Waits until GitHub holds this many requests, and gives the last one, checked against the contract."""
        for _ in range(300):
            if len(github.requests) >= count:
                break
            page.js("new Promise(done => requestAnimationFrame(done))")
        self.assertEqual(len(github.requests), count)
        body = github.requests[-1]
        self.assertEqual(set(body), {"v", "id", "made", "do", *KEYS[body["do"]].split()} - set(lacks))
        self.assertEqual(body["v"], 1)
        self.assertRegex(body["made"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d")
        self.assertEqual(github.wrong, [])
        return {k: v for k, v in body.items() if k not in ("v", "id", "made")}

    def tab(self, page, name):
        page.js(f"location.hash = {json.dumps(name)}")
        page.wait(f"!!document.querySelector('main section.{name.split('/')[0]}')")


class Logic(Case):
    def run_js(self, code):
        page = getattr(type(self), "page", None)
        if not page:
            page = type(self).page = browser.Page(self.chrome, self.address + "/?demo")
        return page.js(f"import('/js/logic.js').then(l => {{ {code} }})")

    def test_a_schedule_is_read_and_written(self):
        got = self.run_js("return ['*-*-* 22:30:00', 'Mon..Fri *-*-* 7:05', 'Sun 05:00:00', 'Mon,Wed *-*-* 05:00', '*-*-1 05:00', '*:0/5', '25:00', '', 'x *-*-* 05:00'].map(l.schedule)")
        self.assertEqual(got, [{"days": "", "time": "22:30"}, {"days": "Mon..Fri", "time": "07:05"}, {"days": "Sun", "time": "05:00"}, {"days": "Mon,Wed", "time": "05:00"}, None, None, None, None, None])
        self.assertEqual(self.run_js("return [l.timer('', '22:30'), l.timer('Mon..Fri', '07:05')]"), ["*-*-* 22:30:00", "Mon..Fri *-*-* 07:05:00"])
        self.assertEqual(self.run_js("return ['', 'Sun', 'Sat', 'Mon,Wed', 'Tue..Thu'].map(l.dayname)"), ["Every day", "Sundays", "Saturdays", "Mon, Wed", "Tue to Thu"])

    def test_words_for_counts_and_times(self):
        self.assertEqual(self.run_js("return ['nightly-dev', 'hotfix', 'a-b-c'].map(l.proper)"), ["Nightly-Dev", "Hotfix", "A-B-C"])
        self.assertEqual(self.run_js("return [0, 1, 4, 12].map(l.headline)"), ["Skies are clear", "Your call on 1 thing", "Your call on 4 things", "Your call on 12 things"])
        self.assertEqual(self.run_js("const n = Date.parse('2027-01-10T12:00:00Z'); return ['2027-01-10T11:59:30Z', '2027-01-10T11:59:00Z', '2027-01-10T09:00:00Z', '2027-01-07T12:00:00Z', 'x'].map(t => l.ago(t, n))"),
                         ["just now", "1 minute ago", "3 hours ago", "3 days ago", "a long time ago"])
        self.assertEqual(self.run_js("const n = Date.now(), t = m => new Date(n - m * 6e4).toISOString(); return [t(19), t(21), ''].map(x => l.isOld(x, n))"), [False, True, True])
        self.assertEqual(self.run_js("return ['2027-02-21', '2027-13-01', ''].map(l.date)"), ["21 February", "", ""])

    def test_a_broken_state_becomes_an_empty_one_and_another_version_is_refused(self):
        got = self.run_js("return l.read({v: 1, asks: 5, talks: [null, {id: 't', draft: 'x', ask: []}], constellations: [{id: 'a', agents: {}, running: 1}, 7], milestones: 'x', paused: 'yes'})")
        self.assertEqual((got["asks"], got["paused"], len(got["constellations"]), got["constellations"][0]["running"]), ([], False, 1, None))
        for bad in ("null", "[]", "{v: 2}", "'x'"):
            self.assertEqual(self.run_js(f"try {{ l.read({bad}); return 'read' }} catch (e) {{ return e.kind }}"), "version")

    def test_a_name_that_every_table_has_is_no_word_of_ours(self):
        self.assertEqual(self.run_js("return ['__proto__', 'constructor', 'toString', 'a'].map(k => l.word({a: 1}, k) ?? null)"), [None, None, None, 1])
        name = "a" * 64
        for kind in ("svg", "html", "constructor", "__proto__"):
            self.assertEqual(self.run_js(f"return l.read({{v: 1, asks: [{{id: 'a', media: {{kind: 'image', file: '{name}.{kind}'}}}}]}}).asks[0].media"), None)

    def test_hidden_direction_characters_are_taken_out(self):
        self.assertEqual(self.run_js(r"return l.read({v: 1, repo: 'a\u202eb\u0000c\u2066d'}).repo"), "abcd")

    def test_only_github_is_a_link(self):
        got = self.run_js("return import('/js/dom.js').then(d => ['https://github.com/a/b', 'http://github.com/a', 'javascript:alert(1)', 'https://github.com.evil.example/', 'https://github.com@evil.example/', '//evil.example', 'data:text/html,x', ''].map(d.safe))")
        self.assertEqual(got, ["https://github.com/a/b", "", "", "", "", "", "", ""])

    def test_the_builder_itself_refuses_another_address_and_a_text_as_a_handler(self):
        got = self.run_js("""return import('/js/dom.js').then(({h, show}) => { const at = document.createElement('div');
            show(at, h('a', {href: 'javascript:alert(1)'}, 'x'), h('a', {href: 'https://evil.example/'}, 'x'), h('a', {href: '#work/7'}, 'x'), h('b', {onclick: 'alert(1)'}, '<i>x</i>'));
            return [...at.children].map(e => e.outerHTML); })""")
        self.assertEqual(got, ["<a>x</a>", "<a>x</a>", '<a href="#work/7">x</a>', "<b>&lt;i&gt;x&lt;/i&gt;</b>"])

    def test_a_request_is_silent_after_three_minutes_and_over_after_a_day(self):
        code = "const s = l.read({v: 1, results: []}), n = Date.now(), p = ago => ({body: {id: 'x', do: 'pause'}, phase: 'sent', since: n - ago}); return [179e3, 181e3, 864e5 + 1e3].map(a => l.settle(s, [p(a)], n).left.map(x => x.phase))"
        self.assertEqual(self.run_js(code), [["sent"], ["silent"], []])


KEPT = "Object.entries({...localStorage, ...sessionStorage}).map(String).join()"
SIGNED = "!!document.querySelector('nav')"


class Signing(Case):
    """How a sign-in comes in, and what of it can be found afterwards."""

    def came(self, github=None, path="/", typed="abcd-2345-efgh", **more):
        """The page, opened with the address of the QR code, and the characters."""
        page = self.open(f"{path}#{sealed(**{k: more.pop(k) for k in ('token', 'ends') if k in more})}", github or GitHub(), **more)
        self.type_code(page, typed)
        return page

    def type_code(self, page, typed=CODE):
        page.wait("!!document.querySelector('input[name=code]')")
        page.js("document.querySelector('input[name=code]').value = ''")
        page.type("input[name=code]", typed)
        page.press("Go on")

    def nowhere(self, page, token=TOKEN):
        self.assertNotIn(token, page.js("document.documentElement.outerHTML + [...document.querySelectorAll('input, textarea')].map(e => e.value).join()"))
        self.assertNotIn(token, page.js("location.href + document.title + document.referrer + JSON.stringify(history.state) + window.name"))
        self.assertNotIn(token, page.js(KEPT + " + performance.getEntries().map(e => e.name).join()"))
        self.assertEqual([url for _, url in page.asked if token in url or not url.startswith("https://api.github.com/")], [])

    def test_the_code_signs_in_and_leaves_nothing_in_the_clear(self):
        github = GitHub()
        page = self.open(f"/#{sealed()}", github)
        page.says("Type the 12 characters")
        self.assertEqual((page.asked, page.js("location.hash")), ([], ""))
        self.assertEqual([e for e in page.call("Page.getNavigationHistory")["entries"] if "#" in e["url"]], [], "the sign-in is still in the tab's history")
        self.type_code(page, "ABCD2345EFGJ")
        page.says("Those are not the characters")
        self.assertEqual(page.asked, [])
        self.type_code(page, "abcd 2345 efgh")
        page.says("You sign in as me.")
        self.nowhere(page)
        self.new_password(page)
        page.says("May we?")
        self.nowhere(page)
        kept = json.loads(page.js("localStorage['pulsar.box']"))
        self.assertEqual(set(kept), {"v", "rounds", "salt", "iv", "data"})
        self.assertGreaterEqual(kept["rounds"], 600_000)
        self.assertNotIn(PASSWORD, page.js(KEPT))
        self.assertEqual((github.wrong, page.errors), ([], []))

    def test_the_seal_of_the_computer_opens_here(self):
        # The same vector as in test_signin.py.
        page = self.open()
        read = "import('/js/vault.js').then(v => v.unwrap('%s', '%s'))"
        self.assertEqual(page.js(read % ("AAECAwQFBgcICQoLDA0OD1W8lKiTomcZTUGMClsmdpbA_QCZzmZimlPVFhbiabtGxlA", "ABCD2345")), {"token": "a", "ends": "token"})
        self.assertIsNone(page.js(read % ("AAECAwQFBgcICQoLDA0OD1W8lKiTomcZTUGMClsmdpbA_QCZzmZimlPVFhbiabtGxlA", "ABCD2346")))
        self.assertIsNone(page.js(read % ("AAECAwQFBgcICQoLDA0OD1W8lKiTomAZTUGMClsmdpbA_QCZzmZimlPVFhbiabtGxlA", "ABCD2345")), "one changed letter")

    def test_the_fragment_goes_before_any_other_file_loads(self):
        text = (WEB / "index.html").read_text()
        self.assertEqual(re.findall(r'<script[^>]*src="([^"]+)"', text)[0], "js/fragment.js")
        self.assertNotRegex(re.search(r"<script[^>]*fragment\.js[^>]*>", text)[0], r"defer|async|module")
        self.assertLess(text.index("fragment.js"), text.index("<link"))

    def test_a_broken_code_is_taken_out_too(self):
        for hash in (f"#t={TOKEN}", f"#x{TOKEN}", "#s=<img src=x onerror=window.hacked=1>", "#s="):
            page = self.open("/" + hash)
            page.says("Scan the code to sign in")
            self.assertEqual(page.js("location.hash"), "")
            self.assertNotIn(TOKEN, page.js("document.documentElement.outerHTML + " + KEPT))
            self.assertEqual(page.asked, [])

    def test_a_scan_while_the_page_is_open(self):
        page, github = self.signed()
        page.js(f"location.hash = '{sealed()}'")
        page.says("It takes the place of the sign-in on this device.")
        self.assertEqual(page.js("location.hash"), "")
        self.nowhere(page)
        page.press("Keep the old one")
        self.unlock(page)
        page.says("May we?")

    def test_the_link_of_a_stranger_names_the_stranger_and_changes_nothing(self):
        # Somebody sends a link with a token of his own, to read what the person answers.
        github = GitHub()
        page, _ = self.signed(github)
        before = page.js("localStorage['pulsar.box']")
        # The page asks again by itself. After the change of the token, the answer to such a request would end the sign-in.
        page.js("window.away = true; document.dispatchEvent(new Event('visibilitychange'))")
        page.wait("!window.asking")
        github.token, github.login = "github_pat_" + "evil" * 10, "mallory"
        page.js(f"window.away = false; location.hash = '{sealed(github.token)}'")
        self.type_code(page)
        page.says("You sign in as mallory. If that is not you, stop here.")
        self.assertEqual(page.js("localStorage['pulsar.box']"), before)
        github.token, github.login = TOKEN, "me"
        page.press("Keep the old one")
        self.unlock(page)
        page.says("Signed in as me")

    def test_the_button_shows_the_stars_and_forks_and_works_without_them(self):
        page = self.open(github=GitHub())
        button = "document.querySelector('.src')"
        self.assertEqual(page.js(f"{button}.textContent"), "LuCazzola/pulsar", "GitHub did not answer")
        sent = []

        def counts(request):
            sent.append({k.lower() for k in request["headers"]})
            return 200, {"Access-Control-Allow-Origin": "*", "Content-Type": "application/json"}, b'{"stargazers_count": 1234, "forks_count": 7}'
        page.counts = counts
        page.go(self.address + "/?again")
        page.wait(f"{button}?.textContent.includes('1.2k')")
        self.assertEqual(page.js(f"{button}.textContent"), "LuCazzola/pulsar1.2k stars7 forks")
        self.assertFalse(sent[0] & {"authorization", "referer", "cookie"}, sent)

    def test_the_form_stands_in_the_middle_of_the_window(self):
        for width, height in ((390, 664), (390, 780), (1366, 650), (1920, 950)):
            page = self.open(github=GitHub(), width=width, height=height)
            page.js("document.fonts.ready.then(() => new Promise(done => setTimeout(done, 60)))")
            above, under = page.js("(r => [r.top, innerHeight - r.bottom])(document.querySelector('.card').getBoundingClientRect())")
            self.assertAlmostEqual(above, under, delta=4, msg=f"{width} x {height}")

    def test_the_page_takes_no_token_by_hand(self):
        page = self.open(github=GitHub())
        page.says("No phone at hand?")
        self.assertIsNone(page.js("document.querySelector('form')"), "nothing to fill in")
        page.js(IPHONE_APP)
        page.wait("!!document.querySelector('form')")
        for text, words in (("", "Paste the address first."), (TOKEN, "never to a web page"), ("ghp_" + "a" * 36, "never to a web page"), ("hello", "not a complete sign-in address"),
                            (f"https://evil.example/?t={TOKEN}", "never to a web page")):
            page.js("document.querySelector('input[name=address]').value = ''")
            if text:
                page.type("input[name=address]", text)
            page.press("Sign in")
            page.says(words)
        self.assertEqual((page.asked, page.js(KEPT)), ([], ""))

    def test_a_pin_from_before_still_opens_the_sign_in(self):
        page = self.open(github=GitHub())
        page.js(f"import('/js/vault.js').then(v => v.make('40719352', {{token: '{TOKEN}', ends: '2099-01-01', since: 1}})).then(() => 1)")
        page.go(self.address + "/")
        self.unlock(page, "40719352")
        page.says("May we?")

    def test_a_token_that_github_does_not_know(self):
        github = GitHub()
        github.token = "another"
        page = self.came(github)
        page.says("it has ended")
        page.says("Scan the code to sign in")
        self.assertEqual(page.js(KEPT), "")
        self.assertEqual([m for m, u in page.asked if m not in ("GET", "OPTIONS")], [])

    def test_a_token_that_is_too_wide_is_refused(self):
        github = GitHub()
        github.private.append("me/diary")
        page = self.came(github)
        page.says("opens other private repositories too")
        self.assertEqual(page.js(KEPT), "")
        self.assertFalse(page.js(SIGNED))
        self.assertNotIn(TOKEN, page.text())

    def test_the_password_is_long_typed_twice_and_not_easy(self):
        page = self.came()
        for pin, again, words in (("tide lamp 4", None, "Use 12 characters or more."), ("407193528164", None, "Use letters too"), (PASSWORD, PASSWORD + "x", "are not the same"), ("aaaaaaaaaaaaaa", None, "easy to guess"),
                                  ("abcdefghijklmn", None, "easy to guess"), ("moonmoonmoonmoon", None, "easy to guess"), ("Password2027!", None, "easy to guess")):
            self.new_password(page, pin, again)
            page.says(words)
            self.assertEqual(page.js(KEPT), "", pin)
        self.new_password(page)
        page.says("May we?")

    def test_a_new_load_needs_the_password(self):
        page, github = self.signed()
        page.says("May we?")
        page.go(self.address + "/")
        page.says("Welcome back")
        asked = len(page.asked)
        page.js("new Promise(done => setTimeout(done, 60e3))")
        self.assertNotIn("May we?", page.js("document.documentElement.outerHTML"))
        self.assertEqual(len(page.asked), asked, "nothing goes out before the password")
        self.unlock(page)
        page.says("May we?")
        self.nowhere(page)

    def test_ten_wrong_passwords_erase_the_token_and_a_reload_does_not_help(self):
        page, _ = self.signed()
        page.go(self.address + "/")
        for n in range(1, 10):
            self.unlock(page, f"9999{n:04d}")
            page.says(f"{'One try is' if n == 9 else f'{10 - n} tries are'} left")
            if n % 3 == 0:
                page.go(self.address + "/")
        self.assertIn("pulsar.box", page.js(KEPT))
        self.unlock(page, "99990010")
        page.says("Ten wrong passwords.")
        self.assertEqual(page.js(KEPT), "")
        page.go(self.address + "/")
        page.says("Scan the code to sign in")

    def test_the_right_password_starts_the_count_again(self):
        page, _ = self.signed()
        page.go(self.address + "/")
        self.unlock(page, "99990001")
        page.says("9 tries are left")
        self.unlock(page)
        page.says("May we?")
        self.assertIsNone(page.js("localStorage.getItem('pulsar.tries')"))

    def test_a_try_counts_before_it_is_made_and_many_at_once_count_each(self):
        page, _ = self.signed()
        page.go(self.address + "/")
        # A reload in the middle of a try cannot save it: the count is there while the key is made.
        got = page.js("import('/js/vault.js').then(async v => { let over = false; const one = v.open('99990001').then(() => { over = true; }); while (!over && !localStorage['pulsar.tries']) await new Promise(r => setTimeout(r)); const now = !over && localStorage['pulsar.tries']; await one; return now; })")
        self.assertEqual(got, "1")
        got = page.js("import('/js/vault.js').then(v => Promise.all(Array.from({length: 14}, (_, i) => v.open(String(99990002 + i)))).then(all => all.map(x => x.left)))")
        self.assertEqual(got, [8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0])
        self.assertEqual(page.js(KEPT), "")
        # The tenth wrong one itself erases it: nothing is left for an eleventh.
        page, _ = self.signed()
        page.js("import('/js/vault.js').then(async v => { for (let i = 0; i < 10; i++) await v.open(String(99990002 + i)); })")
        self.assertEqual(page.js(KEPT), "")
        # A count that somebody broke is no new start.
        page, _ = self.signed()
        page.js("localStorage['pulsar.tries'] = '-5'")
        self.assertEqual(page.js(f"import('/js/vault.js').then(v => v.open('{PASSWORD}'))"), {"left": 0})

    def test_it_locks_after_fifteen_minutes_without_use(self):
        page, github = self.signed()
        page.press("Yes")
        page.js("window.skip = 14 * 6e4; dispatchEvent(new Event('pointerdown'))")  # a use starts the time again
        page.js("window.skip = 28 * 6e4; new Promise(done => setTimeout(done, 120e3))")
        self.assertTrue(page.js(SIGNED))
        page.js("window.skip = 45 * 6e4")
        page.says("Welcome back")
        self.assertNotIn("May we?", page.js("document.documentElement.outerHTML"))
        reads = github.reads
        page.js("new Promise(done => setTimeout(done, 60e3))")
        self.assertEqual(github.reads, reads)
        self.nowhere(page)
        self.unlock(page)
        page.says("May we?")

    def test_a_device_that_slept_shows_nothing_when_it_wakes(self):
        page, _ = self.signed()
        page.js("window.away = true; document.dispatchEvent(new Event('visibilitychange'))")
        page.js("window.skip = 16 * 6e4; window.away = false; document.dispatchEvent(new Event('visibilitychange')); new Promise(done => requestAnimationFrame(done))")
        self.assertNotIn("May we?", page.text())
        page.says("Welcome back")

    def test_the_first_touch_after_the_time_locks_and_does_nothing_else(self):
        page, github = self.signed()
        page.js("window.skip = 16 * 6e4; dispatchEvent(new Event('pointerdown'))")
        page.says("Welcome back")

    def test_a_sign_in_without_a_password_goes_too(self):
        page = self.came()
        page.says("You sign in as me.")
        page.js("window.skip = 16 * 6e4")
        page.says("Scan the code to sign in")
        self.assertEqual(page.js(KEPT), "")

    def test_the_lock_button_and_forget(self):
        page = self.came()
        self.new_password(page)
        page.says("May we?")  # before that, the page still grows, and the button moves away under the click
        page.press("Lock")
        page.says("Welcome back")
        self.nowhere(page)
        page.press("Forget this device")
        self.assertIn("pulsar.box", page.js(KEPT))
        page.press("Tap again to forget")
        page.says("Scan the code to sign in")
        self.assertEqual(page.js(KEPT), "")
        page, _ = self.signed()
        page.press("Forget this device")
        page.press("Tap again to forget")
        page.says("Scan the code to sign in")
        self.assertEqual(page.js(KEPT), "")
        self.assertNotIn("May we?", page.js("document.documentElement.outerHTML"))

    def test_an_ended_token_is_deleted(self):
        page, github = self.signed()
        github.token = "another"
        page.says("it has ended")
        self.assertEqual(page.js(KEPT), "")

    def test_ten_days_before_the_end_the_page_says_so(self):
        for days, there in ((12, False), (9, True)):
            ends = (datetime.datetime.now(datetime.UTC) + datetime.timedelta(days=days)).date()
            page = self.came(ends=ends)
            self.new_password(page)
            page.says("May we?")
            self.assertEqual("Your sign-in ends on" in page.text(), there, days)
            page.press("Lock")
            self.unlock(page)
            page.says("May we?")
            self.assertEqual(f"Your sign-in ends on {ends.day} {ends:%B}" in page.text(), there, "the date is kept")

    def test_the_app_of_an_iphone_gets_a_copy_that_is_encrypted(self):
        page = self.open(f"/#{sealed()}", GitHub())
        page.says("Type the 12 characters")
        self.assertNotIn("Add to Home Screen", page.text())
        page.js("Object.defineProperty(navigator, 'standalone', {value: false}); Object.defineProperty(navigator, 'clipboard', {value: {writeText: async t => { window.clip = t; }}}); dispatchEvent(new Event('resize'))")
        page.press("Copy the sign-in")
        page.says("Copied. Now open the app")
        clip = page.js("window.clip")
        self.assertEqual(clip, f"{self.address}/#{sealed()}")
        page = self.open(github=GitHub())
        page.js(IPHONE_APP)
        page.wait("!!document.querySelector('input[name=address]')")
        page.type("input[name=address]", clip)
        page.press("Sign in")
        self.type_code(page)
        self.new_password(page)
        page.says("May we?")

    def test_two_tabs_together_have_ten_tries(self):
        one, _ = self.signed()
        one.press("Lock")
        two = self.open(beside=one)
        two.says("Welcome back")
        for tab, first in ((one, 0), (two, 8)):
            tab.js(f"window.got = null; import('/js/vault.js').then(v => Promise.all(Array.from({{length: 8}}, (_, i) => v.open(String(99990002 + {first} + i))))).then(all => {{ window.got = all.map(x => x.left); }}); 0")
        for tab in (one, two):
            tab.wait("!!window.got", 30)
        self.assertEqual(sorted(one.js("window.got") + two.js("window.got")), [0] * 7 + list(range(1, 10)))
        self.assertEqual(one.js(KEPT), "")

    def test_an_address_with_other_pages_keeps_nothing(self):
        page = self.came(path="/sub/path/")
        page.says("May we?")
        page.press("Pause")
        self.assertEqual(page.js(KEPT), "")
        page.press("Sign out")
        page.says("nothing is kept")

    def test_another_page_cannot_plant_a_request(self):
        github = GitHub()
        page, _ = self.signed(github)
        page.press("Lock")
        page.says("Welcome back")
        evil = "[{repo: 'me/app', label: 'x', phase: 'held', body: {v: 1, id: crypto.randomUUID(), made: '', do: 'answer', ask: 'issue-12', value: 'yes'}}]"
        page.js(f"localStorage['pulsar.waiting'] = localStorage['pulsar.kept'] = JSON.stringify({evil})")
        self.unlock(page)
        page.says("May we?")
        page.js("new Promise(done => setTimeout(done, 8000))")
        self.assertEqual(github.requests, [])

    def test_what_waits_is_kept_encrypted(self):
        page, github = self.signed(speed=1)
        github.read_only = True
        page.press("Write instead")
        page.type("#answer", "a very secret answer")
        page.press("Send")
        page.says("Not sent")
        page.wait("'pulsar.kept' in localStorage")
        self.assertNotIn("secret", page.js(KEPT))
        self.assertNotIn("me/app", page.js(KEPT))

    def test_no_frame_gets_a_sign_in(self):
        page = self.open("/frame", GitHub())
        page.js(f"document.querySelector('iframe').src = '/index.html#{sealed()}'; new Promise(done => setTimeout(done, 20000))")
        self.assertIn("Open this page alone", page.js("document.querySelector('iframe').contentDocument.body.innerText"))
        self.assertEqual(page.js("document.querySelector('iframe').contentWindow.location.hash"), "")
        self.assertFalse(page.js("!!document.querySelector('iframe').contentDocument.querySelector('input')"))
        self.assertEqual((page.asked, page.js(KEPT)), ([], ""))


class Troubles(Case):
    def test_no_repository_yet(self):
        github = GitHub()
        github.no_repo = True
        page = self.open(github=github)
        self.enter(page)
        page.says("No pulsar-state yet")
        github.no_repo = False
        page.press("Try again")
        page.says("May we?")

    def test_no_project_yet_then_one_arrives(self):
        github = GitHub()
        github.empty = True
        page = self.open(github=github)
        self.enter(page)
        page.says("No project yet")
        github.empty = False
        page.says("May we?")

    def test_no_connection_at_the_start_and_later(self):
        github = GitHub()
        github.down = True
        page = self.open(github=github)
        self.scan(page)
        page.says("No connection")
        github.down = False
        page.press("Try again")
        self.new_password(page)
        page.says("May we?")
        github.down = True
        page.press("Lock")
        self.unlock(page)
        page.says("No connection")
        github.down = False
        page.press("Try again")
        page.says("May we?")
        github.down = True
        page.says("No connection. You see what was known just now.")
        page.says("May we?")
        github.down = False
        page.wait("!document.body.innerText.includes('No connection')")

    def test_the_limit_of_github(self):
        page, github = self.signed()
        github.limited = True
        page.says("GitHub asks us to wait.")

    def test_another_version(self):
        page = self.open(github=GitHub(me__app={"v": 9}))
        self.enter(page)
        page.says("This page is out of step")

    def test_an_old_state_says_so(self):
        page, github = self.signed(GitHub(me__app=state(written=stamp(181))))
        page.says("Last seen 3 hours ago. Your computer may be off.")
        github.change()
        page.wait("!document.body.innerText.includes('Last seen')")
        github.states["me/app"].update(written=stamp(181), computers=[{"id": "x", "name": "desk", "serves": True, "seen": stamp(181)}])
        github.edition += 1
        page.says("The computer desk may be off.")

    def test_what_stopped_is_shown_with_its_reason(self):
        page, github = self.signed(GitHub(me__app=state(troubles=[{"text": "nightly did not start: could not fetch", "since": stamp(125)}])))
        page.says("Something needs a look")
        page.says("nightly did not start: could not fetch. First seen 2 hours ago.")
        page.says("Your call on 1 thing")
        github.change(asks=[])
        page.says("Something went wrong")
        page.says("No question waits for you.")
        self.assertNotIn("You are done.", page.text())
        self.assertTrue(page.js("!!document.querySelector('.note[role=alert]')"))
        github.change(troubles=[])
        page.wait("!document.body.innerText.includes('Something needs a look')")
        page.says("Skies are clear")
        page.says("You are done.")


class Reading(Case):
    def test_what_did_not_change_is_not_sent_again(self):
        page, github = self.signed()
        page.js("new Promise(done => setTimeout(done, 70000))")
        self.assertGreater(github.unchanged, 1)
        self.assertEqual(github.reads - github.unchanged, 1)

    def test_nothing_is_read_while_the_page_is_hidden(self):
        page, github = self.signed()
        page.js("window.away = true; document.dispatchEvent(new Event('visibilitychange'))")
        before = github.reads
        page.js("new Promise(done => setTimeout(done, 90000))")
        self.assertEqual(github.reads, before)
        page.js("window.away = false; document.dispatchEvent(new Event('visibilitychange'))")
        page.js("new Promise(done => setTimeout(done, 4000))")
        self.assertGreater(github.reads, before)

    def test_an_open_talk_is_read_more_often(self):
        calm, busy = GitHub(), GitHub(me__app=state(talks=[{"id": "t", "about": "new", "wish": "w", "status": "thinking", "count": 1, "ask": None, "draft": None, "why": ""}]))
        reads = []
        for github in (calm, busy):
            page, _ = self.signed(github)
            page.js("new Promise(done => setTimeout(done, 40000))")
            reads.append(github.reads)
        self.assertGreater(reads[1], reads[0] * 2)

    def test_typing_survives_a_new_state(self):
        page, github = self.signed(GitHub(me__app=state(asks=[{**state()["asks"][0], "kind": "text", "options": []}])))
        page.type("textarea", "half an ans")
        github.change(paused=True)
        page.says("Paused")
        page.call("Input.insertText", text="wer")
        self.assertEqual(page.js("document.activeElement.value"), "half an answer")

    def test_two_projects_have_a_choice_and_one_has_none(self):
        page, _ = self.signed()
        self.assertFalse(page.js("!!document.querySelector('header select')"))
        page, _ = self.signed(GitHub(me__app=state(), me__other=state(asks=[])))
        page.pick("header select", "me/other")
        page.says("You are done.")
        page.go(self.address + "/")
        self.unlock(page)
        page.says("You are done.")

    def test_each_of_two_projects_has_its_own_questions_and_answers(self):
        other = state(asks=[{**state()["asks"][0], "title": "Shall the other one?"}])
        page, github = self.signed(GitHub(me__app=state(), me__other=other))
        self.assertEqual(page.js("[...document.querySelectorAll('header option')].map(o => o.textContent)"), ["app", "other"])
        github.read_only = True
        page.press("Yes")
        page.press("Confirm")
        page.says("may read but not write")
        github.read_only = False
        page.pick("header select", "me/other")
        page.says("Shall the other one?")
        self.assertNotIn("may read but not write", page.text())
        page.press("No")
        page.press("Confirm")
        self.assertEqual(self.sent(page, github)["value"], "no")
        page.pick("header select", "me/app")
        page.press("Send again")
        self.assertEqual(self.sent(page, github, 2)["value"], "yes")
        self.assertEqual(github.to, ["me/other", "me/app"])


class Computers(Case):
    """One person with two computers on one project: the project once, and the agents of each."""

    A, B = (f"me.{x * 32}/app" for x in "ab")

    def two(self, a={}, b={}):  # noqa: B006
        named = lambda name: {"computers": [{"id": name, "name": name, "serves": True}]}  # noqa: E731
        return GitHub(**{self.A: state(**named("Vega"), **a), self.B: state(written=stamp(2), **named("Rigel"), **b)})

    def shown(self, page, what="h2, h3"):
        return page.js(f"[...document.querySelectorAll('main {what}')].map(e => e.textContent)")

    def test_the_project_once_and_a_group_for_each_computer(self):
        page, github = self.signed(self.two(b={"asks": [], "paused": True, "troubles": [{"text": "It stopped.", "since": ""}]}), "/#stars")
        page.wait("document.querySelectorAll('.map').length === 2")
        self.assertEqual(self.shown(page, ".pc h2"), ["Vega", "Rigel"])
        self.assertEqual(page.js("document.querySelectorAll('.top select').length"), 0, "one project, not two")
        page.says("Paused. Nothing starts here.")
        page.says("Rigel: It stopped.")
        page.says("Your call on 1 thing")
        page.mouse("document.querySelectorAll('.map .sw')[1]")
        page.wait("!!document.querySelector('#toast button')")
        self.assertEqual(page.js("[...document.querySelectorAll('.map .sw')].map(e => e.getAttribute('aria-busy'))"), ["false", "true"], "only that one")
        self.sent(page, github, 1)
        self.assertEqual((github.to, github.requests[0]["do"], github.requests[0]["value"]), ([self.B], "set", False))
        self.assertEqual(github.wrong, [])

    def test_each_project_names_its_computers_and_their_versions(self):
        named = {"computers": [{"id": "x", "name": "Vega", "serves": True}]}
        page, _ = self.signed(GitHub(me__app=state(**named, runner="0.3.21")))
        for tab in ("now", "stars", "report", "work"):
            self.tab(page, tab)
            self.assertEqual(page.js("document.querySelector('.pcs').textContent"), "Vega · Pulsar 0.3.21", tab)
        page, _ = self.signed(self.two({"runner": "0.3.21"}, {"runner": "<b>9.9.9"}))
        self.assertEqual(page.js("document.querySelector('.pcs').textContent"), "Vega · Pulsar 0.3.21, Rigel", "what is no version is not shown")
        self.assertNotIn("is out", page.js("document.querySelector('main').innerText"))

    def test_the_computer_that_is_behind_is_named_with_the_command(self):
        page, github = self.signed(self.two({"runner": "0.3.21"}, {"runner": "0.3.20"}))
        self.assertEqual(page.js("[...document.querySelectorAll('main .note p')].map(e => e.textContent)"),
                         ["Pulsar 0.3.21 is out", "Rigel has 0.3.20. In a terminal on it, run: pulsar update"], "GitHub gave no releases")
        self.tab(page, "work")
        self.assertNotIn("is out", page.js("document.querySelector('main').innerText"))
        github = self.two({"runner": "0.3.21"}, {"runner": "0.3.9"})
        github.releases = ["0.3.9", "0.3.100", "0.3.21", "0.4.0-rc1"]
        page, github = self.signed(github, "/#stars")
        page.says("Pulsar 0.3.100 is out")
        page.says("Vega has 0.3.21.")
        page.says("Rigel has 0.3.9. Update the pulsar plugin of the coding agent there, then run: pulsar install")  # before 0.3.20
        self.assertFalse(set(github.asked_with[0]) & {"authorization", "referer", "cookie"}, github.asked_with)
        self.assertEqual(github.wrong, [])

    def test_all_up_to_date_says_nothing(self):
        github = self.two({"runner": "0.3.21"}, {"runner": "0.3.21"})
        github.releases = ["0.3.20", "0.3.21"]
        page, github = self.signed(github)
        page.js("new Promise(done => setTimeout(done, 300))")
        self.assertTrue(github.asked_with)
        self.assertNotIn("is out", page.js("document.querySelector('main').innerText"))

    def test_pause_one_and_pause_all(self):
        page, github = self.signed(self.two(), "/#stars")
        page.press("Pause Rigel")
        self.sent(page, github, 1)
        self.assertEqual(github.to, [self.B])
        page.mouse("document.querySelector('.top button')")
        page.press("Undo")
        page.mouse("document.querySelector('.top button')")
        self.sent(page, github, 3)
        self.assertEqual((sorted(github.to[1:]), {r["do"] for r in github.requests}), ([self.A, self.B], {"pause"}))

    def test_an_answer_goes_to_one_and_the_other_does_not_ask_again(self):
        page, github = self.signed(self.two(), "/#now")
        page.press("Yes")
        page.press("Confirm")
        self.sent(page, github, 1)
        self.assertEqual(github.to, [self.A], "the newest state")
        done = {"id": github.requests[0]["id"], "ok": True, "text": "Done."}
        github.states[self.A].update(asks=[], results=[done], written=stamp(5))
        github.states[self.B].update(written=stamp())
        github.edition += 1
        page.js("new Promise(done => setTimeout(done, 1500))")
        self.assertIn("You are done.", page.js("document.querySelector('main').innerText"))

    def test_not_now_goes_to_each(self):
        ask = {**state()["asks"][0], "id": "merge-31", "kind": "merge", "head": HEAD}
        page, github = self.signed(self.two({"asks": [ask]}, {"asks": [ask]}), "/#now")
        page.press("Not now")
        self.sent(page, github, 2)
        self.assertEqual(sorted(github.to), [self.A, self.B])

    def test_a_computer_that_is_off_or_gone(self):
        page, github = self.signed(self.two(b={}), "/#stars")
        page.wait("document.querySelectorAll('.map').length === 2")
        github.states[self.B].update(written=stamp(200))
        github.edition += 1
        page.says("Last seen 3 hours ago. It may be off.")
        del github.states[self.B]
        page.wait("document.querySelectorAll('.map').length === 1")
        self.assertEqual(self.shown(page, ".pc h2"), [])
        old = self.two()
        old.states[self.B].update(written=stamp(31 * 1440))
        page, _ = self.signed(old, "/#stars")
        self.assertEqual(page.js("document.querySelectorAll('.map').length"), 1, "after 30 days it is no part of the project")

    def test_a_new_computer_shows_nothing_and_gets_nothing_before_the_yes(self):
        """Who has the page's token can add one."""
        github = self.two()
        theirs = github.states.pop(self.B)
        page, github = self.signed(github, "/#stars")
        page.wait("document.querySelectorAll('.map').length === 1")
        github.states[self.B] = theirs
        github.edition += 1
        page.js("window.skip = 11 * 6e4; 1")  # the page looks for new places every 10 minutes
        page.says("A new computer, “Rigel”, writes here.")
        self.assertEqual(page.js("document.querySelectorAll('.map').length"), 1)
        page.press("Yes, it is mine")
        page.wait("document.querySelectorAll('.map').length === 2")

    def test_a_computer_with_the_version_before_beside_it(self):
        github = self.two()
        github.states = {"me/app": state(written=stamp(1)), self.A: github.states[self.A]}
        page, github = self.signed(github, "/#stars")
        page.wait("document.querySelectorAll('.map').length === 2")
        page.press("Pause A computer")
        self.sent(page, github, 1)
        self.assertEqual(github.to, ["me/app"])


class Asking(Case):
    def confirm(self, page, choice):
        page.press(choice)
        page.press("Confirm")

    def ask(self, **more):
        return GitHub(me__app=state(asks=[{**state()["asks"][0], **more}]))

    def test_a_tap_selects_and_confirm_sends_at_once(self):
        page, github = self.signed(speed=1)
        ready, chosen = "!document.querySelector('.act .go').disabled", "[...document.querySelectorAll('.pick [aria-pressed=true] strong')].map(e => e.textContent).join()"
        self.assertEqual((page.js(ready), page.js(chosen)), (False, ""))
        page.press("Confirm")
        page.press("Yes")
        page.wait(ready)
        page.press("No")
        page.wait(f"{chosen} === 'No'")
        page.press("No")
        page.wait(f"{chosen} === ''")
        self.assertFalse(page.js(ready))
        self.assertEqual(github.requests, [])
        self.confirm(page, "Yes")
        self.assertEqual(self.sent(page, github), {"do": "answer", "ask": "issue-12", "value": "yes", "head": "a" * 40})
        self.assertFalse(page.js("[...document.querySelectorAll('button')].some(b => b.textContent === 'Undo')"))
        page.says("You are done.")
        self.assertEqual(page.js("document.querySelector('#toast').textContent"), "", "the next question, and no message in the way")
        github.result(text="The agents know.", asks=[])
        page.says("You are done.")
        self.assertNotIn("The agents know.", page.text())

    def test_another_question_clears_the_selection(self):
        one = state()["asks"][0]
        page, _ = self.signed(GitHub(me__app=state(asks=[one, {**one, "id": "issue-13", "title": "And this?"}])))
        page.press("Yes")
        page.wait("!document.querySelector('.act .go').disabled")
        for dot, title in (("Question 2 of 2", "And this?"), ("Question 1 of 2", "May we?")):
            page.press(dot)
            page.says(title)
            self.assertTrue(page.js("document.querySelector('.act .go').disabled"))

    def test_the_question_has_all_that_an_answer_needs(self):
        page, _ = self.signed()
        for words in ("We tried it.", "It waits for you.", "It goes on.", "It stops.", "Recommended"):
            self.assertIn(words, page.text())
        self.assertEqual(page.js("[...document.links].find(a => a.textContent === 'Read all of it').href"), "https://github.com/me/app/issues/12")

    def test_a_button_never_says_the_opposite_of_what_it_sends(self):
        page, github = self.signed(self.ask(options=[{"text": "Yes, both pages", "effect": "a"}, {"text": "Of course", "effect": "b"}]))
        self.assertEqual(page.js("[...document.querySelectorAll('.pick strong')].map(e => e.textContent)"), ["Yes, both pages", "No"])
        self.confirm(page, "Yes, both pages")
        self.assertEqual(self.sent(page, github)["value"], "yes")

    MERGE = {"id": "merge-3", "kind": "merge", "title": "Merge it?", "head": HEAD, "options": [{"text": "Yes, merge", "effect": "Main gets it."}, {"text": "Not now", "effect": "It waits."}],
             "url": "https://github.com/login/oauth/authorize?client_id=evil"}

    def test_a_merge_opens_github_and_the_page_never_merges(self):
        page, github = self.signed(self.ask(**self.MERGE))
        for words in ("We tried it.", "Main gets it.", "You merge it there, not here."):
            page.says(words)
        link = page.js("(a => [a.href, a.target, a.rel])([...document.links].find(a => a.textContent.startsWith('OK')))")
        self.assertEqual(link, ["https://github.com/me/app/pull/3", "_blank", "noopener noreferrer"], "the page makes the address, not the data")
        page.js("document.addEventListener('click', e => e.target.closest('a') && e.preventDefault())")
        page.press("OK")
        for _ in range(2):
            page.says("#3 waits for your merge on GitHub.")
            page.says("You are done.")
            page.says("Skies are clear")
            page.press("Lock")
            self.unlock(page)
        page.press("ask me again")
        page.says("Your call on 1 thing")
        page.js("document.addEventListener('click', e => e.target.closest('a') && e.preventDefault())")
        page.press("OK")
        page.says("#3 waits for your merge on GitHub.")
        github.change(asks=[], merged=[{"number": 3, "title": "The work", "when": stamp(), "url": ""}])
        page.wait("!document.body.innerText.includes('waits for your merge')")
        page.says("You are done.")
        self.assertEqual(github.requests, [])

    def test_the_only_request_about_a_merge_is_not_now(self):
        page, github = self.signed(self.ask(**self.MERGE))
        page.press("Not now")
        asked = github.states["me/app"]["asks"][0]
        self.assertEqual(self.sent(page, github), {"do": "answer", "ask": "merge-3", "value": "no", "head": asked["head"]})
        # Also with another kind in the data, and from the code itself.
        page, github = self.signed(self.ask(**{**self.MERGE, "kind": "yes-no"}))
        page.says("Not now")
        self.assertNotIn("Confirm", page.text())
        for value in (HEAD, "yes", ""):
            self.assertEqual(page.js(f"import('/js/logic.js').then(l => {{ try {{ l.request('answer', {{ask: 'merge-3', value: '{value}'}}); return 'made' }} catch {{ return 'refused' }} }})"), "refused")

    def test_a_new_commit_asks_again(self):
        page, github = self.signed(self.ask(**self.MERGE))
        page.js("document.addEventListener('click', e => e.target.closest('a') && e.preventDefault())")
        page.press("OK")
        page.says("waits for your merge")
        github.change(asks=[{**github.states["me/app"]["asks"][0], "head": "d" * 40}])
        page.wait("!document.body.innerText.includes('waits for your merge')")
        page.press("OK")
        page.says("waits for your merge")
        page.js("window.skip = 11 * 60e3")
        page.says("Merge it?")

    def test_after_a_merge_the_next_question_comes_at_once(self):
        page, _ = self.signed(GitHub(me__app=state(asks=[{**state()["asks"][0], **self.MERGE}, state()["asks"][0]])))
        page.js("document.addEventListener('click', e => e.target.closest('a') && e.preventDefault())")
        page.press("OK")
        page.says("May we?")
        page.says("Your call on 1 thing")

    def test_a_text_in_place_of_a_choice(self):
        page, github = self.signed()
        page.press("Write instead")
        page.wait("document.activeElement.id === 'answer'")
        page.press("Send")
        page.type("textarea", "Red, “è” 😀")
        page.press("Send")
        self.assertEqual(self.sent(page, github)["value"], "Red, “è” 😀")

    def test_an_unknown_kind_is_a_text_question(self):
        page, _ = self.signed(self.ask(kind="riddle"))
        page.wait("!!document.querySelector('textarea')")

    def test_undo_sends_nothing_and_takes_the_change_back(self):
        page, github = self.signed()
        page.press("Pause")
        page.says("Your computer pauses when it has your request.")
        page.press("Undo")
        page.wait("!document.body.innerText.includes('Your computer pauses')")
        page.press("Pause")
        page.says("Your computer pauses when it has your request.")
        page.key("z", 90, modifiers=2)
        page.wait("!document.body.innerText.includes('Your computer pauses')")
        page.js("new Promise(done => setTimeout(done, 15000))")
        self.assertEqual(github.requests, [])

    def test_a_refused_request_says_why_and_the_question_is_back(self):
        page, github = self.signed()
        self.confirm(page, "Yes")
        self.sent(page, github)
        github.result(ok=False, text="The issue is closed.")
        page.says("The issue is closed.")
        page.says("May we?")
        page.press("Close")
        page.wait("!document.body.innerText.includes('The issue is closed.')")

    def test_no_answer_after_three_minutes(self):
        page, github = self.signed()
        self.confirm(page, "Yes")
        self.sent(page, github)
        page.says_after(3.1, "The computer did not answer.")
        page.press("Send again")
        page.js("new Promise(done => setTimeout(done, 9000))")
        self.assertFalse(page.js("!!document.querySelector('.note')"))
        self.assertEqual(len(github.requests), 1)  # the same id again: GitHub has it already

    def test_a_conflict_is_tried_again(self):
        page, github = self.signed()
        github.conflicts = 3
        self.confirm(page, "Yes")
        self.sent(page, github)
        self.assertFalse(page.js("!!document.querySelector('.note')"))

    def test_a_request_goes_out_by_itself_when_the_connection_is_back(self):
        page, github = self.signed()
        self.tab(page, "stars")
        github.down = True
        page.press("Nightly timer")
        page.press("Pause")
        page.wait("[...document.querySelectorAll('.note')].filter(n => n.innerText.includes('Not sent: no connection')).length === 2")
        self.assertNotIn("Nothing starts until you resume.", page.text(), "it is not paused yet")
        self.assertEqual(github.requests, [])
        github.down = False
        self.sent(page, github, 2)
        self.assertEqual([r["do"] for r in github.requests], ["set", "pause"])

    def test_a_later_change_takes_the_place_of_one_that_did_not_go_out(self):
        page, github = self.signed()
        self.tab(page, "stars")
        github.down = True
        page.press("Nightly timer")
        page.says("Not sent: no connection")
        page.press("Nightly timer")
        page.wait("document.querySelectorAll('.note').length === 1 && document.querySelector('.note').innerText.includes('Nightly: on')")
        github.down = False
        self.assertIs(self.sent(page, github)["value"], True)

    def test_who_leaves_at_once_has_still_changed_it(self):
        page, github = self.signed(speed=1)
        page.press("Pause")
        page.js("window.away = true; document.dispatchEvent(new Event('visibilitychange'))")
        self.sent(page, github)
        before = github.reads
        page.js("new Promise(done => setTimeout(done, 2500))")
        self.assertEqual(github.reads, before)  # still hidden: nothing is read for the result

    def test_a_request_survives_a_new_load(self):
        page, github = self.signed()
        self.confirm(page, "Yes")
        self.sent(page, github)
        page.go(self.address + "/")
        self.unlock(page)
        page.says("You are done.")


class Reporting(Case):
    """What each process did in the last day, with what it shows."""
    CLIP = {"kind": "video", "alt": "A clip", "file": CLIP}

    def unfold(self, page):
        self.tab(page, "report")
        page.js("document.querySelectorAll('.report details').forEach(d => { d.open = true; })")

    def reported(self, *items, **more):
        page, github = self.signed(GitHub(me__app=state(report=report(*items))), **more)
        self.unfold(page)
        return page, github

    def starts(self, page, seconds=10):
        """Wait until the video plays. When it does not, the failure says what the video itself knows."""
        try:
            page.wait("(v => v.currentTime > 0 && !v.paused)(document.querySelector('video'))", seconds)
        except AssertionError as error:
            known = page.js("(v => v && {readyState: v.readyState, networkState: v.networkState, paused: v.paused, error: v.error && `${v.error.code} ${v.error.message}`})(document.querySelector('video'))")
            raise AssertionError(f"{error}\nThe video: {json.dumps(known)}") from None

    def test_each_task_has_a_title_and_a_sentence(self):
        page, _ = self.reported(item(), item("r2", state="waits", number=0))
        for words in ("Last 24 hours", "One change merged.", "Title r1", "It works.", "It works. #5", "Waits for you"):
            page.says(words)
        self.assertEqual(page.js("document.querySelectorAll('.res :is(img, video, svg)').length"), 0)

    def test_each_constellation_and_each_result_opens_with_a_tap(self):
        page, github = self.signed(GitHub(me__app=state(report=report(item(media=self.CLIP), item("r2")))))
        self.tab(page, "report")
        seen = lambda what: page.js(f"[...document.querySelectorAll('{what}')].filter(e => e.checkVisibility()).length")  # noqa: E731
        page.says("One change merged.")
        self.assertEqual((seen(".res > summary"), seen(".res article"), github.fetched), (0, 0, []))
        page.mouse("document.querySelector('.proc > summary')")
        self.assertEqual((seen(".res > summary"), seen(".res article")), (2, 0))
        page.says("Merged, with a video")
        page.mouse("document.querySelector('.res > summary')")
        self.starts(page)
        self.assertEqual(seen(".res article"), 1)
        github.change()
        page.js("dispatchEvent(new Event('resize'))")
        self.assertEqual(seen(".res article"), 1, "it stays open when the state is read again")

    def test_a_day_without_runs(self):
        page, _ = self.signed()
        self.unfold(page)
        page.says("Did not run")

    def test_a_video_plays_muted_and_in_its_place(self):
        page, _ = self.reported(item(media=self.CLIP))
        self.starts(page)
        self.assertEqual(page.js("(v => [v.muted, v.loop, v.playsInline, v.controls, v.src.slice(0, 5), v.getAttribute('aria-label')])(document.querySelector('video'))"), [True, True, True, True, "blob:", "A clip"])

    def test_a_video_does_not_start_with_reduced_motion(self):
        page, _ = self.reported(item(media=self.CLIP), still=True)
        page.wait("document.querySelector('.med').dataset.state === 'here'")
        page.js("new Promise(done => setTimeout(done, 5000))")
        self.assertEqual(page.js("(v => [v.paused, v.currentTime])(document.querySelector('video'))"), [True, 0])

    def test_a_video_that_does_not_start_says_what_it_knows(self):
        page, _ = self.reported(item(media=self.CLIP), still=True)
        page.wait("document.querySelector('.med').dataset.state === 'here'")
        with self.assertRaisesRegex(AssertionError, r'The video: {"readyState": [2-4], "networkState": [12], "paused": true, "error": null}'):
            self.starts(page, seconds=1)

    def test_a_file_loads_when_it_comes_into_view_and_is_free_after(self):
        page, github = self.reported(item(), *[item(f"x{i}", text="Long. " * 60) for i in range(12)], item("last", media={"kind": "image", "alt": "A picture", "file": IMAGE}))
        page.js("""window.freed = []; { const free = URL.revokeObjectURL; URL.revokeObjectURL = u => { window.freed.push(u); free.call(URL, u); }; }""")
        page.js("new Promise(done => setTimeout(done, 5000))")
        self.assertEqual(github.fetched, [])
        page.js("document.querySelector('.res img').scrollIntoView()")
        page.wait("document.querySelector('.res img').naturalWidth > 0")
        self.assertEqual(github.fetched, [IMAGE])
        page.js("scrollTo(0, 0)")
        page.wait("window.freed.length === 1 && !document.querySelector('.res img').src")
        page.js("document.querySelector('.res img').scrollIntoView()")
        page.wait("document.querySelector('.res img').naturalWidth > 0")
        self.tab(page, "now")
        page.wait("window.freed.length === 2")

    def test_a_lost_or_broken_file_shows_a_calm_sign(self):
        page, github = self.signed(GitHub(me__app=state(report=report(item(media={"kind": "compare", "alt": "A screen", "before": IMAGE, "after": "0" * 64 + ".png"}), item("r2", media=self.CLIP)))))
        github.files[CLIP] = b"<html>not a video</html>"
        self.unfold(page)
        page.wait("[...document.querySelectorAll('.lost')].filter(e => e.getClientRects().length).length === 2")
        page.says("This one did not load.")
        self.assertEqual(page.js("document.querySelector('figure img').alt"), "Before: A screen")

    def test_a_file_that_is_too_large_is_not_shown(self):
        page, github = self.signed(GitHub(me__app=state(report=report(item(media={"kind": "image", "alt": "A", "file": IMAGE})))))
        github.files[IMAGE] = FILES[IMAGE] + b"\0" * (9 << 20)
        self.unfold(page)
        page.says("This one did not load.", 20)

    def test_only_pictures_and_videos_with_a_hash_for_a_name(self):
        reader = self.open("/?demo")

        def read(**media):
            return reader.js(f"import('/js/logic.js').then(l => l.read({{v: 1, report: [{{items: [{{id: 'a', media: {json.dumps(media)}}}]}}]}}).report[0].items[0].media)")
        good = "0" * 64
        self.assertEqual(read(kind="image", file=good + ".png")["file"], good + ".png")
        for name in (good + ".svg", good + ".html", good + ".mp4", good + ".constructor", "../" + good + ".png", "a.png", good + ".png?x", good, 5, None):
            self.assertIsNone(read(kind="image", file=name), name)
        self.assertIsNone(read(kind="video", file=good + ".gif"))
        self.assertIsNone(read(kind="compare", before=good + ".png"))
        self.assertIsNone(read(kind="page", file=good + ".png"))
        self.assertIsNone(read(kind="chart", chart={"type": "line", "series": [{"values": ["1", None]}]}))
        self.assertIsNone(read(kind="chart", chart={"type": "pie", "series": [{"values": [1]}]}))

    def test_a_chart_names_its_lines_and_its_highest_number(self):
        def shown(kind, x, series, unit="cm"):
            page, _ = self.reported(item(media={"kind": "chart", "alt": "Heights", "chart": {"type": kind, "unit": unit, "x": x, "series": series}}))
            page.wait("!!document.querySelector('.ch')")
            self.assertEqual(page.js("document.querySelector('.ch').getAttribute('aria-label')"), "Heights")
            # No two texts lie over each other, and all are inside.
            self.assertEqual(page.js("""(() => { const all = [...document.querySelectorAll('.ch text')], box = all.map(e => e.getBoundingClientRect()), out = document.querySelector('.ch').getBoundingClientRect(), bad = [];
              box.forEach((a, i) => { if (a.left < out.left - 1 || a.right > out.right + 1 || a.bottom > out.bottom + 3 || a.top < out.top - 3) bad.push('out: ' + all[i].textContent);
                box.slice(i + 1).forEach((b, k) => { if (Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 4) bad.push(all[i].textContent + ' / ' + all[i + k + 1].textContent); }); }); return bad; })()"""), [])
            return page.js("[...document.querySelectorAll('.ch text')].map(e => e.textContent)")
        lines = shown("line", ["Start", "", "End"], [{"name": "Left", "values": [10, 56, 20], "main": True}, {"name": "Right", "values": [9, 11, 20], "main": False}, {"name": "Back", "values": [9, None, 19], "main": False}])
        for words in ("56 cm", "Left", "Right", "Back", "Start", "End"):
            self.assertIn(words, lines)
        self.assertIn("Others", shown("line", [], [{"name": f"s{i}", "values": [i, i + 1], "main": i == 0} for i in range(9)]))
        shown("line", ["Only"], [{"name": "A very long name for a line", "values": [-3], "main": True}])
        bars = shown("bar", ["Mon", "Tue"], [{"name": "Before", "values": [4, -2], "main": False}, {"name": "After", "values": [7, 1], "main": True}])
        self.assertEqual(bars, ["Mon", "4 cm Before", "7 cm After", "Tue", "-2 cm Before", "1 cm After"])
        self.assertIn("and 3 more", shown("bar", [str(i) for i in range(15)], [{"name": "", "values": list(range(15)), "main": True}]))

    def test_a_question_keeps_the_moment_of_the_video(self):
        page, github = self.reported(item(media=self.CLIP))
        self.starts(page)
        page.js("new Promise(done => { const v = document.querySelector('video'); v.pause(); v.onseeked = done; v.currentTime = 1.5; })")
        page.press("Ask about it: Title r1")
        page.wait("document.activeElement.placeholder === 'What about this moment, at 1.5 s?'")
        page.type("textarea", "Why does it stop?")
        page.press("Send")
        page.says("At 1.5 s: Why does it stop?")
        page.says("The agent answers at its next session.")
        self.assertEqual(self.sent(page, github), {"do": "ask-about", "item": "r1", "text": "Why does it stop?", "at": 1.5})
        github.result(report=report(item(say=[{"who": "person", "text": "Why does it stop?", "when": stamp()}, {"who": "agent", "text": "The file ends there.", "when": stamp()}])))
        page.says("The file ends there.")

    def test_two_questions_about_one_result_both_go_out(self):
        page, github = self.reported(item(), speed=5)
        for words in ("First?", "Second?"):
            page.press("Ask about it: Title r1")
            page.type("textarea", words)
            page.press("Send")
            page.says(words)
        self.assertEqual(self.sent(page, github, 2), {"do": "ask-about", "item": "r1", "text": "Second?", "at": None})


class Requests(Case):
    def test_a_request_that_somebody_replaced_is_told(self):
        """The result is of this id, and of another file than the one that this device sent."""
        page, github = self.signed(path="/#now")
        page.press("Pause")
        self.sent(page, github)
        one = {"id": github.requests[0]["id"], "ok": True, "text": "Resumed.", "when": stamp(), "do": "resume", "by": "me", "sum": "0" * 40}
        github.change(results=[one])
        page.says("somebody put another one in its place")
        self.tab(page, "work")
        page.wait("document.body.textContent.includes('Not this device')")

    def test_a_result_of_the_request_itself_ends_it(self):
        page, github = self.signed(path="/#now")
        page.press("Pause")
        self.sent(page, github)
        body = json.dumps(github.requests[0], ensure_ascii=False, separators=(",", ":")).encode()
        one = {"id": github.requests[0]["id"], "ok": True, "text": "Paused.", "when": stamp(), "do": "pause", "by": "me", "sum": hashlib.sha1(b"blob %d\0" % len(body) + body).hexdigest()}
        github.change(paused=True, results=[one])
        page.wait("!!document.querySelector('.top button')?.textContent.includes('Resume')")
        self.tab(page, "work")
        page.wait("document.body.textContent.includes('This device')")
        self.assertNotIn("in its place", page.js("document.body.textContent"))

    def test_the_hash_is_that_of_git(self):
        page = self.open()
        body = {"v": 1, "text": "è un'altra"}
        said = page.js(f"import('/js/logic.js').then(l => l.sum({json.dumps(body)}))")
        data = json.dumps(body, ensure_ascii=False, separators=(",", ":")).encode()
        self.assertEqual(said, hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest())

    def test_the_last_requests_are_listed_and_a_strange_one_is_marked(self):
        """Who has the token can send one too, and then nothing else on the page tells it."""
        others = [{"id": "o1", "ok": True, "text": "Resumed.", "when": stamp(60), "do": "resume", "by": "me"}, {"id": "o2", "ok": False, "text": "No.", "when": stamp(90), "do": "", "by": "mallory"},
                  {"id": "o3", "ok": True, "text": "From a runner without times."}]
        page, github = self.signed(GitHub(me__app=state(results=others)), "/#now")
        page.press("Pause")
        self.sent(page, github)
        github.change(paused=True, results=[*others, {"id": github.requests[0]["id"], "ok": True, "text": "Paused.", "when": stamp(), "do": "pause", "by": "me"}])
        page.wait("!!document.querySelector('.top button')?.textContent.includes('Resume')")
        rows = "[...document.querySelectorAll('.rest > details')].find(d => d.firstChild.textContent === 'Last requests')?.querySelectorAll('.row')"
        read = f"[...({rows} ?? [])].map(r => [r.querySelector('b').textContent, r.querySelector('small').textContent.split('. ').slice(1).join('. '), r.lastChild.textContent])"
        want = [["Pause", "Paused.", "This device"], ["Resume", "Resumed.", "Not this device"], ["A request that was not read", "Refused. No.", "Not this device: mallory"]]
        self.tab(page, "work")
        page.wait(f"{rows}?.length === 3")
        self.assertEqual(page.js(read), want)
        page.go(self.address + "/")
        self.unlock(page)
        page.wait("!!document.querySelector('nav')")
        self.tab(page, "work")
        self.assertEqual(page.js(read), want, "the device remembers what it sent")


class Steering(Case):
    def running(self, **more):
        return {**state()["constellations"][0], "running": {"agent": "builder", "since": stamp(3), "does": "Writes the parser.", "url": "https://github.com/me/app/issues/4", "restless_until": None, "stops": "", **more}}

    def test_pause_and_resume(self):
        page, github = self.signed()
        page.press("Pause")
        page.says("Your computer pauses when it has your request.")
        self.assertEqual(self.sent(page, github), {"do": "pause"})
        page.says("Pausing")
        self.assertNotIn("Nothing starts until you resume.", page.text(), "the computer did not say so yet")
        github.result(paused=True)
        page.says("Nothing starts until you resume.")
        page.press("Resume")
        page.says("The agents go on when your computer has your request.")
        self.assertEqual(self.sent(page, github, 2), {"do": "resume"})

    def test_an_older_computer_gets_the_requests_that_it_knows(self):
        """Everybody has the newest page at once, and a runner from before 0.3.17 refuses a key that it does not know."""
        for runner, head in (("0.3.16", False), ("0.2.9", False), ("", False), ("0.3.17", True), ("0.10.0", True), ("1.0.0", True)):
            with self.subTest(runner):
                page, github = self.signed(GitHub(me__app=state(runner=runner)))
                page.press("Yes")
                page.press("Confirm")
                self.assertEqual(self.sent(page, github, lacks=() if head else ("head",)), {"do": "answer", "ask": "issue-12", "value": "yes", **({"head": "a" * 40} if head else {})})

    def test_each_setting(self):
        page, github = self.signed()
        self.tab(page, "stars")
        base, count = {"do": "set", "constellation": "nightly"}, 0

        def check(agent, key, value):
            nonlocal count
            count += 1
            self.assertEqual(self.sent(page, github, count), {**base, "agent": agent, "key": key, "value": value})
        page.press("Nightly timer")
        check(None, "on", False)
        page.js("document.querySelector('.map g[role=button]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
        page.says("Builder in Nightly")
        labels = page.js("[...document.querySelectorAll('.pan label')].map(l => l.firstChild.data)")
        self.assertEqual(labels, ["Model", "Effort", "Method", "Limit in minutes", "Tasks each time"])
        for i, (key, value) in enumerate((("model", "m2"), ("effort", "low"), ("method", "duo"))):
            page.js(f"{{const e = document.querySelectorAll('.pan select')[{i}]; e.value = '{value}'; e.dispatchEvent(new Event('change', {{bubbles: true}}))}}")
            check("builder", key, value)
        for i, (key, value) in enumerate((("max_minutes", 90), ("max_tasks", 5))):
            page.js(f"{{const e = document.querySelectorAll('.pan input')[{i}]; e.value = '9999'; e.dispatchEvent(new Event('change', {{bubbles: true}})); window.back = e.value; e.value = '{value}'; e.dispatchEvent(new Event('change', {{bubbles: true}}))}}")
            self.assertNotEqual(page.js("window.back"), "9999")
            check("builder", key, value)

    def test_the_harness_choice_needs_two_that_are_ready(self):
        ready = state()
        ready["available"]["agents"][1].update(ready=True, models=[{"id": "z", "name": "Zed"}], efforts=["deep"])
        page, github = self.signed(GitHub(me__app=ready))
        self.tab(page, "stars")
        page.js("document.querySelector('.map g[role=button]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
        page.says("Coding agent")
        page.pick(".pan select", "h2")
        page.says("Zed, deep")
        self.assertEqual(self.sent(page, github)["value"], "h2")

    def test_only_the_last_of_two_quick_changes_goes_out(self):
        page, github = self.signed(speed=5)
        self.tab(page, "stars")
        page.press("Nightly timer")
        page.press("Nightly timer")
        self.assertIs(self.sent(page, github)["value"], True)

    def test_run_once_restless_and_stop(self):
        page, github = self.signed()
        self.tab(page, "stars")
        page.press("Run once")
        page.says("Starts soon")
        self.assertEqual(self.sent(page, github), {"do": "run-once", "constellation": "nightly"})
        github.result()
        page.wait("!document.querySelector('.rl').disabled")
        page.press("Nightly restless")
        self.assertTrue(page.js("document.querySelector('.pan select').options[0].textContent.startsWith('Your ranking: ')"))
        self.assertRegex(page.js("document.querySelector('.pan input').value"), r"^\d{4}-\d\d-\d\dT08:00$")
        for wrong in ("2020-01-01T08:00", "2099-01-01T08:00", ""):
            page.pick(".pan input", wrong)
            page.wait("document.querySelector('.pan .hot').disabled")
        until = page.js("import('/js/logic.js').then(l => l.local(Date.now() + 864e5))")
        page.pick(".pan input", until)
        page.wait("!document.querySelector('.pan .hot').disabled")
        self.assertEqual(page.js("document.querySelector('.pan select').options[3].value"), "any")
        page.pick(".pan select", "7")
        page.press("Start restless run")
        self.assertEqual(self.sent(page, github, 2), {"do": "restless", "constellation": "nightly", "until": page.js(f"new Date('{until}').toISOString()"), "prefer": 7})
        github.result(constellations=[self.running(restless_until="2027-03-01T10:00:00Z")])
        page.says("Until 1 March")
        switch = "(b => [b.getAttribute('aria-checked'), b.disabled])(document.querySelector('.rl'))"
        self.assertEqual(page.js(switch), ["true", False])
        page.press("Nightly restless")
        page.says("Ends after this round, when your computer has your request")
        self.assertEqual(self.sent(page, github, 3), {"do": "stop-round", "constellation": "nightly"})

    STOP, UNDO = {"do": "stop", "constellation": "nightly"}, {"do": "stop-undo", "constellation": "nightly"}
    SWITCH = "(b => [b.getAttribute('aria-checked'), b.disabled, b.querySelector('small').textContent])(document.querySelector('.rl'))"

    def at_work(self, **more):
        page, github = self.signed(GitHub(me__app=state(constellations=[self.running(restless_until="2027-03-01T10:00:00Z", **more)])))
        self.tab(page, "stars")
        return page, github

    def test_a_planned_end_is_shown_and_can_be_undone(self):
        """By the button, or by the switch. The switch is never blocked while the way back is open."""
        for stops, says, back in (("round", "Ends after this round", "Undo the stop of Nightly"), ("round", "Ends after this round", "Nightly restless"),
                                  ("session", "Stops after the builder’s session", "Nightly restless")):
            with self.subTest(stops, back=back):
                page, github = self.at_work(stops=stops)
                page.says(says)
                on, off, small = page.js(self.SWITCH)
                self.assertEqual((on, off, small[:32]), ("false", False, "Switch it on to go on until 1 Mar"[:32]))
                self.assertEqual(page.js("[...document.querySelectorAll('main button')].some(b => b.textContent === 'Stop after this session')"), stops == "round")
                page.press(back)
                page.says("Goes on, when your computer has your request")
                self.assertEqual(self.sent(page, github), self.UNDO)
                github.result(ok=False, text="It is too late: the run of nightly has ended.", constellations=state()["constellations"])
                page.says("It is too late: the run of nightly has ended.")
                self.assertNotIn("Goes on", page.text())

    def test_a_stop_that_did_not_go_out_is_only_dropped(self):
        page, github = self.at_work()
        page.press("Stop after this session")
        page.says("Stops after the builder’s session, when your computer has your request")
        page.press("Nightly restless")
        page.wait(f"{self.SWITCH}[0] === 'true'")
        page.press("Stop after this session")
        self.assertEqual(self.sent(page, github), self.STOP)
        page.press("Undo the stop of Nightly")
        self.assertEqual(self.sent(page, github, 2), self.UNDO)

    def test_too_late_and_an_older_computer_offer_no_way_back(self):
        """A runner before 0.3.18 says `stopping`, and knows no undo."""
        old = self.running(restless_until="2027-03-01T10:00:00Z")
        del old["running"]["stops"]
        for running, says in ((self.running(restless_until="2027-03-01T10:00:00Z", stops="now"), "Ends now"),
                              ({**old, "running": {**old["running"], "stopping": True}}, "Stops after the builder’s session"),
                              ({**old, "running": {**old["running"], "stopping": False}}, "Until 1 March")):
            with self.subTest(says):
                page, github = self.signed(GitHub(me__app=state(constellations=[running])))
                self.tab(page, "stars")
                page.says(says)
                self.assertTrue(page.js(self.SWITCH)[1])
                self.assertFalse(page.js("[...document.querySelectorAll('main button')].some(b => b.textContent === 'Undo')"))
                if says.startswith("Until"):
                    page.press("Stop after this session")
                    self.assertEqual(self.sent(page, github), self.STOP)

    def test_a_pause_is_a_planned_end_too(self):
        page, _ = self.signed(GitHub(me__app=state(paused=True, constellations=[self.running()])))
        self.tab(page, "stars")
        page.says("Stops after the builder’s session, because Pulsar is paused")

    def test_the_star_at_work_says_what_it_does(self):
        page, _ = self.signed(GitHub(me__app=state(constellations=[self.running()])))
        self.tab(page, "stars")
        page.says("Builder writes the parser. #4")
        self.assertEqual(page.js("document.querySelectorAll('.map .pulse').length"), 1)

    def test_a_switch_says_its_state_without_colour_too(self):
        page, github = self.signed()
        self.tab(page, "stars")
        look = "(b => [b.getAttribute('aria-checked'), getComputedStyle(b).backgroundColor, getComputedStyle(b, '::before').left])(document.querySelector('.sw'))"
        page.wait(f"{look}[2] === '28px'")
        self.assertEqual(page.js(look)[:2], ["true", "rgb(255, 184, 77)"])
        page.press("Nightly timer")
        page.wait(f"{look}[2] === '16px'")
        self.assertEqual(page.js(look)[0], "true", "the computer has not done it yet")
        page.says("Turns off when your computer has it")
        self.sent(page, github)
        github.result(constellations=[{**state()["constellations"][0], "on": False}])
        page.wait(f"{look}[2] === '4px'")
        self.assertEqual(page.js(look)[0], "false")
        self.assertNotEqual(page.js(look)[1], "rgb(255, 184, 77)")

    def test_more_than_five_constellations_go_on_to_the_right(self):
        crowd = [{**state()["constellations"][0], "id": f"sky-{n}", "running": None} for n in range(9)]
        seen = "[...document.querySelectorAll('#trace text[font-weight]')].filter(t => { const b = t.getBoundingClientRect(); return b.left >= 0 && b.right <= innerWidth; }).map(t => t.textContent)"
        for many in (5, 6, 9):
            page, _ = self.signed(GitHub(me__app=state(constellations=crowd[:many])))
            with self.subTest(many):
                self.assertEqual(sorted(page.js(seen)), [f"Sky-{n}" for n in range(5)])
                self.assertEqual(page.js("(t => t.scrollWidth > t.clientWidth)(document.querySelector('#trace'))"), many > 5)
                page.js("document.querySelector('#trace').scrollLeft = 9999")
                self.assertIn(f"Sky-{many - 1}", page.js(seen))
                self.assertLessEqual(page.js("document.documentElement.scrollWidth - innerWidth"), 0, "only the sky moves to the side")
        page, _ = self.signed(GitHub(me__app=state(constellations=crowd)), width=1100)
        self.assertEqual(sorted(page.js(seen)), [f"Sky-{n}" for n in range(9)], "a wide page has the room for all")
        crowd = [dict(crowd[0], id=f"sky-{n}") for n in range(16)]
        for width, bar in ((390, 0), (1100, 3)):  # a finger needs no bar, a mouse does
            page, _ = self.signed(GitHub(me__app=state(constellations=crowd)), width=width)
            self.assertEqual(page.js("(t => t.offsetHeight - t.clientHeight)(document.querySelector('#trace'))"), bar, width)
        color = "getComputedStyle(document.querySelector('#trace'), '::-webkit-scrollbar-thumb').backgroundColor"
        for y, shown in ((5, False), (250, True), (5, False)):
            page.call("Input.dispatchMouseEvent", type="mouseMoved", x=300, y=y)
            page.wait(f"({color} !== 'rgba(0, 0, 0, 0)') === {str(shown).lower()}")

    def test_a_star_of_the_sky_leads_to_its_constellation(self):
        page, _ = self.signed()
        page.js("document.querySelector('#trace g').focus()")
        page.key("Enter", 13)
        page.wait("location.hash === '#stars' && document.activeElement.textContent === 'Nightly'")


class Lines(Case):
    """A constellation where one agent chooses, and one line runs."""

    def team(self, agent=None, tasks=(), **more):
        stars = [{**state()["constellations"][0]["agents"][0], "id": name} for name in ("planner", "builder", "reviewer", "scientist", "reviewer-2")]
        running = agent and {"agent": agent, "since": stamp(3), "does": "Works on #4.", "url": "", "restless_until": None, "stops": ""}
        team = {**state()["constellations"][0], "loop": [], "agents": stars, "running": running, "first": ["planner"], "lines": [
            {"id": "build", "mark": "", "agents": ["builder", "reviewer"]}, {"id": "research", "mark": "explore", "agents": ["scientist", "reviewer-2"]}], **more}
        return state(constellations=[team], tasks=[{"number": n, "title": f"Task {n}", "state": kind, "url": f"https://github.com/me/app/issues/{n}", "by": "", "mark": mark} for n, kind, mark in tasks])

    WAITING = ((4, "in-progress", ""), (5, "ready-for-agent", ""), (6, "changes-requested", ""), (7, "blocked", ""), (8, "ready-for-agent", "explore"))
    # Of each line: its words, and whether its way is bright. Then the number of lights that move.
    LOOK = """[...document.querySelectorAll('.map g[aria-label^=Line]')].map(g => [g.getAttribute('aria-label'), !g.parentNode.querySelector('path').getAttribute('stroke-dasharray')])
        .concat([getComputedStyle(document.querySelector('.map .comet') ?? document.body).animationName])"""

    def test_the_line_at_work_is_bright_and_the_other_is_dim(self):
        for agent, tasks, build, research, light in (
                ("planner", self.WAITING, ["2 tasks", True], ["1 task", True], "none"), ("builder", self.WAITING, ["At work, 2 wait", True], ["1 task", False], "comet"),
                ("reviewer-2", self.WAITING[4:], ["Nothing to do", False], ["At work, 1 waits", True], "comet"), (None, self.WAITING[:4], ["2 tasks", True], ["Nothing to do", False], "none")):
            with self.subTest(agent):
                page, _ = self.signed(GitHub(me__app=self.team(agent, tasks)))
                self.tab(page, "stars")
                page.says("The planner chooses. Only the line with a task runs.")
                self.assertEqual(page.js(self.LOOK), [[f"Line Build: {build[0]}", build[1]], [f"Line Research: {research[0]}", research[1]], light])
        page, _ = self.signed(GitHub(me__app=self.team("builder")), still=True)
        self.tab(page, "stars")
        self.assertEqual(page.js("getComputedStyle(document.querySelector('.comet')).display"), "none", "with reduced motion no light stands on the way")

    def test_a_task_goes_to_the_other_line(self):
        page, github = self.signed(GitHub(me__app=self.team("builder", self.WAITING)))
        self.tab(page, "stars")
        page.js("document.querySelector('.map g[aria-label^=Line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
        page.says("Tasks without the label “explore”")
        moves = "[...document.querySelectorAll('.task button')].map(b => b.getAttribute('aria-label'))"
        self.assertEqual(page.js(moves), [f"Move #{n} to Research" for n in (5, 6, 7)], "the one that an agent works on stays")
        page.press("Move #5 to Research")
        page.wait(f"{moves}.length === 2")
        self.assertEqual(page.js(self.LOOK)[1][0], "Line Research: 2 tasks")
        self.assertEqual(self.sent(page, github), {"do": "task-line", "number": 5, "mark": "explore"})

    def test_tasks_that_no_line_takes_are_told(self):
        page, _ = self.signed(GitHub(me__app=self.team(None, self.WAITING, on=False)))
        self.tab(page, "stars")
        page.says("1 task with the label “explore” waits. No constellation that is on takes it.")

    def test_other_agents_keep_the_lines(self):
        """The page shows at once what `lines.reorder` of the runner makes of the same order."""
        page, github = self.signed(GitHub(me__app={**self.team(), "crew": Making.CREW}))
        order = ["planner", "scribe", "reviewer", "builder", "scientist", "tester"]
        shown = page.js(f"import('/js/logic.js').then(l => {{ const c = l.relined({json.dumps(github.states['me/app']['constellations'][0])}, {json.dumps(order)}); return [c.first, ...c.lines.map(x => x.agents)]; }})")
        first, branches = lines.reorder(["planner"], [{"agents": ["builder", "reviewer"]}, {"agents": ["scientist", "reviewer-2"]}], order)
        self.assertEqual(shown, [first, *(line["agents"] for line in branches)])


class Making(Case):
    CREW = [{"id": "builder", "can": "code", "does": "Build."}, {"id": "reviewer", "can": "review", "does": "Decide."}, {"id": "planner", "can": "plan", "does": "Plan."}]

    def test_a_new_constellation_from_the_agents_there_are(self):
        page, github = self.signed(GitHub(me__app=state(crew=self.CREW, removed=["hotfix"])))
        self.tab(page, "stars")
        page.press("Edit")
        page.press("New")
        page.says("A new constellation")
        go = "[...document.querySelectorAll('.make button')].find(b => b.textContent === 'Add').disabled"
        tap = lambda n: page.js(f"document.querySelectorAll('.make .pick button')[{n}].click()")  # noqa: E731
        tap(2)
        tap(0)
        page.says("Nobody reviews here.")
        self.assertTrue(page.js(go), "it has no name")
        for name, words in (("Nightly", "This name is taken."), ("builder", "This name is taken."), ("Hotfix", "You removed one with this name.")):
            page.js("document.querySelector('#name').value = ''")
            page.type("#name", name)
            page.says(words)
            self.assertTrue(page.js(go))
        tap(1)
        page.wait("document.querySelectorAll('.make svg g[role]').length === 3")
        self.assertFalse(page.js("document.body.textContent.includes('Nobody reviews here.')"))
        page.js("document.querySelector('#name').value = ''")
        page.type("#name", "Évening tests!")
        page.pick(".make select", "Mon..Fri")
        page.wait("!!document.querySelector('.make input[type=time]')")
        page.pick(".make input[type=time]", "18:30")
        page.press("Add")
        page.says("New when you save")
        self.assertEqual(github.requests, [], "a draft stays on the page")
        page.press("Save")
        page.says("Your computer makes it now")
        self.assertEqual(self.sent(page, github), {"do": "constellation-add", "constellation": "evening-tests", "does": "", "agents": ["planner", "builder", "reviewer"], "schedule": "Mon..Fri *-*-* 18:30:00"})

    def saved(self, page):
        page.wait("document.querySelector('.save .go')?.disabled === false")
        page.press("Save")
        page.wait("location.hash === '#stars'")

    def test_remove_waits_for_save_and_can_be_taken_back(self):
        page, github = self.signed(GitHub(me__app=state(crew=self.CREW, removed=[])))
        self.tab(page, "stars/edit")
        page.wait("document.querySelector('.save .go').disabled")
        page.press("Remove Nightly")
        page.says("Removed when you save")
        page.press("Keep Nightly")
        page.wait("document.querySelector('.save .go').disabled")
        page.press("Remove Nightly")
        page.press("Cancel")
        page.wait("location.hash === '#stars'")
        self.assertEqual(github.requests, [], "nothing goes out before the save")
        page.press("Edit")
        page.wait("!!document.querySelector('.save') && document.querySelector('.save .go').disabled")
        page.press("Remove Nightly")
        self.saved(page)
        self.assertEqual(self.sent(page, github), {"do": "constellation-remove", "constellation": "nightly"})
        github.result(constellations=[], removed=["nightly"])
        page.press("Edit")
        page.press("Bring back nightly")
        page.says("Comes back when you save")
        self.saved(page)
        self.assertEqual(self.sent(page, github, 2), {"do": "constellation-back", "constellation": "nightly"})

    def test_each_inner_screen_has_an_arrow_back(self):
        page = self.open("/?demo#stars", speed=1)
        page.wait("!!document.querySelector('main section')")
        for inner, outer in (("stars/edit", "stars"), ("stars/new", "stars/edit"), ("work/2", "work"), ("work/new", "work"), ("work/2/change", "work/2")):
            self.tab(page, inner)
            page.wait("!!document.querySelector('.to svg')")
            page.mouse("document.querySelector('.to')")
            page.wait(f"location.hash === '#{outer}'")
        self.tab(page, "work")
        page.press("Change order")
        page.press("Back to Milestones")
        page.wait("!document.querySelector('.to') && !document.querySelector('.move')")

    def test_the_arrow_keeps_the_draft(self):
        page, github = self.signed(GitHub(me__app=state(crew=self.CREW)))
        self.tab(page, "stars/edit")
        page.press("Remove Nightly")
        page.press("Back to Constellations")
        page.press("Edit: not saved yet")
        page.says("Removed when you save")
        self.assertEqual(github.requests, [])

    def test_no_button_while_it_runs_or_with_an_older_runner(self):
        busy = {**state()["constellations"][0], "running": {"agent": "builder", "since": stamp(3), "does": "Writes.", "url": "", "restless_until": None, "stops": ""}}
        for more in ({"crew": self.CREW, "constellations": [busy]}, {}):
            page, _ = self.signed(GitHub(me__app=state(**more)))
            self.tab(page, "stars")
            self.assertEqual(page.js("[...document.querySelectorAll('main button')].some(b => b.textContent === 'Edit')"), bool(more))
            self.tab(page, "stars/edit")
            self.assertFalse(page.js("[...document.querySelectorAll('main button')].some(b => b.textContent === 'Remove')"))

    def test_other_agents_and_another_time(self):
        nightly = state()["constellations"][0]
        page, github = self.signed(GitHub(me__app=state(crew=self.CREW, constellations=[{**nightly, "changed": True}])))
        self.tab(page, "stars")
        self.assertFalse(page.js("[...document.querySelectorAll('main button')].some(b => ['Remove', 'Change', 'New', 'Set time'].includes(b.textContent))"), "the list itself stays clean")
        page.press("Edit")
        page.press("Change Nightly")
        page.wait("document.querySelectorAll('.make svg g[role]').length === 2")
        self.assertEqual(page.js("[!!document.querySelector('#name'), document.querySelector('.make select').value, document.querySelector('.make input[type=time]').value]"), [False, "", "22:30"])
        page.press("OK")
        page.wait("document.querySelector('.save .go')?.disabled")  # nothing changed, so there is nothing to save
        page.press("Change Nightly")
        page.wait("document.querySelectorAll('.make .pick button').length === 3")
        page.js("document.querySelectorAll('.make .pick button')[2].click()")
        page.pick(".make select", "Mon..Fri")
        page.pick(".make input[type=time]", "07:15")
        page.press("OK")
        for words in ("Builder, Reviewer, Planner", "Weekdays at 07:15", "Changed when you save"):
            page.says(words)
        self.assertEqual(github.requests, [])
        self.saved(page)
        self.sent(page, github, 2)
        self.assertEqual([{k: v for k, v in b.items() if k not in ("v", "id", "made")} for b in github.requests], [
            {"do": "constellation-agents", "constellation": "nightly", "agents": ["builder", "reviewer", "planner"]},
            {"do": "set", "constellation": "nightly", "agent": None, "key": "schedule", "value": "Mon..Fri *-*-* 07:15:00"}])
        github.result(at=0)
        github.result(at=1)
        page.press("Edit")
        page.press("Change Nightly")
        page.press("Use the project’s own agents")
        self.saved(page)
        self.assertEqual(self.sent(page, github, 3), {"do": "constellation-agents", "constellation": "nightly", "agents": []})


class Ranking(Case):
    def shown(self, page):
        return page.js("[...document.querySelectorAll('.rank')].map(e => e.querySelector('.nr').textContent + e.querySelector('.open b').textContent).join()")

    def three(self):
        one = state()["milestones"][0]
        page, github = self.signed(GitHub(me__app=state(milestones=[{**one, "number": n, "short": s} for n, s in ((7, "A"), (8, "B"), (9, "C"))])), "/#work", speed=5)
        page.wait("document.querySelectorAll('.rank').length === 3")
        return page, github

    def test_the_order_changes_after_a_button_and_a_yes(self):
        page, github = self.three()
        self.assertEqual((self.shown(page), page.js("document.querySelectorAll('.move').length")), ("1A,2B,3C", 0), "locked")
        page.press("Change order")
        page.wait("document.querySelectorAll('.move').length === 3")
        self.assertTrue(page.js("document.querySelector('[aria-label=\"A: higher\"]').disabled && document.querySelector('[aria-label=\"C: lower\"]').disabled"))
        self.assertTrue(page.js("[...document.querySelectorAll('.save button')][0].disabled"), "nothing changed yet")
        for move, then in (("C: higher", "1A,2B,2C"), ("C: higher", "1A,2C,3B"), ("A: lower", "1A,1C,2B")):
            page.press(move)
            page.js("new Promise(done => setTimeout(done, 100))")
            self.assertEqual(self.shown(page), then, move)
        page.press("Save the order")
        page.says("Use this order from now on?")
        self.assertEqual(github.requests, [], "nothing goes out before the yes")
        page.press("Yes, use it")
        self.assertEqual(self.sent(page, github), {"do": "rank", "order": [[7, 9], [8]]})
        self.assertEqual((self.shown(page), page.js("document.querySelectorAll('.move').length")), ("1A,1C,2B", 0), "locked again")

    def test_cancel_leaves_the_order(self):
        page, github = self.three()
        page.press("Change order")
        page.press("C: higher")
        page.press("Cancel")
        page.wait("!document.querySelector('.move')")
        self.assertEqual((self.shown(page), github.requests), ("1A,2B,3C", []))


class Jobs(Case):
    def at(self, *jobs, places=(), **more):
        page, github = self.signed(GitHub(me__app=state(jobs=list(jobs), places=list(places), **more)))
        self.tab(page, "work/jobs")
        return page, github

    def test_nothing_new_without_a_job_and_a_place(self):
        for more in ({}, {"jobs": [], "places": []}, {"jobs": "x", "places": [None]}):  # the first one: a computer from before
            page, _ = self.signed(GitHub(me__app=state(**more)))
            for tab in ("now", "work", "work/jobs"):
                self.tab(page, tab)
                self.assertNotRegex(page.text(), r"\b[Jj]obs?\b")
            self.assertEqual(page.errors, [])

    def test_the_way_from_the_first_screen(self):
        page, _ = self.at(job(), job(id="j0000000b", state="queued", place="", note="attic is full"))
        self.tab(page, "now")
        page.says("1 job runs, 1 waits.")
        page.press("See it")
        page.says("Waits: attic is full.")

    def test_what_is_said_of_a_job_and_a_place(self):
        """One line for each state that a person must tell from the others."""
        for given, words in ((dict(), "Runs for 1.5 h. The estimate is 4 h."), (dict(hours=1), "The estimate was 1 h."), (dict(progress=[4, 0]), "Pulsar ends it after 6 h."), (dict(note="no new line in its log for 2 hours"), "No new line"),
                             (dict(stopping=True, note="is being stopped"), "Is being stopped."), (dict(state="sending", note="the code goes there"), "On its way there: the code goes there."), (dict(state="new-word"), "New-word,")):
            page, _ = self.at(job(**{"ended": "" if given.get("state") != "new-word" else stamp(3), **given}))
            with self.subTest(words):
                self.assertIn(words, page.text().replace("\u00a0", " "))
        rows = {"free": spot("a"), "busy": spot("b", jobs=1), "taken": spot("c", gpus=[{"name": "x", "gb": 1, "taken": True}]), "login": spot("d", needs_login=True, away=stamp(9)), "new": spot("e", ready=False), "room": spot("f", jobs=1, jobs_most=0)}
        page, _ = self.at(places=rows.values())
        self.assertEqual(page.js("[...document.querySelectorAll('.spots .tag')].map(e => e.textContent)"), ["Free", "Busy", "Busy", "Needs a login", "Not tested yet", "Room for more: 1 job there"])
        self.assertIn("pulsar place login d", page.text())

    def test_stop_asks_first_and_names_the_job(self):
        page, github = self.at(job(), job("Other", id="j0000000b"))
        page.press("Stop Other")
        page.press("No")
        page.press("Stop Other")
        self.assertEqual(github.requests, [])
        page.press("Yes, stop it")
        self.assertEqual(self.sent(page, github), {"do": "job-stop", "job": "j0000000b"})
        page.says("Stops when your computer has your request.")
        page.press("Stop Train")
        page.press("Yes, stop it")
        self.assertEqual(self.sent(page, github, 2)["job"], "j0000000a")
        github.result(ok=False, text="Pulsar does not know this request.")  # a computer that is older than the page
        page.says("Pulsar does not know this request.")
        self.assertTrue(page.js("[...document.querySelectorAll('.run button')].some(b => b.getAttribute('aria-label') === 'Stop Train')"), "it can be tried again")

    def test_a_question_and_its_answer(self):
        page, github = self.at(job())
        page.press("Ask about Train")
        page.type("textarea", "How far is it?")
        page.press("Send")
        self.assertEqual(self.sent(page, github), {"do": "job-ask", "job": "j0000000a", "text": "How far is it?"})
        page.says("The agent reads the log of the job.")
        said = [{"who": "person", "text": "How far is it?", "when": stamp()}, {"who": "agent", "text": "It is at 40 percent.", "when": stamp()}]
        github.result(jobs=[job(say=said)])
        page.says("It is at 40 percent.")
        self.assertEqual(page.js("document.querySelectorAll('.say p').length"), 2, "the question stands there once")


class Foot(Case):
    def test_it_stands_at_the_bottom_with_room_for_a_finger(self):
        for path, github in (("/?demo=quiet#now", None), ("/", GitHub(me__app=state(asks=[])))):
            for width in (360, 1200):
                page = self.open(path, github, width=width)
                if github:
                    self.enter(page)
                page.wait("!!document.querySelector('nav') && !!document.querySelector('.foot')")
                self.assertGreaterEqual(page.js("Math.round(document.querySelector('.foot').getBoundingClientRect().bottom + scrollY)"), 900, "also under a short page")
                self.assertEqual(page.js("[...document.querySelectorAll('.foot :is(a, button)')].filter(e => e.getBoundingClientRect().height < 44).length"), 0)
                self.assertEqual(page.js("document.querySelector('.foot').getBoundingClientRect().width"), page.js("document.documentElement.clientWidth"), "the line goes from side to side")


class Talking(Case):
    def talk(self, **more):
        return {"id": "", "about": "new", "wish": "Search", "status": "asking", "count": 1, "ask": None, "draft": None, "why": "", **more}

    def test_an_interview_from_the_wish_to_the_milestone(self):
        page, github = self.signed()
        self.tab(page, "work")
        page.press("New")
        page.type("textarea", "Search")
        page.press("Start")
        page.says("The planner thinks.")
        first = self.sent(page, github)
        self.assertEqual({k: first[k] for k in ("do", "about", "wish")}, {"do": "talk-start", "about": "new", "wish": "Search"})
        talk = {"id": first["talk"]}
        which = {"talk": first["talk"]}
        github.change(talks=[self.talk(**talk, ask={"kind": "choice", "title": "For whom?", "why": "It matters.", "options": [{"text": "Me", "effect": ""}, {"text": "All", "effect": ""}], "best": 0})])
        page.says("For whom?")
        page.press("Me")
        self.assertEqual(len(github.requests), 1)
        page.press("Confirm")
        page.says("The planner thinks.")
        self.assertEqual(self.sent(page, github, 2), {"do": "talk-answer", **which, "count": 1, "value": "Me"})
        github.change(talks=[self.talk(**talk, count=2, ask={"kind": "text", "title": "How do you see it?", "why": "", "options": [{"text": "A list shows", "effect": ""}], "best": 0})])
        page.says("How do you see it?")
        self.assertEqual(page.js("document.querySelector('textarea').value"), "A list shows")
        page.press("Send")
        self.assertEqual(self.sent(page, github, 3)["value"], "A list shows")
        draft = {"short": "Find it", "plain": "You find a note.", "done_when": ["A list shows."], "due": "2027-03-01", "tasks": 6}
        github.change(talks=[self.talk(**talk, count=3, status="draft", draft=draft)])
        page.says("Create this milestone?")
        page.says("Due 1 March, 6 tasks")
        page.press("Change it")
        page.type("textarea", "Less")
        page.press("Send")
        self.assertEqual(self.sent(page, github, 4), {"do": "talk-answer", **which, "count": 3, "value": "Less"})
        github.change(talks=[self.talk(**talk, count=4, status="draft", draft=draft)])
        page.press("Create")
        self.assertEqual(self.sent(page, github, 5), {"do": "talk-create", **which})

    def test_a_waiting_question_shows_on_the_first_screen(self):
        page, _ = self.signed(GitHub(me__app=state(asks=[], talks=[self.talk(id="t9", ask={"kind": "text", "title": "Which?", "options": [], "best": None})])))
        page.says("Your call on 1 thing")
        page.press("Answer")
        page.says("Which?")

    def test_a_failed_interview_and_a_cancelled_one(self):
        page, github = self.signed(GitHub(me__app=state(talks=[self.talk(id="t1", status="failed", why="The plan has no room.")])))
        self.tab(page, "work/talk/t1")
        page.says("The plan has no room.")
        page.press("Stop this interview")
        self.assertEqual(self.sent(page, github), {"do": "talk-cancel", "talk": "t1"})

    def test_a_finished_interview_is_not_in_the_list(self):
        page, _ = self.signed(GitHub(me__app=state(talks=[self.talk(id="t1", status="done", wish="Old wish"), self.talk(id="t2", status="thinking", wish="New wish")])))
        self.tab(page, "work")
        page.says("New wish")
        self.assertNotIn("Old wish", page.text())

    def test_only_the_person_closes_a_milestone(self):
        page, github = self.signed(GitHub(me__app=state(milestones=[dict(state()["milestones"][0], done=2, total=2)])))
        self.tab(page, "work")
        page.says("All 2 tasks done")
        page.mouse("document.querySelector('.mrow .open')")
        page.press("Close it")
        page.says("Undo")
        self.assertEqual(self.sent(page, github), {"do": "milestone-close", "number": 7})

    def test_a_milestone_opens_changes_and_moves(self):
        page, github = self.signed()
        self.tab(page, "work")
        page.mouse("document.querySelector('.mrow .open')")
        page.says("Done when")
        self.assertEqual(page.js("[...document.links].find(a => a.textContent === 'Open on GitHub').href"), "https://github.com/me/app/milestone/7")
        page.pick("input[type=date]", "0002-01-01")
        page.pick("input[type=date]", "2027-04-01")
        self.assertEqual(self.sent(page, github), {"do": "milestone-due", "number": 7, "due": "2027-04-01"})
        page.press("Change with the planner")
        page.type("textarea", "Simpler")
        page.press("Start")
        self.assertEqual(self.sent(page, github, 2)["about"], "7")


EVIL = ['<img src=x onerror="window.hacked=1">', "</script><script>window.hacked=1</script>", "javascript:window.hacked=1", '"><svg onload=window.hacked=1>', "{{7*7}}${7*7}", "https://evil.example/x"]


class Safety(Case):
    def poison(self, value, text, key=""):
        if isinstance(value, dict):
            return {k: self.poison(v, text, k) for k, v in value.items()}
        if isinstance(value, list):
            return [self.poison(v, text) for v in value]
        # The kind and the status steer the page; the rest is free text.
        return text if isinstance(value, str) and key not in ("kind", "status", "type") else value

    def test_hostile_text_in_every_field_stays_text(self):
        full = state()
        full["constellations"][0]["running"] = {"agent": "a", "since": "a", "does": "a", "url": "a", "restless_until": "a", "stops": "a"}
        numbers = {"kind": "chart", "alt": "a", "chart": {"type": "line", "unit": "a", "x": ["a", "a"], "series": [{"name": "a", "values": [1, 2], "main": True}]}}
        full["report"] = report(item(media=numbers, say=[{"who": "agent", "text": "a", "when": "a"}]), item("r2", media={**numbers, "chart": {**numbers["chart"], "type": "bar"}}), item("r3", media={"kind": "image", "alt": "a", "file": "a"}))
        full["asks"] = [{**full["asks"][0], "kind": k, "options": [{"text": "a", "effect": "a"}], "media": numbers, "head": "a"} for k in ("yes-no", "choice", "text", "merge")]
        full["tasks"] = full["merged"] = [{"number": 1, "title": "a", "state": "a", "when": "a", "url": "a"}]
        full["runs"] = [{"constellation": "a", "started": "a", "ended": "a", "outcome": "a", "line": "a", "cost_usd": 1, "sessions": [{"agent": "a", "line": "a", "cost_usd": 1}]}]
        full["talks"] = [{"id": "a", "about": "a", "wish": "a", "status": s, "count": 1, "why": "a", "ask": {"kind": "choice", "title": "a", "options": [{"text": "a", "effect": "a"}], "best": 0}, "draft": {"short": "a", "plain": "a", "done_when": ["a"], "due": "a", "tasks": 1}} for s in ("asking", "draft", "failed", "thinking")]
        full["results"] = [{"id": "a", "ok": True, "text": "a", "when": "a", "do": "a", "by": "a"}, {"id": "b", "ok": False, "text": "a", "when": "a", "do": "constructor", "by": "a"}]
        full["jobs"] = [job(name="a", note="a", place="a", why="a", state=s, say=[{"who": "agent", "text": "a", "when": "a"}]) for s in ("running", "failed", "a")]
        full["places"] = [spot(name="a", about="a", away="a")]
        for text in EVIL:
            page, github = self.signed(GitHub(me__app={**self.poison(full, text), "v": 1}))
            for tab in ("now", "stars", "report", "work", "work/7", "work/jobs"):
                self.tab(page, tab)
                page.js("document.querySelectorAll('details').forEach(d => d.open = true); document.querySelectorAll('.map g[role], .dots button').forEach(e => e.dispatchEvent(new MouseEvent('click', {bubbles: true})))")
                page.js("new Promise(done => setTimeout(done, 1000))")
                self.assertIn(text[:12], page.js("document.body.textContent + [...document.querySelectorAll('[aria-label]')].map(e => e.getAttribute('aria-label')).join()"))
                self.assertEqual(page.js("document.querySelectorAll('#page img, #page script, #page iframe, #page [onerror], #page [onload]').length"), 0)
                self.assertEqual(page.js("[...document.links].map(a => a.href).filter(u => !u.startsWith('https://github.com/') && !u.startsWith(location.origin))"), [])
            self.assertIsNone(page.js("window.hacked ?? null"))
            self.assertEqual(page.errors, [])

    def test_the_policy_blocks_all_other_ways_out(self):
        page = self.open()
        self.assertEqual(page.js("fetch('https://example.com/').then(() => 'out', () => 'blocked')"), "blocked")
        self.assertEqual(page.asked, [])
        self.assertEqual(page.js("new Promise(done => { const i = new Image(); i.onload = () => done('out'); i.onerror = () => done('blocked'); i.src = 'https://example.com/a.png'; })"), "blocked")
        self.assertEqual(page.asked, [])
        self.assertEqual(page.js("new Promise(done => { const v = document.createElement('video'); document.addEventListener('securitypolicyviolation', e => done(e.effectiveDirective)); v.src = 'https://example.com/a.mp4'; v.load(); setTimeout(() => done('out'), 9000); })"), "media-src")
        self.assertEqual(page.asked, [])
        policy = page.js("document.querySelector('meta[http-equiv]').content")
        self.assertEqual([d.split()[0] for d in policy.split(";") if "blob:" in d], ["img-src", "media-src"])
        self.assertNotRegex(policy, r"unsafe|\*|data:")
        self.assertEqual(page.js("try { document.body.innerHTML = '<b>x</b>'; 'made' } catch (e) { e.name }"), "TypeError")
        self.assertIsNone(page.js("{const s = document.createElement('script'); try { s.textContent = 'window.hacked = 1' } catch {} document.head.append(s)} window.hacked ?? null"))

    def test_the_files_name_no_vendor_and_no_other_host(self):
        for file in [*WEB.glob("js/*.js"), *WEB.glob("*.*")]:
            text = file.read_text()
            self.assertNotRegex(text, r"(?i)claude|anthropic|opus|sonnet|haiku", file.name)
            hosts = set(re.findall(r"https?://([\w.-]+)", text)) - {"github.com", "api.github.com", "www.w3.org"}
            self.assertEqual(hosts, set(), file.name)
            self.assertNotRegex(text, r"innerHTML|insertAdjacentHTML|document\.write|\beval\(|new Function", file.name)


# For each piece of text: its contrast against the colours behind it (the lighter end of a gradient too).
CONTRAST = r"""(() => {
const rgb = c => { const m = c.match(/[\d.]+/g).map(Number); return m.length < 4 ? [...m, 1] : m; };
const over = (a, b) => a.slice(0, 3).map((x, i) => x * a[3] + b[i] * (1 - a[3]));
const light = c => { const [r, g, b] = c.map(x => (x /= 255) <= .04045 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b; };
const ratio = (a, b) => { const [x, y] = [light(a), light(b)].sort((p, q) => q - p); return (x + .05) / (y + .05); };
const bad = [];
for (const e of document.querySelectorAll('#page *')) {
  const own = [...e.childNodes].some(n => n.nodeType === 3 && n.data.trim()) || e.placeholder || e.value;
  if (!own || !e.getClientRects().length || e.closest('option')) continue;
  const s = getComputedStyle(e), ink = rgb(e.namespaceURI.endsWith('svg') ? s.fill : s.color);
  let behind = [[255, 255, 255]];
  for (let p = e; p; p = p.parentElement) {
    const q = getComputedStyle(p), stops = q.backgroundImage.match(/rgba?\([^)]*\)/g);
    if (stops) { behind = stops.map(c => rgb(c).slice(0, 3)); break; }
    const c = rgb(q.backgroundColor); if (c[3] === 1) { behind = [c.slice(0, 3)]; break; }
  }
  const worst = Math.min(...behind.map(b => ratio(over(ink, b), b)));
  if (worst < 4.5) bad.push(`${(e.textContent || e.placeholder).slice(0, 40)}: ${worst.toFixed(2)}`);
}
return bad; })()"""
NAMELESS = """[...document.querySelectorAll('button, a, input, select, textarea, [role=button], [role=link], [role=switch], summary')].filter(e => e.getClientRects().length
  && !(e.getAttribute('aria-label') || e.closest('label')?.textContent || (e.matches('input, select, textarea') ? '' : e.textContent)).trim()).map(e => e.outerHTML.slice(0, 90))"""


# Each control that is in view gets the click at its middle, itself or through a part of it. The bar at the bottom may cover some while the page scrolls.
COVERED = """[...document.querySelectorAll('a, button, input, select, textarea, summary')].filter(e => {
  const r = e.getClientRects()[0], x = r && r.left + r.width / 2, y = r && r.top + r.height / 2;
  if (!r || !r.width || !e.checkVisibility() || y < 0 || y >= innerHeight - 1 || x < 0 || x >= innerWidth || e.disabled) return false;
  const hit = document.elementFromPoint(x, y);
  return !hit || !e.contains(hit) && !hit.closest('nav, #toast, .save');
}).map(e => e.outerHTML.slice(0, 90))"""


class Looks(Case):
    """Each screen at three widths: no sideways scroll, names, contrast."""

    SCREENS = {
        "sign": ("/", None, ""), "now": ("/?demo#now", None, ""), "stars": ("/?demo#stars", None, ""), "work": ("/?demo#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"),
        "agent": ("/?demo#stars", None, "document.querySelectorAll('.map g[role]')[1].dispatchEvent(new MouseEvent('click', {bubbles: true}))"),
        "line": ("/?demo#stars", None, "document.querySelector('.map g[aria-label^=Line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))"), "change-lines": ("/?demo#stars/edit", "Change Dream-Team", ""),
        "restless": ("/?demo=quiet#stars", "Dream-Team restless", ""), "edit": ("/?demo#stars", "Edit", ""), "several-edit": ("/?demo=several#stars/edit", None, ""), "long-edit": ("/?demo=long#stars/edit", None, ""), "change": ("/?demo#stars/edit", "Change Code-Gardeners", ""), "remove": ("/?demo#stars/edit", "Remove Code-Gardeners", ""), "make": ("/?demo#stars/new", None, "setTimeout(() => [...document.querySelectorAll('.make .pick button')].slice(0, 3).forEach(b => b.click()))"), "milestone": ("/?demo#work/2", None, ""), "order": ("/?demo#work", "Change order", ""), "wish": ("/?demo#work/new", None, ""),
        "yes": ("/?demo#now", "Question 2 of 4", ""), "choice": ("/?demo#now", "Question 3 of 4", ""), "text": ("/?demo#now", "Question 4 of 4", ""), "chosen": ("/?demo#now", "Question 2 of 4", "setTimeout(() => [...document.querySelectorAll('.pick button')][0].click())"), "merging": ("/?demo#now", "OK", ""), "held": ("/?demo#now", "Pause", ""),
        "report-closed": ("/?demo#report", None, ""), "report": ("/?demo#report", None, "document.querySelectorAll('.report details').forEach(d => d.open = true)"), "report-lost": ("/?demo=lost#report", None, "document.querySelectorAll('.report details').forEach(d => d.open = true)"),
        "report-ask": ("/?demo#report", None, "document.querySelectorAll('.report details').forEach(d => d.open = true); document.querySelectorAll('.res')[1].querySelector('button').click()"), "empty-report": ("/?demo=new#report", None, ""), "long-report": ("/?demo=long#report", None, "document.querySelectorAll('.report details').forEach(d => d.open = true)"),
        "quiet": ("/?demo=quiet#now", None, ""), "empty-stars": ("/?demo=new#stars", None, ""), "empty-work": ("/?demo=new#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"),
        "several": ("/?demo=several#stars", None, ""), "several-work": ("/?demo=several#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"),
        "jobs": ("/?demo#work/jobs", None, "document.querySelectorAll('details').forEach(d => d.open = true)"), "jobs-trouble": ("/?demo=trouble#work/jobs", None, "document.querySelectorAll('details').forEach(d => d.open = true)"),
        "jobs-long": ("/?demo=long#work/jobs", None, "document.querySelectorAll('details').forEach(d => d.open = true)"), "jobs-stop": ("/?demo#work/jobs", "Stop Learn the wind from ten years of tides", ""), "jobs-several": ("/?demo=several#work/jobs", None, ""),
        "paused": ("/?demo=paused#now", None, ""), "old": ("/?demo=old#now", None, ""), "two": ("/?demo=two#work", None, ""),
        "long-now": ("/?demo=long#now", "Question 3 of 4", ""), "long-stars": ("/?demo=long#stars", None, ""), "long-work": ("/?demo=long#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"), "long-milestone": ("/?demo=long#work/2", None, ""),
    }

    def inspect(self, page, name, width):
        wide = page.js("[document.documentElement.scrollWidth, document.documentElement.clientWidth]")
        self.assertLessEqual(wide[0], wide[1], f"{name} scrolls sideways at {width}")
        out = page.js("[...document.querySelectorAll('main *, header *, nav *, footer *')].filter(e => !e.closest('svg') && !e.matches('.beam[aria-hidden]') && e.getClientRects().length && (e.getBoundingClientRect().right > innerWidth + 1 || e.getBoundingClientRect().left < -1)).map(e => e.outerHTML.slice(0, 80))")
        self.assertEqual(out, [], f"{name} at {width}")
        self.assertEqual(page.js(NAMELESS), [], name)
        self.assertEqual(page.js(COVERED), [], f"{name} at {width}: something lies over it and takes the clicks")
        self.assertEqual(page.js(CONTRAST), [], name)
        self.assertEqual(page.js("document.querySelectorAll('h1').length"), 1, name)

    def test_each_screen(self):
        for width, dark in ((360, False), (400, True), (800, False)):  # the page has one look, by day and by night
            for name, (path, button, code) in self.SCREENS.items():
                # On a high screen, all pictures of a report are in view.
                page = browser.Page(self.chrome, self.address + path, None, width=width, dark=dark, speed=1, height=4000 if "report" in name else 900)
                page.wait("!!document.querySelector(location.search ? 'nav' : '.sign')")
                if button:
                    page.press(button)
                if code:
                    page.js(code)
                page.js("document.fonts.ready.then(() => new Promise(done => setTimeout(done, 60)))")
                if "report" in name and name != "report-closed":
                    page.wait("document.querySelectorAll('[data-file]').length === document.querySelectorAll('.med[data-state]').length")
                self.inspect(page, name, width)
                if SHOTS:
                    page.shot(SHOTS / f"{name}-{width}-{'night' if dark else 'day'}.png", whole=True)
                self.assertEqual(page.errors, [], name)
                page.close()

    def test_the_interview_and_the_troubles(self):
        for width in (360, 800):
            page = self.open("/?demo#work/new", width=width, speed=4)
            page.wait("!!document.querySelector('textarea')")
            page.type("textarea", "See the tide on my watch")
            page.press("Start")
            for name, words, button in (("thinks", "The planner thinks.", None), ("asks", "Who uses it first?", "My friends"), ("writes", "How do you see that it works?", None), ("answers", "Must it work", "Yes"), ("draft", "Create this milestone?", "Create")):
                page.says(words)
                self.inspect(page, name, width)
                if SHOTS:
                    page.shot(SHOTS / f"talk-{name}-{width}.png")
                if name == "writes":
                    page.type("textarea", "The watch shows it")
                    page.press("Send")
                elif button:
                    page.press(button)
                    if name != "draft":
                        page.press("Confirm")
            page.says("See the tide on my watch")
            for kind, words in (("silent", "The computer did not answer."), ("failing", "The branch has moved.")):
                page = self.open(f"/?demo={kind}", width=width)
                page.press("Question 2 of 4")
                page.press("Yes")
                page.press("Confirm")
                page.says_after(3.1, words) if kind == "silent" else page.says(words)
                self.inspect(page, kind, width)
                if SHOTS:
                    page.shot(SHOTS / f"{kind}-{width}.png")

    def test_reduced_motion_stops_the_pulse(self):
        moving = "document.getAnimations().length"
        page = self.open("/?demo#stars")
        page.wait(f"{moving} > 0")
        page = self.open("/?demo#stars", still=True)
        page.wait("!!document.querySelector('.pulse')")
        self.assertEqual(page.js(moving), 0)

    def test_the_keyboard_reaches_all_of_it(self):
        page = self.open("/?demo#now", speed=1)
        page.wait("!!document.querySelector('.one')")
        seen = []
        for _ in range(16):
            page.key("Tab", 9)
            seen.append(page.js("(document.activeElement.getAttribute('aria-label') || (document.activeElement.querySelector('strong') ?? document.activeElement).textContent).trim()"))
            self.assertTrue(page.js("(s => s.outlineStyle !== 'none' || !!document.activeElement.closest('g'))(getComputedStyle(document.activeElement))"), seen[-1])
        for name in ("Pause", "Dream-Team, at work", "Now", "Work", "OK", "Not now", "Question 1 of 4"):
            self.assertIn(name, seen)
        page.press("Question 2 of 4")
        page.says("May the app")
        for words in ("Yes", "Confirm"):
            page.js(f"[...document.querySelectorAll('.one button')].find(b => (b.querySelector('strong') ?? b).textContent === '{words}').focus()")
            page.key("Enter", 13, text="\r")
        page.wait("document.activeElement.tagName === 'H2' && document.activeElement.textContent.startsWith('Trust the')")

    def test_the_files_work_from_a_sub_path_and_as_an_app(self):
        page = self.open("/sub/path/?demo")
        page.says("Your call on 4 things")
        self.assertTrue(page.js("document.fonts.ready.then(() => document.fonts.check('16px \"Red Hat Text\"') && [...document.fonts].some(f => f.status === 'loaded'))"))
        manifest = json.loads((WEB / "manifest.webmanifest").read_text())
        self.assertFalse(manifest["start_url"].startswith("/"))
        for icon in manifest["icons"]:
            size = (WEB / icon["src"]).read_bytes()[16:20]
            self.assertEqual(f"{int.from_bytes(size)}x{int.from_bytes(size)}", icon["sizes"])
        self.assertEqual(page.call("Page.getAppManifest")["errors"], [])


if __name__ == "__main__":
    if "--shots" in sys.argv:
        at = sys.argv.index("--shots")
        SHOTS = pathlib.Path(sys.argv.pop(at + 1))
        sys.argv.pop(at)
        SHOTS.mkdir(parents=True, exist_ok=True)
    if not browser.CHROME:
        sys.exit("test_page.py needs Chrome or Chromium. Set CHROME to its path.")
    unittest.main()
