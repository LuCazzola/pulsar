"""Tests the control page (web/) in a headless Chrome, against a GitHub that lives in this file.
Run: python3 tests/test_page.py [name ...]     (it needs Chrome or Chromium: CHROME=<path> names one)
     python3 tests/test_page.py --shots <folder>   also writes a picture of each screen"""
import base64
import datetime
import hashlib
import json
import pathlib
import re
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import browser  # noqa: E402

WEB = pathlib.Path(__file__).resolve().parents[1] / "web"
TOKEN = "github_pat_" + "x1" * 20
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
        "v": 1, "written": stamp(), "repo": "me/app", "runner": "0.2.0", "paused": False,
        "available": {"agents": [{"id": "h1", "name": "Harness One", "ready": True, "why_not": "", "models": [{"id": "m1", "name": "Model One"}, {"id": "m2", "name": "Model Two"}], "efforts": ["high", "low"]},
                                 {"id": "h2", "name": "Harness Two", "ready": False, "why_not": "Not installed.", "models": [], "efforts": []}],
                      "accounts": [{"id": "a1", "name": "personal"}]},
        "asks": [{"id": "issue-12", "kind": "yes-no", "title": "May we?", "context": ["We tried it.", "It waits for you."], "media": None,
                  "options": [{"text": "Yes", "effect": "It goes on."}, {"text": "No", "effect": "It stops."}], "best": 0, "url": "https://github.com/me/app/issues/12", "asked": stamp(9), "head": ""}],
        "constellations": [{"id": "nightly", "does": "Builds.", "on": True, "by_hand": False, "schedule": "*-*-* 22:30:00", "timezone": "", "next": "", "rounds": 3,
                            "loop": ["builder", "reviewer"], "agents": [agent, {**agent, "id": "reviewer", "methods": ["lion"]}], "running": None}],
        "milestones": [{"number": 7, "short": "Fast", "title": "", "plain": "It is fast.", "done_when": ["It is."], "done": 1, "total": 2, "due": "2027-02-21", "url": "https://github.com/me/app/milestone/7"}],
        "tasks": [], "merged": [], "runs": [], "talks": [], "report": [], "results": [], **more}


def item(name="r1", **more):
    return {"id": name, "title": f"Title {name}", "text": "It works.", "state": "merged", "number": 5, "url": "https://github.com/me/app/pull/5", "media": None, "say": [], **more}


def report(*items):
    return [{"constellation": "nightly", "line": "One change merged.", "items": list(items)}]


class GitHub:
    """The part of api.github.com that the page may use. Anything else is noted in `wrong`."""

    def __init__(self, **files):
        self.states = {k.replace("__", "/"): v for k, v in files.items()} or {"me/app": state()}
        self.requests, self.wrong, self.token, self.files, self.fetched = [], [], TOKEN, dict(FILES), []
        self.reads = self.unchanged = self.conflicts = self.edition = 0
        self.down = self.no_repo = self.empty = self.read_only = self.limited = False
        self.obey = None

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
        if heads.get("authorization") != f"Bearer {self.token}":
            return say(401)
        if self.limited:
            return say(403, x_ratelimit_remaining="0", x_ratelimit_reset="0")
        home = "/repos/me/pulsar-state"
        if (method, path) == ("GET", "/user"):
            return say(200, {"login": "me"})
        if self.no_repo:
            return say(404)
        if (method, path) == ("GET", home):
            return say(200, {})
        if (method, path) == ("GET", f"{home}/git/trees/main?recursive=1"):
            return say(409) if self.empty else say(200, {"tree": [{"path": f"{r}/state.json"} for r in self.states] + [{"path": "../../state.json"}, {"path": "README.md"}]})
        if method == "GET" and (m := re.fullmatch(home + r"/contents/(\w+/\w+)/state\.json\?ref=main", path)):
            self.reads += 1
            etag = f'"{m[1]}{self.edition}"'
            if heads.get("if-none-match") == etag:
                self.unchanged += 1
                return 304, {**open_to_all, "ETag": etag}, b""
            return say(200, self.states[m[1]], ETag=etag)
        if method == "GET" and (m := re.fullmatch(home + r"/contents/me/app/media/([0-9a-f]{64}\.\w+)\?ref=main", path)):
            self.fetched.append(m[1])
            return (200, {**open_to_all, "Content-Type": "text/html"}, self.files[m[1]]) if m[1] in self.files else say(404)
        if method == "PUT" and (m := re.fullmatch(home + r"/contents/(\w+/\w+)/requests/([0-9a-f-]{36})\.json", path)):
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
            if self.obey:
                self.obey(body)
            return say(201)
        if method == "GET" and (m := re.fullmatch(home + r"/contents/\w+/\w+/requests/([0-9a-f-]{36})\.json\?ref=main", path)):
            return say(200 if m[1] in [x["id"] for x in self.requests] else 404)
        self.wrong.append((method, path))
        return say(404)


