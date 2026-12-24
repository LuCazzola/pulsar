#!/usr/bin/env python3
"""Tests how `pulsar page` signs a phone in: which tokens it takes, what it shows, and that it keeps nothing.
Run: python3 tests/test_signin.py"""
import base64
import codecs
import datetime as dt
import hashlib
import hmac
import http.server
import io
import json
import os
import pty
import re
import select
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.parse
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_bridge as T  # noqa: E402
sys.path.insert(0, str(T.ROOT))
from pulsar_core import common, terminal  # noqa: E402
from pulsar_core.bridge import qr, signin, site  # noqa: E402
from pulsar_core.bridge.statebox import BoxError  # noqa: E402

TOKEN, FULL = "github_pat_" + "x1" * 20, "acme/pulsar-state"
VECTOR = "AAECAwQFBgcICQoLDA0OD1W8lKiTomcZTUGMClsmdpbA_QCZzmZimlPVFhbiabtGxlA"
try:
    import zxingcpp  # a real reader, when the computer has one. Nothing here installs it
    import numpy
except ImportError:
    zxingcpp = None


def opened(fragment, code):
    """The text of a seal: the same stream over it again gives it back."""
    raw = base64.urlsafe_b64decode(fragment.removeprefix("s=") + "==")
    keys = hashlib.pbkdf2_hmac("sha256", code.encode(), raw[:16], 1_000_000, 64)
    assert hmac.new(keys[32:], raw[:-16], "sha256").digest()[:16] == raw[-16:]
    data = raw[16:-16]
    return bytes(c ^ hmac.new(keys[:32], (i // 32).to_bytes(4, "big"), "sha256").digest()[i % 32] for i, c in enumerate(data)).decode()


def read_code(grid):
    """The bytes of a QR code: a reader of its own for the tests, without the error correction."""
    size, version = len(grid), (len(grid) - 17) // 4
    bits = [grid[r][8] for r in (0, 1, 2, 3, 4, 5, 7, 8)] + [grid[8][c] for c in (7, 5, 4, 3, 2, 1, 0)]
    form = sum(b << i for i, b in enumerate(bits)) ^ 0x5412
    assert form >> 13 == 1, "level L"
    mask, free = qr.MASKS[form >> 10 & 7], qr.path(qr.frame(version))
    raw = "".join(str(grid[r][c] ^ (mask(r, c) == 0)) for r, c in free)
    words = [int(raw[i:i + 8], 2) for i in range(0, len(raw) - 7, 8)]
    total, count = qr.data_words(version), qr.BLOCKS[version]
    lengths = [total // count + (i >= count - total % count) for i in range(count)]
    blocks, feed = [[] for _ in lengths], iter(words)
    for i in range(max(lengths)):
        for block, length in zip(blocks, lengths):
            if i < length:
                block.append(next(feed))
    text = "".join(f"{w:08b}" for b in blocks for w in b)
    wide = 8 if version < 10 else 16
    assert text[:4] == "0100", "bytes"
    n = int(text[4:4 + wide], 2)
    return bytes(int(text[4 + wide + 8 * i:12 + wide + 8 * i], 2) for i in range(n)), size


def on_screen(text):
    """The grid that a terminal shows: each ▀ is two modules, by its two colours."""
    rows = []
    for line in text.split("\n"):
        cells = re.findall(r"\x1b\[38;5;(\d+);48;5;(\d+)m▀", line)
        if cells:
            rows += [[int(a == "16") for a, _ in cells], [int(b == "16") for _, b in cells]]
    dark = [r for r, row in enumerate(rows) if any(row)]
    left, right = min(row.index(1) for row in rows if any(row)), max(len(row) - row[::-1].index(1) for row in rows if any(row))
    assert min(dark) >= 4 and left >= 4 and len(rows) - max(dark) > 4 and len(rows[0]) - right >= 4, "the quiet zone"
    return [row[left:right] for row in rows[min(dark):max(dark) + 1]]


class Code(unittest.TestCase):
    # From another encoder (python-qrcode 8, level L, mask 5): the modules, row by row, as a hash.
    KNOWN = [(b"HELLO world", 1, "1de5d6ad9e4150e297d14fe25824ab595fa3bb420890395029cfc9f8d823338b"),
             (b"https://example.github.io/#t=github_pat_" + b"a1B2" * 20 + b"&e=2027-03-22", 6, "d4106d3ab944b29c00c5484763e8c5923a0dc41f26485d57554dd9be0cb38178"),
             (b"pulsar-" * 60, 13, "5f9be8fee943414942e3a3b45269ed0639f7aaea2660f00bc3613c4ed316024e")]

    def test_the_same_modules_as_another_encoder(self):
        for data, version, known in self.KNOWN:
            grid = qr.encode(data, 5)
            self.assertEqual(len(grid), 17 + 4 * version)
            self.assertEqual(hashlib.sha256("".join(str(x) for row in grid for x in row).encode()).hexdigest(), known)

    def test_each_version_reads_back(self):
        for version in range(1, qr.MOST + 1):
            most = (qr.data_words(version) * 8 - 4 - (8 if version < 10 else 16)) // 8
            data = bytes((7 * i + version) % 256 for i in range(most))
            grid = qr.encode(data)
            self.assertEqual(read_code(grid), (data, 17 + 4 * version))
            if zxingcpp:
                picture = numpy.kron(numpy.pad(1 - numpy.array(grid), 4, constant_values=1), numpy.ones((4, 4))) * 255
                self.assertEqual(zxingcpp.read_barcodes(picture.astype("uint8"))[0].bytes, data)

    def test_too_long_is_refused(self):
        with self.assertRaises(ValueError):
            qr.encode(b"x" * 859)

    def test_a_real_link_fits_a_common_terminal(self):
        grid = qr.encode(signin.link(site.SHARED, "github_pat_" + "a" * 82, "2027-03-22")[0].encode())
        self.assertLessEqual(len(grid) + 8, 61)
        self.assertLessEqual(len(qr.lines(grid)), 31)
        self.assertEqual(on_screen("\n".join(qr.lines(grid))), grid)


class GitHub(http.server.ThreadingHTTPServer):
    """api.github.com for one token. `allow` holds what it may do besides the state repository's contents."""

    def __init__(self):
        self.login, self.token, self.allow, self.asked, self.moved = "acme", TOKEN, set(), [], ""
        self.limited = ["", {}, 0]  # a path, the headers of the limit, and how often it answers so
        self.ends, self.private, self.write = "2027-03-22 10:00:00 UTC", True, True
        self.repos = [{"full_name": FULL, "private": True, "owner": {"login": "acme"}}, {"full_name": "acme/site", "private": False, "owner": {"login": "acme"}},
                      {"full_name": "team/open", "private": False, "owner": {"login": "team"}}]
        super().__init__(("127.0.0.1", 0), Answer)
        threading.Thread(target=self.serve_forever, daemon=True).start()


class Answer(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def say(self, status, body=None, **heads):
        data = json.dumps(body).encode()
        self.send_response(status)
        for k, v in {"Content-Length": len(data), **{k.replace("_", "-"): v for k, v in heads.items()}}.items():
            self.send_header(k, str(v))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        g, (path, _, _) = self.server, self.path.partition("?")
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"null")
        g.asked.append((self.command, self.path, body, self.headers.get("Authorization")))
        no, home = (403, {"message": "Resource not accessible by personal access token"}), f"/repos/{FULL}"
        if g.moved:
            return self.say(302, {}, Location=g.moved)
        if self.headers.get("Authorization") != f"Bearer {g.token}":
            return self.say(401)
        if path == g.limited[0] and g.limited[2]:
            g.limited[2] -= 1
            return self.say(403, {"message": "You have exceeded a secondary rate limit."}, **{k.replace("-", "_"): v for k, v in g.limited[1].items()})
        if path == "/user":
            return self.say(200, {"login": g.login}, github_authentication_token_expiration=g.ends)
        if path == "/user/repos":
            return self.say(200, g.repos)
        if path == home:
            return self.say(200, {"private": g.private}) if any(r["full_name"] == FULL for r in g.repos) else self.say(404)
        if path == f"{home}/git/ref/heads/main":
            return self.say(200, {})
        if path == f"{home}/git/blobs":
            return self.say(201, {}) if g.write else self.say(*no)
        if path in g.allow:
            return self.say(200 if self.command == "GET" else 422, [])
        return self.say(*no)

    do_POST = do_GET


class Tokens(unittest.TestCase):
    def setUp(self):
        self.github = GitHub()
        self.addCleanup(self.github.server_close)
        self.addCleanup(self.github.shutdown)
        self.opened = []
        for place, name, value in ((common, "GITHUB_API", f"http://127.0.0.1:{self.github.server_address[1]}"), (terminal, "open_here", self.opened.append)):
            self.addCleanup(setattr, place, name, getattr(place, name))
            setattr(place, name, value)

    def refused(self, words, token=TOKEN):
        with self.assertRaises(signin.Wrong) as wrong:
            signin.check(token, FULL)
        self.assertIn(words, str(wrong.exception))
        self.assertNotIn(token or "-", str(wrong.exception))

    def test_the_right_token_and_its_last_day(self):
        self.assertEqual(signin.check(TOKEN, FULL), "2027-03-22")
        self.assertEqual([m for m, p, b, _ in self.github.asked if m == "POST" and "git/refs" in p and b.get("sha") != "0" * 40], [], "no call can change something")
        self.assertEqual([p for _, p, _, _ in self.github.asked if TOKEN in p], [])
        self.github.ends = "never"
        self.assertEqual(signin.check(TOKEN, FULL), (dt.datetime.now(dt.timezone.utc) + dt.timedelta(days=90)).date().isoformat())

    def test_no_token_or_another_kind_is_not_sent(self):
        for token, words in (("", "Nothing came"), ("ghp_" + "a" * 36, "not a fine-grained token"), ("github_pat_x\nHost: evil", "not a fine-grained"), (TOKEN + "é", "not a fine-grained")):
            self.refused(words, token)
        self.assertEqual(self.github.asked, [])

    def test_a_token_that_does_not_work(self):
        self.github.token = "x"
        self.refused("does not know")
        self.github.token, self.github.login = TOKEN, "mallory"
        self.refused("This token is of mallory")
        self.github.login, self.github.write = "acme", False
        self.refused("cannot read and write")
        self.github.write, self.github.private = True, False
        self.refused("is not private")
        self.github.repos = []
        self.refused("does not open acme/pulsar-state")

    def test_another_private_repository_is_too_wide(self):
        self.github.repos += [{"full_name": f"acme/secret{n}", "private": True, "owner": {"login": "acme"}} for n in range(5)]
        self.refused("It also opens acme/secret0, acme/secret1, acme/secret2 and 2 more")

    def test_one_on_a_later_page_counts_too(self):
        many = [{"full_name": f"team/r{n}", "private": False, "owner": {"login": "team"}} for n in range(100)]
        with mock.patch.object(signin, "ask", side_effect=[(200, {}, many), (200, {}, [{"full_name": "team/secret", "private": True}])]):
            self.assertEqual(signin.reached(TOKEN)[-1]["full_name"], "team/secret")

    def test_a_public_repository_that_it_may_change_is_too_wide(self):
        self.github.allow = {"/repos/acme/site/git/refs"}
        self.refused("It can also change acme/site")

    def test_each_public_repository_is_tried(self):
        self.github.repos += [{"full_name": f"acme/open{n}", "private": False, "owner": {"login": "acme"}} for n in range(70)]
        self.github.allow = {"/repos/acme/open69/git/refs"}
        self.refused("It can also change acme/open69")
        self.github.allow = set()
        self.assertEqual(signin.check(TOKEN, FULL), "2027-03-22")
        with mock.patch.object(signin, "PUBLIC_MOST", 70):
            self.refused("71 public repositories, and pulsar tries 70 at most")

    def test_the_limit_of_github_is_no_missing_permission(self):
        self.github.allow = {"/repos/acme/site/git/refs"}
        for heads, waits in (({"Retry-After": "3"}, 3), ({"X-RateLimit-Remaining": "0", "X-RateLimit-Reset": str(int(time.time()) + 50)}, 50), ({}, 60)):
            slept = []
            with mock.patch.object(self.github, "limited", ["/repos/acme/site/git/refs", heads, 1]), mock.patch.object(signin.time, "sleep", slept.append):
                self.refused("It can also change acme/site")
            self.assertEqual(len(slept), 1)
            self.assertAlmostEqual(slept[0], waits, delta=3)
        with mock.patch.object(self.github, "limited", ["/repos/acme/site/git/refs", {"Retry-After": "3600"}, 9]), self.assertRaisesRegex(BoxError, "was not checked"):
            signin.check(TOKEN, FULL)

    def test_each_other_permission_is_too_wide(self):
        paths = {**{n: f"/repos/{FULL}/{p}" for n, p in signin.MORE.items()}, **{n: f"/{p}" for n, p in signin.ACCOUNT.items()},
                 "Commit statuses": f"/repos/{FULL}/statuses/{signin.ZERO}", "Gists": "/gists"}
        for name, path in paths.items():
            self.github.allow = {path}
            self.refused(f"It also has the permission {name}.")

    def test_a_redirect_does_not_take_the_token_along(self):
        other = GitHub()
        self.addCleanup(other.server_close)
        self.addCleanup(other.shutdown)
        self.github.moved = f"http://127.0.0.1:{other.server_address[1]}/user"
        self.refused("GitHub answered 302")
        self.assertEqual(other.asked, [])

    def test_no_connection_says_nothing_of_the_token(self):
        common.GITHUB_API = "http://127.0.0.1:9"
        with self.assertRaises(BoxError) as error:
            signin.check(TOKEN, FULL)
        self.assertNotIn(TOKEN, str(error.exception))

    def test_here_opens_the_page_on_this_computer(self):
        words, out = iter(("here", "")), io.StringIO()
        with mock.patch("builtins.input", lambda _: next(words)), redirect_stdout(out):
            signin.show("https://pulsar.example.org/#s=abc", "ABCD2345")
        self.assertEqual(self.opened, ["https://pulsar.example.org/#s=abc"])
        self.assertIn("https://pulsar.example.org/#s=abc", out.getvalue(), "also when no browser opens")

    def test_the_form_has_all_that_a_link_can_fill(self):
        url = urllib.parse.urlsplit(signin.token_page("acme", "pulsar-state", "x" * 28))
        given = dict(urllib.parse.parse_qsl(url.query))
        self.assertEqual((url.netloc, url.path), ("github.com", "/settings/personal-access-tokens/new"))
        self.assertEqual({k: given[k] for k in given if k not in ("name", "description")}, {"target_name": "acme", "expires_in": "90", "contents": "write"})
        self.assertEqual(given["name"], "pulsar-page-" + "x" * 28)
        self.assertLessEqual(len(given["name"]), 40)

    def test_the_nickname_fits_in_the_tokens_name(self):
        for said, name in (("My Laptop!", "my-laptop"), ("x" * 27 + " yz", "x" * 27), ("../é&a=b", "a-b")):
            with mock.patch("builtins.input", return_value=said):
                self.assertEqual(signin.nickname(), name)
        with mock.patch("builtins.input", return_value=" "):
            self.assertRegex(signin.nickname(), r"^phone-\d\d-\d\d$")

    def test_the_seal_is_as_the_page_reads_it(self):
        # VECTOR comes from `openssl kdf` and `openssl dgst` alone.
        self.assertEqual(signin.seal("a token 2027-03-22", "ABCD2345", bytes(range(16))), VECTOR)

    def test_the_link_holds_the_token_encrypted_and_after_the_hash_only(self):
        link, code = signin.link("https://pulsar.example.org/", TOKEN, "2027-03-22")
        url = urllib.parse.urlsplit(link)
        self.assertEqual((url.path, url.query), ("/", ""))
        self.assertRegex(url.fragment, r"^s=[\w-]+$")
        self.assertRegex(code, r"^[2-9A-HJ-NP-Z]{12}$")
        self.assertEqual(opened(url.fragment, code), f"{TOKEN} 2027-03-22")
        self.assertNotIn(code, link)
        again, other = signin.link("https://pulsar.example.org/", TOKEN, "2027-03-22")
        self.assertNotEqual((link, code), (again, other))
        self.assertNotEqual(link.split("#s=")[1][:21], again.split("#s=")[1][:21], "a new salt")

    def test_wrong_ones_are_asked_for_again_and_nothing_is_shown(self):
        self.github.repos.append({"full_name": "acme/secret", "private": True, "owner": {"login": "acme"}})
        with mock.patch.object(signin, "hidden", side_effect=["ghp_x", TOKEN, ""]), mock.patch("builtins.input", return_value=""), mock.patch.object(signin, "show") as show, redirect_stdout(io.StringIO()) as said:
            self.assertEqual(signin.sign_in(FULL, site.SHARED), "")
        show.assert_not_called()
        self.assertIn("too wide", said.getvalue())
        self.assertNotIn(TOKEN, said.getvalue())

    def test_a_terminal_that_cannot_hide_gets_no_token(self):
        def loud(_):
            import warnings
            warnings.warn("echo", signin.getpass.GetPassWarning)
        with mock.patch.object(signin.getpass, "getpass", loud), self.assertRaises(BoxError):
            signin.hidden("x")


class Terminal(T.Setup):
    """The whole of `pulsar page` in a real terminal, against tests/fake_github.py."""

    def setUp(self):
        super().setUp()
        home = tempfile.TemporaryDirectory()  # the person's own holds too much to search
        self.addCleanup(home.cleanup)
        self.env = {**self.env, "HOME": home.name}

    def talk(self, *steps, lines=50):
        """Runs `pulsar page`, waits for each text and writes the answer. Returns all that the terminal showed."""
        me, other = pty.openpty()
        import fcntl
        import struct
        import termios
        fcntl.ioctl(other, termios.TIOCSWINSZ, struct.pack("HHHH", lines, 100, 0, 0))
        env = {k: v for k, v in self.env.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "CLAUDECODE", "PULSAR_CAN", "COLUMNS", "LINES")}
        run = subprocess.Popen([sys.executable, str(T.RUNNER), "page", "--repo", "demo"], cwd=self.checkout, env=dict(env, TERM="xterm-256color"),
                               stdin=other, stdout=other, stderr=other, start_new_session=True, preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0))
        os.close(other)
        said, at, end, text = "", 0, time.time() + 90, codecs.getincrementaldecoder("utf-8")()
        todo = list(steps)
        while time.time() < end:
            if todo and todo[0][0] in said[at:]:
                at = len(said)
                os.write(me, todo.pop(0)[1].encode() + b"\n")
            if select.select([me], [], [], 0.1)[0]:
                try:
                    piece = text.decode(os.read(me, 65536))
                except OSError:
                    break
                said += piece
            elif run.poll() is not None:
                break
        else:
            run.kill()
            self.fail(f"it waits for {todo[:1]}: {said[-1500:]}")
        run.wait()
        os.close(me)
        self.assertEqual(todo, [], said[-1500:])
        return said.replace("\r\n", "\n"), run.returncode

    def test_from_nothing_to_the_code_and_nothing_stays(self):
        said, code = self.talk(("Create the PRIVATE", "y"), ("The name of this computer", ""), ("A nickname", "My phone"), ("Paste the token", TOKEN), ("No phone? Type here", "link"), ("Send it to nobody", ""))
        self.assertEqual(code, 0, said)
        shown, _, after = said.partition("\x1b[?1049l")
        before, _, screen = shown.partition("\x1b[?1049h")
        self.assertIn("https://github.com/settings/personal-access-tokens/new?", before)
        data, _ = read_code(on_screen(screen.split("Scan it with")[0]))
        code = re.search(r"12 characters there: (?:\x1b\[[\d;]*m)?(\w{4})-(\w{4})-(\w{4})", screen)
        self.assertRegex(data.decode(), r"^https://lucazzola-pulsar\.github\.io/#s=[\w-]+$")
        self.assertRegex(opened(data.decode().split("#")[1], code[1] + code[2] + code[3]), rf"^{TOKEN} \d{{4}}-\d\d-\d\d$")
        self.assertIn(data.decode(), screen, "the link, on request")
        self.assertNotIn(TOKEN, said)
        self.assertNotIn(code[0][-9:], before + after, "only the second screen shows the characters")
        self.assertIn("name=pulsar-page-my-phone&", before)
        self.assertIn("delete pulsar-page-my-phone on GitHub", after)
        for folder in {self.env["HOME"], self.env["PULSAR_HOME"], self.env.get("PULSAR_CONFIG", self.env["HOME"]), str(self.checkout)}:
            for file in (p for p in Path(folder).rglob("*") if p.is_file() and not p.is_symlink()):
                self.assertNotIn(TOKEN.encode(), file.read_bytes(), file)
        ends = json.loads(self.statebox.setup_file().read_text())["sign_in_ends"]
        said, code = self.talk((f"good until {ends}", "n"))
        self.assertEqual(code, 0, said)
        self.assertNotIn("A nickname", said)

    def test_a_small_window_shows_no_half_code(self):
        said, _ = self.talk(("Create the PRIVATE", "y"), ("The name of this computer", ""), ("A nickname", "My phone"), ("Paste the token", TOKEN), ("Then press Enter", "link"), ("Send it to nobody", ""), lines=20)
        self.assertNotIn("▀", said)

    def test_later_is_possible(self):
        said, code = self.talk(("Create the PRIVATE", "y"), ("The name of this computer", ""), ("A nickname", "My phone"), ("Paste the token", ""))
        self.assertEqual(code, 0)
        self.assertIn("Go on at any time with: pulsar page", said)

    def test_without_a_terminal_no_token_is_asked_for(self):
        done = self.page_("--create", T.STATE_REPO)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn(site.SHARED, done.stdout)
        self.assertNotIn("Paste", done.stdout)


# Only the tests above: those of the class it builds on run in their own file.
for name in [n for n in dir(T.Setup) if n.startswith("test_")]:
    setattr(Terminal, name, None)
if __name__ == "__main__":
    unittest.main()
