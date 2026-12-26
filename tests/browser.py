"""A headless Chrome for the suite of the sign-in, spoken to over a pipe. Standard library only."""
import base64
import http.server
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import threading
import time

CHROME = os.environ.get("CHROME") or next(filter(None, map(shutil.which, (
    "google-chrome", "google-chrome-stable", "chromium", "chromium-browser"))), None)


def serve(root):
    """Serves `root` at / and the same files at /sub/path/. /frame is another page, with the page inside it. Returns the address."""
    class Files(http.server.SimpleHTTPRequestHandler):
        extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript",
                          ".webmanifest": "application/manifest+json", ".woff2": "font/woff2"}

        def __init__(self, *args):
            super().__init__(*args, directory=str(root))

        def do_GET(self):
            if self.path != "/frame":
                return super().do_GET()
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b'<h1>Another page</h1><iframe src="/index.html"></iframe>')

        def translate_path(self, path):
            return super().translate_path(path.replace("/sub/path/", "/", 1))

        def log_message(self, *args):
            pass
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Files)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{server.server_address[1]}"


class Browser:
    def __init__(self):
        self.home = tempfile.mkdtemp(prefix="pulsar-page-")
        read_there, self.out = os.pipe()
        self.into, write_there = os.pipe()
        self.process = subprocess.Popen(
            ["bash", "-c", f'exec "$@" 3<&{read_there} 4>&{write_there}', "-", CHROME, "--headless=new", "--remote-debugging-pipe",
             f"--user-data-dir={self.home}", "--no-first-run", "--disable-extensions", "--disable-background-networking", "--lang=en", "about:blank"],
            pass_fds=(read_there, write_there), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(read_there)
        os.close(write_there)
        self.rest, self.count, self.replies, self.pages = b"", 0, {}, {}

    def close(self):
        self.process.terminate()
        self.process.wait(10)
        for _ in range(50):  # a child of Chrome can still write there for a moment
            shutil.rmtree(self.home, ignore_errors=True)
            if not os.path.exists(self.home):
                break
            time.sleep(0.05)

    def post(self, method, session=None, **params):
        self.count += 1
        message = {"id": self.count, "method": method, "params": params, **({"sessionId": session} if session else {})}
        os.write(self.out, json.dumps(message).encode() + b"\0")
        return self.count

    def call(self, method, session=None, **params):
        wanted = self.post(method, session, **params)
        while wanted not in self.replies:
            self.take()
        reply = self.replies.pop(wanted)
        if "error" in reply:
            raise RuntimeError(f"{method}: {reply['error']}")
        return reply["result"]

    def take(self):
        while b"\0" not in self.rest:
            piece = os.read(self.into, 1 << 20)
            if not piece:
                raise RuntimeError("Chrome has ended")
            self.rest += piece
        one, self.rest = self.rest.split(b"\0", 1)
        message = json.loads(one)
        if "id" in message:
            self.replies[message["id"]] = message
        elif message.get("sessionId") in self.pages:
            self.pages[message["sessionId"]].event(message["method"], message["params"])


# Time can jump (`skip`) and timers can run faster (`speed`): no test waits for real minutes. `asking` counts the requests with no answer yet.
CLOCK = """{const now = Date.now.bind(Date), later = setTimeout.bind(window), ask = fetch.bind(window);
window.asking = 0; window.fetch = (...a) => { window.asking++; return ask(...a).finally(() => { window.asking--; }); };
window.skip = 0; window.speed = %s;
Date.now = () => now() + window.skip; window.setTimeout = (f, ms, ...a) => later(f, (ms || 0) / window.speed, ...a);
Object.defineProperty(document, 'hidden', {get: () => !!window.away});}"""


class Page:
    """One tab in a profile of its own. `github` answers what the tab asks from api.github.com."""

    def __init__(self, browser, address, github=None, width=400, height=900, speed=20, dark=False, still=False, beside=None):
        self.browser, self.github, self.errors, self.asked = browser, github, [], []
        self.counts = lambda request: None
        self.beside = beside
        self.profile = beside.profile if beside else browser.call("Target.createBrowserContext")["browserContextId"]  # `beside`: a second tab there
        self.target = browser.call("Target.createTarget", url="about:blank", browserContextId=self.profile)["targetId"]
        self.session = browser.call("Target.attachToTarget", targetId=self.target, flatten=True)["sessionId"]
        browser.pages[self.session] = self
        for domain in ("Page", "Runtime", "Log", "Network"):
            self.call(f"{domain}.enable")
        self.call("Fetch.enable", patterns=[{"urlPattern": "https://*"}])
        self.call("Emulation.setDeviceMetricsOverride", width=width, height=height, deviceScaleFactor=1, mobile=width < 700)
        self.call("Emulation.setEmulatedMedia", features=[
            {"name": "prefers-color-scheme", "value": "dark" if dark else "light"},
            {"name": "prefers-reduced-motion", "value": "reduce" if still else "no-preference"}])
        self.call("Page.addScriptToEvaluateOnNewDocument", source=CLOCK % speed)
        self.go(address)

    def call(self, method, **params):
        return self.browser.call(method, self.session, **params)

    def event(self, method, params):
        if method == "Fetch.requestPaused":
            request = params["request"]
            counts = request["url"] == "https://api.github.com/repos/LuCazzola/pulsar"  # the public stars and forks, for the button
            if not counts:
                self.asked.append((request["method"], request["url"]))
            answer = self.counts(request) if counts else self.github(request) if self.github and request["url"].startswith("https://api.github.com/") else None
            if answer is None:
                self.browser.post("Fetch.failRequest", self.session, requestId=params["requestId"], errorReason="ConnectionFailed")
                return
            status, headers, body = answer
            self.browser.post("Fetch.fulfillRequest", self.session, requestId=params["requestId"], responseCode=status,
                              responseHeaders=[{"name": k, "value": str(v)} for k, v in headers.items()], body=base64.b64encode(body).decode())
        elif method == "Runtime.exceptionThrown":
            self.errors.append(params["exceptionDetails"].get("exception", {}).get("description") or params["exceptionDetails"]["text"])
        elif method == "Log.entryAdded" and params["entry"]["source"] in ("security", "javascript"):
            self.errors.append(params["entry"]["text"])

    def go(self, address):
        self.call("Page.navigate", url=address)
        self.wait("document.readyState === 'complete' && !!document.querySelector('h1')")

    def js(self, code):
        reply = self.call("Runtime.evaluate", expression=code, awaitPromise=True, returnByValue=True)
        if "exceptionDetails" in reply:
            raise RuntimeError(reply["exceptionDetails"].get("exception", {}).get("description") or str(reply["exceptionDetails"]))
        return reply["result"].get("value")

    def wait(self, code, seconds=10):
        end = time.time() + seconds
        while time.time() < end:
            try:
                if self.js(code):
                    return True
            except RuntimeError as error:
                if "context" not in str(error).lower():
                    raise
            time.sleep(0.03)
        raise AssertionError(f"never came: {code}\nThe page says: {self.js('document.body.innerText')[:900]}")

    def text(self):
        return self.js("document.body.innerText")

    def says(self, words, seconds=10):
        return self.wait(f"document.body.innerText.includes({json.dumps(words)})", seconds)

    def says_after(self, minutes, words):
        """The clock moves on until the page says it. More than once, because the page can note its start after the first move."""
        for _ in range(5):
            self.js(f"window.skip += {minutes * 60e3}")
            try:
                return self.says(words, 3)
            except AssertionError:
                pass
        return self.says(words)

    def press(self, words):
        """A click with the mouse on the button or link with this text or name. It fails when something lies over it."""
        self.wait(f"!!({FIND})({json.dumps(words)})")
        self.mouse(f"({FIND})({json.dumps(words)})")

    def mouse(self, element):
        """`element` is code that gives the element. The click goes to the point on the screen, not to the element."""
        x, y, over = self.js(f"({POINT})({element})")
        if over:
            raise AssertionError(f"a click on {element[-60:]} lands on {over}")
        for kind in ("mousePressed", "mouseReleased"):
            self.call("Input.dispatchMouseEvent", type=kind, x=x, y=y, button="left", clickCount=1)

    def type(self, where, words):
        self.wait(f"!!document.querySelector({json.dumps(where)})")
        self.js(f"document.querySelector({json.dumps(where)}).focus()")
        self.call("Input.insertText", text=words)

    def pick(self, where, value):
        self.js(f"{{const e = document.querySelector({json.dumps(where)}); e.value = {json.dumps(value)}; e.dispatchEvent(new Event('change', {{bubbles: true}}))}}")

    def key(self, name, code=0, **more):
        for kind in ("keyDown", "keyUp"):
            self.call("Input.dispatchKeyEvent", type=kind, key=name, windowsVirtualKeyCode=code, **more)

    def shot(self, path, whole=False):
        box = {}
        if whole:
            size = self.call("Page.getLayoutMetrics")["cssContentSize"]
            box = {"captureBeyondViewport": True, "clip": {"x": 0, "y": 0, "width": size["width"], "height": size["height"], "scale": 1}}
        pathlib.Path(path).write_bytes(base64.b64decode(self.call("Page.captureScreenshot", format="png", **box)["data"]))

    def close(self):
        self.browser.pages.pop(self.session, None)
        if self.beside:
            self.browser.call("Target.closeTarget", targetId=self.target)
        else:
            self.browser.call("Target.disposeBrowserContext", browserContextId=self.profile)


# Where a click on the element goes, and what lies over it there, if anything.
POINT = """e => {
  e.scrollIntoView({block: 'center', behavior: 'instant'});
  const r = e.getClientRects()[0], x = r.left + r.width / 2, y = r.top + r.height / 2, hit = document.elementFromPoint(x, y);
  return [x, y, e.disabled || hit && e.contains(hit) ? '' : hit?.outerHTML.slice(0, 120) ?? 'nothing'];
}"""
FIND = """words => [...document.querySelectorAll('button, a, summary, [role=button], [role=link]')]
  .find(e => (e.getAttribute('aria-label') || (e.querySelector('strong') || e).textContent).trim() === words)"""