# The requests of the contract: the keys of each, and nothing else.
KEYS = {"pause": "", "resume": "", "answer": "ask value", "set": "constellation agent key value", "run-once": "constellation", "restless": "constellation hours prefer",
        "stop": "constellation", "milestone-due": "number due", "talk-start": "talk about wish", "talk-answer": "talk count value", "talk-create": "talk", "talk-cancel": "talk", "ask-about": "item text at"}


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
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
        page.wait("!!document.querySelector('nav')")
        return page, github

    def sent(self, page, github, count=1):
        """Waits until GitHub holds this many requests, and gives the last one, checked against the contract."""
        for _ in range(300):
            if len(github.requests) >= count:
                break
            page.js("new Promise(done => requestAnimationFrame(done))")
        self.assertEqual(len(github.requests), count)
        body = github.requests[-1]
        self.assertEqual(set(body), {"v", "id", "made", "do", *KEYS[body["do"]].split()})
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
        self.assertEqual(self.run_js("return [0, 1, 4, 12].map(l.headline)"), ["Nothing needs you", "One thing needs you", "Four things need you", "12 things need you"])
        self.assertEqual(self.run_js("const n = Date.parse('2027-01-10T12:00:00Z'); return ['2027-01-10T11:59:30Z', '2027-01-10T11:59:00Z', '2027-01-10T09:00:00Z', '2027-01-07T12:00:00Z', 'x'].map(t => l.ago(t, n))"),
                         ["just now", "1 minute ago", "3 hours ago", "3 days ago", "a long time ago"])
        self.assertEqual(self.run_js("const n = Date.now(), t = m => new Date(n - m * 6e4).toISOString(); return [t(19), t(21), ''].map(x => l.isOld(x, n))"), [False, True, True])
        self.assertEqual(self.run_js("return ['2027-02-21', '2027-13-01', ''].map(l.date)"), ["21 February", "", ""])

    def test_a_broken_state_becomes_an_empty_one_and_another_version_is_refused(self):
        got = self.run_js("return l.read({v: 1, asks: 5, talks: [null, {id: 't', draft: 'x', ask: []}], constellations: [{id: 'a', agents: {}, running: 1}, 7], milestones: 'x', paused: 'yes'})")
        self.assertEqual((got["asks"], got["paused"], len(got["constellations"]), got["constellations"][0]["running"]), ([], False, 1, None))
        for bad in ("null", "[]", "{v: 2}", "'x'"):
            self.assertEqual(self.run_js(f"try {{ l.read({bad}); return 'read' }} catch (e) {{ return e.kind }}"), "version")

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
        code = "const s = l.read({v: 1, results: []}), n = Date.now(), p = at => ({body: {id: 'x', do: 'pause'}, phase: 'sent', at: n - at}); return [179e3, 181e3, 864e5 + 1e3].map(a => l.settle(s, [p(a)], n).left.map(x => x.phase))"
        self.assertEqual(self.run_js(code), [["sent"], ["silent"], []])


class Signing(Case):
    def test_the_token_opens_the_page_and_stays(self):
        page, github = self.signed()
        page.says("May we?")
        self.assertEqual(page.js("localStorage['pulsar.token']"), TOKEN)
        page.go(self.address + "/")
        page.says("May we?")
        self.assertEqual((github.wrong, page.errors), ([], []))
        self.assertTrue(all(url.startswith("https://api.github.com/") for _, url in page.asked), page.asked)

    def test_sign_out_deletes_all(self):
        page, _ = self.signed()
        page.press("Sign out")
        page.says("Paste it here")
        self.assertEqual(page.js("Object.keys(localStorage).length + Object.keys(sessionStorage).length"), 0)
        self.assertNotIn("May we?", page.js("document.documentElement.outerHTML"))

    def test_the_link_asks_for_the_smallest_token(self):
        page = self.open()
        link = page.js("[...document.links].find(a => a.textContent === 'Open GitHub').href")
        self.assertRegex(link, r"^https://github\.com/settings/personal-access-tokens/new\?")
        self.assertEqual(re.findall(r"[?&]([a-z_]+)=(?:read|write|admin)\b", link), ["contents"])

    def test_a_wrong_text_is_not_sent(self):
        github = GitHub()
        page = self.open(github=github)
        for text, words in (("", "Paste the token first."), ("ghp_" + "a" * 36, "can open too much"), ("hello", "not a complete token")):
            page.js("document.querySelector('input[name=token]').value = ''")
            if text:
                page.type("input[name=token]", text)
            page.press("Sign in")
            page.says(words)
        self.assertEqual(page.asked, [])

    def test_an_ended_token_is_deleted(self):
        page, github = self.signed()
        github.token = "another"
        page.says("it has ended")
        self.assertIsNone(page.js("localStorage.getItem('pulsar.token')"))

    def test_an_address_with_other_pages_keeps_nothing(self):
        page, _ = self.signed(path="/sub/path/")
        page.says("May we?")
        page.press("Pause")
        self.assertEqual(page.js("Object.keys(localStorage).length + Object.keys(sessionStorage).length"), 0)
        page.go(self.address + "/sub/path/")
        page.says("Paste it here")
        page.type("input[name=token]", TOKEN)
        page.js("document.querySelector('input[name=keep]').click()")
        page.press("Sign in")
        page.says("May we?")
        page.go(self.address + "/sub/path/")
        page.says("May we?")

    def test_another_page_cannot_plant_a_request(self):
        # Without "keep me signed in", what lies in the browser's storage is not trusted.
        github = GitHub()
        page = self.open("/sub/path/", github)
        page.js("""localStorage['pulsar.waiting'] = JSON.stringify([{repo: 'me/app', label: 'x', phase: 'held', body: {v: 1, id: crypto.randomUUID(), made: '', do: 'answer', ask: 'merge-1', value: 'x'}}])""")
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
        page.says("May we?")
        page.js("new Promise(done => setTimeout(done, 8000))")
        self.assertEqual(github.requests, [])


class Troubles(Case):
    def test_no_repository_yet(self):
        github = GitHub()
        github.no_repo = True
        page = self.open(github=github)
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
        page.says("No pulsar-state yet")
        github.no_repo = False
        page.press("Try again")
        page.says("May we?")

    def test_no_project_yet_then_one_arrives(self):
        github = GitHub()
        github.empty = True
        page = self.open(github=github)
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
        page.says("No project yet")
        github.empty = False
        page.says("May we?")

    def test_no_connection_at_the_start_and_later(self):
        github = GitHub()
        github.down = True
        page = self.open(github=github)
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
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
        page.type("input[name=token]", TOKEN)
        page.press("Sign in")
        page.says("This page is out of step")

    def test_an_old_state_says_so(self):
        page, github = self.signed(GitHub(me__app=state(written=stamp(181))))
        page.says("Last seen 3 hours ago. Your computer may be off.")
        github.change()
        page.wait("!document.body.innerText.includes('Last seen')")

    def test_what_stopped_is_shown_with_its_reason(self):
        page, github = self.signed(GitHub(me__app=state(troubles=[{"text": "nightly did not start: could not fetch", "since": stamp(125)}])))
        page.says("Something does not run")
        page.says("nightly did not start: could not fetch First seen 2 hours ago.")
        self.assertTrue(page.js("!!document.querySelector('.note[role=alert]')"))
        github.change(troubles=[])
        page.wait("!document.body.innerText.includes('Something does not run')")

    def test_a_computer_that_is_off_is_named(self):
        page, _ = self.signed(GitHub(me__app=state(written=stamp(181), computers=[{"id": "x", "name": "desk", "serves": True, "seen": stamp(181)}])))
        page.says("The computer desk may be off.")

    def test_a_page_in_a_frame_shows_nothing(self):
        page = self.open("/frame")
        page.wait("document.querySelector('iframe').contentDocument.body.innerText.includes('Open this page alone')")
        self.assertFalse(page.js("!!document.querySelector('iframe').contentDocument.querySelector('input')"))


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
        page.says("You are done.")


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
        self.assertEqual(self.sent(page, github), {"do": "answer", "ask": "issue-12", "value": "yes"})
        self.assertFalse(page.js("[...document.querySelectorAll('button')].some(b => b.textContent === 'Undo')"))
        page.says("You are done.")
        page.says("on its way to your computer")
        github.result(text="The agents know.", asks=[])
        page.says("The agents know.")
        page.wait("!document.querySelector('#toast').textContent", 20)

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

    def test_a_question_of_an_older_runner_still_shows(self):
        old = {"id": "issue-1", "kind": "choice", "title": "Which?", "why": "It matters.", "options": ["Blue", "Green"], "best": 1, "url": "", "asked": "", "head": ""}
        page, github = self.signed(GitHub(me__app=state(asks=[old])))
        page.says("It matters.")
        self.confirm(page, "Blue")
        self.assertEqual(self.sent(page, github)["value"], "Blue")
        page, github = self.signed(GitHub(me__app=state(asks=[{**old, "kind": "yes-no", "options": []}])))
        self.confirm(page, "No")
        self.assertEqual(self.sent(page, github)["value"], "no")

    def test_a_button_never_says_the_opposite_of_what_it_sends(self):
        page, github = self.signed(self.ask(kind="merge", head=HEAD, options=[{"text": "Not now", "effect": "a"}, {"text": "Yes, merge", "effect": "b"}]))
        self.assertEqual(page.js("[...document.querySelectorAll('.pick strong')].map(e => e.textContent)"), ["Yes, merge", "Not now"])
        page, github = self.signed(self.ask(options=[{"text": "Yes, both pages", "effect": "a"}, {"text": "Of course", "effect": "b"}]))
        self.assertEqual(page.js("[...document.querySelectorAll('.pick strong')].map(e => e.textContent)"), ["Yes, both pages", "No"])
        self.confirm(page, "Yes, both pages")
        self.assertEqual(self.sent(page, github)["value"], "yes")

    def test_a_merge_sends_the_commit_that_was_selected(self):
        merge = {"id": "merge-3", "kind": "merge", "title": "Merge it?", "head": HEAD, "options": []}
        for button, value in (("Yes, merge", HEAD), ("Not now", "no")):
            page, github = self.signed(self.ask(**merge))
            self.assertNotIn("Write instead", page.text())
            self.confirm(page, button)
            self.assertEqual(self.sent(page, github), {"do": "answer", "ask": "merge-3", "value": value})
        page, _ = self.signed(self.ask(**{**merge, "head": ""}))
        page.says("Not now")
        self.assertNotIn("Yes, merge", page.text())

    def test_a_new_commit_clears_the_selection_of_a_merge(self):
        page, github = self.signed(self.ask(id="merge-3", kind="merge", head=HEAD))
        page.press("Yes, merge")
        page.wait("!document.querySelector('.act .go').disabled")
        github.change(asks=[{**github.states["me/app"]["asks"][0], "head": "d" * 40}])
        page.wait("document.querySelector('.act .go').disabled")
        page.press("Confirm")
        page.js("new Promise(done => setTimeout(done, 9000))")
        self.assertEqual(github.requests, [])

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
        page.says("Nothing starts until you resume.")
        page.press("Undo")
        page.wait("!document.body.innerText.includes('Nothing starts')")
        page.js("new Promise(done => setTimeout(done, 15000))")
        self.assertEqual(github.requests, [])

    def test_undo_works_from_the_keyboard(self):
        page, github = self.signed(speed=2)
        page.press("Pause")
        page.says("Undo")
        page.key("z", 90, modifiers=2)
        page.wait("!document.body.innerText.includes('Nothing starts')")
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
        page.says("on its way")
        page.js("window.skip = 185e3")
        page.says("The computer did not answer.")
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

    def test_a_request_that_cannot_go_out_stays_in_sight(self):
        page, github = self.signed()
        github.read_only = True
        self.confirm(page, "Yes")
        page.says("may read but not write")
        github.read_only = False
        page.press("Send again")
        self.sent(page, github)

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
        page.says("You are done.")
        page.says("on its way")


class Reporting(Case):
    """What each process did in the last day, with what it shows."""
    CLIP = {"kind": "video", "alt": "A clip", "file": CLIP}

    def reported(self, *items, **more):
        page, github = self.signed(GitHub(me__app=state(report=report(*items))), **more)
        self.tab(page, "report")
        return page, github

    def test_each_task_has_a_title_and_a_sentence(self):
        page, _ = self.reported(item(), item("r2", state="waits", number=0))
        for words in ("Last 24 hours", "One change merged.", "Title r1", "It works.", "Merged, #5", "Waits for you"):
            page.says(words)
        self.assertEqual(page.js("document.querySelectorAll('.res :is(img, video, svg)').length"), 0)

    def test_a_runner_without_reports(self):
        page, _ = self.signed(GitHub(me__app={k: v for k, v in state().items() if k != "report"}))
        self.tab(page, "report")
        page.says("No report yet.")
        self.assertNotIn("did not run", page.text())

    def test_a_day_without_runs(self):
        page, _ = self.signed()
        self.tab(page, "report")
        page.says("They did not run.")

    def test_a_video_plays_muted_and_in_its_place(self):
        page, _ = self.reported(item(media=self.CLIP))
        page.wait("(v => v.currentTime > 0 && !v.paused)(document.querySelector('video'))")
        self.assertEqual(page.js("(v => [v.muted, v.loop, v.playsInline, v.controls, v.src.slice(0, 5), v.getAttribute('aria-label')])(document.querySelector('video'))"), [True, True, True, True, "blob:", "A clip"])

    def test_a_video_does_not_start_with_reduced_motion(self):
        page, _ = self.reported(item(media=self.CLIP), still=True)
        page.wait("document.querySelector('.med').dataset.state === 'here'")
        page.js("new Promise(done => setTimeout(done, 5000))")
        self.assertEqual(page.js("(v => [v.paused, v.currentTime])(document.querySelector('video'))"), [True, 0])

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
        self.tab(page, "report")
        page.wait("[...document.querySelectorAll('.lost')].filter(e => e.getClientRects().length).length === 2")
        page.says("This one did not load.")
        self.assertEqual(page.js("document.querySelector('figure img').alt"), "Before: A screen")

    def test_a_file_that_is_too_large_is_not_shown(self):
        page, github = self.signed(GitHub(me__app=state(report=report(item(media={"kind": "image", "alt": "A", "file": IMAGE})))))
        github.files[IMAGE] = FILES[IMAGE] + b"\0" * (9 << 20)
        self.tab(page, "report")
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
        page.wait("document.querySelector('video').currentTime > 0")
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


class Steering(Case):
    def running(self, **more):
        return {**state()["constellations"][0], "running": {"agent": "builder", "since": stamp(3), "does": "Writes the parser.", "url": "https://github.com/me/app/issues/4", "restless_until": None, "stopping": False, **more}}

    def test_pause_and_resume(self):
        page, github = self.signed()
        page.press("Pause")
        page.says("Nothing starts until you resume.")
        self.assertEqual(self.sent(page, github), {"do": "pause"})
        github.result(paused=True)
        page.press("Resume")
        self.assertEqual(self.sent(page, github, 2), {"do": "resume"})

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
        page.press("Set time")
        page.pick(".pan input[type=time]", "07:15")
        check(None, "schedule", "*-*-* 07:15:00")
        page.pick(".pan select", "Mon..Fri")
        check(None, "schedule", "Mon..Fri *-*-* 07:15:00")
        page.press("Set time")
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
        page.press("Restless")
        page.press("24 hours")
        page.pick(".pan select", "7")
        page.press("Start restless run")
        self.assertEqual(self.sent(page, github, 2), {"do": "restless", "constellation": "nightly", "hours": 24, "prefer": 7})
        github.result(constellations=[self.running(restless_until="2027-03-01T10:00:00Z")])
        page.says("Restless until 1 March")
        page.press("Stop after this session")
        page.says("Stops after this session")
        self.assertEqual(self.sent(page, github, 3), {"do": "stop", "constellation": "nightly"})

    def test_the_star_at_work_says_what_it_does(self):
        page, _ = self.signed(GitHub(me__app=state(constellations=[self.running()])))
        self.tab(page, "stars")
        page.says("Builder writes the parser. #4")
        self.assertEqual(page.js("document.querySelectorAll('.map .pulse').length"), 1)

    def test_a_switch_says_its_state_without_colour_too(self):
        page, _ = self.signed()
        self.tab(page, "stars")
        look = "(b => [b.getAttribute('aria-checked'), getComputedStyle(b).backgroundColor, getComputedStyle(b, '::before').left])(document.querySelector('.sw'))"
        page.wait(f"{look}[2] === '28px'")
        self.assertEqual(page.js(look)[:2], ["true", "rgb(255, 184, 77)"])
        page.press("Nightly timer")
        page.wait(f"{look}[2] === '4px'")
        self.assertEqual(page.js(look)[0], "false")
        self.assertNotEqual(page.js(look)[1], "rgb(255, 184, 77)")

    def test_a_star_of_the_sky_leads_to_its_constellation(self):
        page, _ = self.signed()
        page.js("document.querySelector('#trace g').focus()")
        page.key("Enter", 13)
        page.wait("location.hash === '#stars' && document.activeElement.textContent === 'Nightly'")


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
        github.change(talks=[self.talk(**talk, ask={"kind": "choice", "title": "For whom?", "why": "It matters.", "options": ["Me", "All"], "best": 0})])
        page.says("For whom?")
        page.press("Me")
        self.assertEqual(len(github.requests), 1)
        page.press("Confirm")
        page.says("The planner thinks.")
        self.assertEqual(self.sent(page, github, 2), {"do": "talk-answer", **which, "count": 1, "value": "Me"})
        github.change(talks=[self.talk(**talk, count=2, ask={"kind": "text", "title": "How do you see it?", "why": "", "options": ["A list shows"], "best": 0})])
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
        page.says("One thing needs you")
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

    def test_a_milestone_opens_changes_and_moves(self):
        page, github = self.signed()
        self.tab(page, "work")
        page.js("document.querySelector('.mrow').click()")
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
        full["constellations"][0]["running"] = {"agent": "a", "since": "a", "does": "a", "url": "a", "restless_until": "a", "stopping": False}
        numbers = {"kind": "chart", "alt": "a", "chart": {"type": "line", "unit": "a", "x": ["a", "a"], "series": [{"name": "a", "values": [1, 2], "main": True}]}}
        full["report"] = report(item(media=numbers, say=[{"who": "agent", "text": "a", "when": "a"}]), item("r2", media={**numbers, "chart": {**numbers["chart"], "type": "bar"}}), item("r3", media={"kind": "image", "alt": "a", "file": "a"}))
        full["asks"] = [{**full["asks"][0], "kind": k, "options": [{"text": "a", "effect": "a"}], "media": numbers, "head": "a"} for k in ("yes-no", "choice", "text", "merge")]
        full["tasks"] = full["merged"] = [{"number": 1, "title": "a", "state": "a", "when": "a", "url": "a"}]
        full["runs"] = [{"constellation": "a", "started": "a", "ended": "a", "outcome": "a", "line": "a", "cost_usd": 1, "sessions": [{"agent": "a", "line": "a", "cost_usd": 1}]}]
        full["talks"] = [{"id": "a", "about": "a", "wish": "a", "status": s, "count": 1, "why": "a", "ask": {"kind": "choice", "title": "a", "options": ["a"], "best": 0}, "draft": {"short": "a", "plain": "a", "done_when": ["a"], "due": "a", "tasks": 1}} for s in ("asking", "draft", "failed", "thinking")]
        full["results"] = [{"id": "a", "ok": True, "text": "a"}]
        for text in EVIL:
            page, github = self.signed(GitHub(me__app={**self.poison(full, text), "v": 1}))
            for tab in ("now", "stars", "report", "work", "work/7"):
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


class Looks(Case):
    """Each screen at three widths, by day and by night: no sideways scroll, names, contrast."""

    SCREENS = {
        "sign": ("/", None, ""), "now": ("/?demo#now", None, ""), "stars": ("/?demo#stars", None, ""), "work": ("/?demo#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"),
        "agent": ("/?demo#stars", None, "document.querySelectorAll('.map g[role]')[1].dispatchEvent(new MouseEvent('click', {bubbles: true}))"),
        "restless": ("/?demo=quiet#stars", "Restless", ""), "time": ("/?demo#stars", "Set time", ""), "milestone": ("/?demo#work/2", None, ""), "wish": ("/?demo#work/new", None, ""),
        "yes": ("/?demo#now", "Question 2 of 4", ""), "choice": ("/?demo#now", "Question 3 of 4", ""), "text": ("/?demo#now", "Question 4 of 4", ""), "chosen": ("/?demo#now", "Yes, merge", ""), "held": ("/?demo#now", "Pause", ""), "plain": ("/?demo=plain#now", None, ""),
        "report": ("/?demo#report", None, ""), "report-lost": ("/?demo=lost#report", None, ""), "report-ask": ("/?demo#report", "Ask about it: The harbour view moves with the water", ""), "empty-report": ("/?demo=new#report", None, ""), "long-report": ("/?demo=long#report", None, ""),
        "quiet": ("/?demo=quiet#now", None, ""), "empty-stars": ("/?demo=new#stars", None, ""), "empty-work": ("/?demo=new#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"),
        "paused": ("/?demo=paused#now", None, ""), "old": ("/?demo=old#now", None, ""), "two": ("/?demo=two#work", None, ""),
        "long-now": ("/?demo=long#now", "Question 3 of 4", ""), "long-stars": ("/?demo=long#stars", None, ""), "long-work": ("/?demo=long#work", None, "document.querySelectorAll('details').forEach(d => d.open = true)"), "long-milestone": ("/?demo=long#work/2", None, ""),
    }

    def inspect(self, page, name, width):
        wide = page.js("[document.documentElement.scrollWidth, document.documentElement.clientWidth]")
        self.assertLessEqual(wide[0], wide[1], f"{name} scrolls sideways at {width}")
        out = page.js("[...document.querySelectorAll('main *, header *, nav *')].filter(e => !e.closest('svg') && e.getClientRects().length && (e.getBoundingClientRect().right > innerWidth + 1 || e.getBoundingClientRect().left < -1)).map(e => e.outerHTML.slice(0, 80))")
        self.assertEqual(out, [], f"{name} at {width}")
        self.assertEqual(page.js(NAMELESS), [], name)
        self.assertEqual(page.js(CONTRAST), [], name)
        self.assertEqual(page.js("document.querySelectorAll('h1').length"), 1, name)

    def test_each_screen(self):
        for width in (360, 400, 800):
            for dark in (False, True):
                for name, (path, button, code) in self.SCREENS.items():
                    # On a high screen, all pictures of a report are in view.
                    page = browser.Page(self.chrome, self.address + path, None, width=width, dark=dark, speed=1, height=4000 if "report" in name else 900)
                    page.wait("!!document.querySelector(location.search ? 'nav' : 'form')")
                    if button:
                        page.press(button)
                    if code:
                        page.js(code)
                    page.js("document.fonts.ready.then(() => new Promise(done => setTimeout(done, 60)))")
                    if "report" in name:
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
                page.press("Yes, merge")
                page.press("Confirm")
                page.says("on its way")
                page.js("window.skip = 185e3" if kind == "silent" else "0")
                page.says(words)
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
        for _ in range(17):
            page.key("Tab", 9)
            seen.append(page.js("(document.activeElement.getAttribute('aria-label') || (document.activeElement.querySelector('strong') ?? document.activeElement).textContent).trim()"))
            self.assertTrue(page.js("(s => s.outlineStyle !== 'none' || !!document.activeElement.closest('g'))(getComputedStyle(document.activeElement))"), seen[-1])
        for name in ("Pause", "Nightly-dev, at work", "Now", "Work", "Yes, merge", "Not now", "Read all of it", "Question 1 of 4"):
            self.assertIn(name, seen)
        for words in ("Yes, merge", "Confirm"):
            page.js(f"[...document.querySelectorAll('.one button')].find(b => (b.querySelector('strong') ?? b).textContent === '{words}').focus()")
            page.key("Enter", 13, text="\r")
        page.wait("document.activeElement.tagName === 'H2' && document.activeElement.textContent.startsWith('May the app')")

    def test_the_files_work_from_a_sub_path_and_as_an_app(self):
        page = self.open("/sub/path/?demo")
        page.says("Four things need you")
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
