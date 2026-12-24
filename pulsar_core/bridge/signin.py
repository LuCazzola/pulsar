"""The sign-in of a phone to the control page: a token for the state repository alone, that the person
makes on GitHub, pastes once here, and scans as a QR code. This computer keeps its last day only.

A browser writes each address that it opens into its history. So the QR code holds the token encrypted,
and the terminal shows 12 characters that open it. `web/js/vault.js` (unwrap) is the other side."""
import base64
import datetime as dt
import getpass
import hashlib
import hmac
import json
import re
import secrets
import shutil
import sys
import time
import urllib.request
import warnings

from .. import common, paint, terminal
from . import qr
from .statebox import BoxError

LETTERS = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ"  # 32, without 0 O 1 I: 12 of them are 60 bits
CODE_LENGTH = 12
ROUNDS = 1_000_000  # as in web/js/vault.js
DAYS = 90
TOKENS = "https://github.com/settings/personal-access-tokens"
TOKEN = re.compile(r"github_pat_\w{20,240}", re.A)
TRIES = 5
PUBLIC_MOST = 500  # public repositories that are tried one by one: each costs one call
WAIT_MOST = 120    # seconds that one wait for GitHub's limit may take
ZERO = "0" * 40
# More permissions than Contents, found by a GET that needs exactly that one (GitHub's list of endpoints
# for fine-grained tokens). It answers 200 with the permission, and 403 or 404 without it.
MORE = {"Administration": "actions/permissions", "Actions": "actions/runs", "Secrets": "actions/secrets", "Variables": "actions/variables",
        "Issues or Pull requests": "labels", "Webhooks": "hooks", "Deployments": "deployments", "Codespaces": "codespaces", "Dependabot secrets": "dependabot/secrets"}
ACCOUNT = {"Email addresses": "user/emails", "Git SSH keys": "user/keys", "GPG keys": "user/gpg_keys", "SSH signing keys": "user/ssh_signing_keys",
           "Codespaces user secrets": "user/codespaces/secrets", "Block another user": "user/blocks"}
DONE = (201, 422)  # to a write that cannot succeed: 422 says that only its content was wrong, so the token may write


class Wrong(Exception):
    """This token is not taken, with the reason and what to do."""


def nickname():
    """The person's word for the device, as it goes into the token's name on GitHub: 40 characters at most, each name once."""
    usual = f"phone-{dt.date.today():%m-%d}"
    said = input(paint.text(f"\nA nickname for the device, such as phone or laptop. The token gets it as its name. [{usual}] "))
    return re.sub(r"[^a-z0-9]+", "-", said.lower()).strip("-")[:28].strip("-") or usual


def token_page(login, name, device):
    """GitHub's form with all filled in that a link can fill. The choice of the repository is not in it."""
    return f"{TOKENS}/new?" + urllib.parse.urlencode({
        "name": f"pulsar-page-{device}", "description": f"For pulsar's control page. Choose only the repository {name}.",
        "target_name": login, "expires_in": DAYS, "contents": "write"})


class Stay(urllib.request.HTTPRedirectHandler):
    """No redirect: it would carry the token to another address."""
    def redirect_request(self, *_):
        return None


def held_back(status, headers, said):
    """For how many seconds GitHub wants no call, 0 when this is its real answer. Its limit answers 403, as a
    missing permission does: taken for that, a token that is too wide would pass."""
    text = str((said or {}).get("message", "")) if isinstance(said, dict) else ""
    if status != 429 and not (status == 403 and (headers.get("retry-after") or headers.get("x-ratelimit-remaining") == "0" or "rate limit" in text.lower())):
        return 0
    if (headers.get("retry-after") or "").isdigit():
        return max(1, int(headers["retry-after"]))
    if headers.get("x-ratelimit-remaining") == "0" and (headers.get("x-ratelimit-reset") or "").isdigit():
        return max(1, int(headers["x-ratelimit-reset"]) - int(time.time()))
    return 60


def ask(token, path, data=None):
    """(status, headers, answer) of one call with the person's new token. It waits for GitHub's limit."""
    for _ in range(TRIES):
        status, headers, said = ask_once(token, path, data)
        wait = held_back(status, headers, said)
        if not wait:
            return status, headers, said
        if wait > WAIT_MOST:
            break
        print(f"GitHub asks for a pause of {wait} seconds.", flush=True)
        time.sleep(wait)
    raise BoxError("GitHub takes no more calls for now, so the token was not checked. Try again in an hour")


def ask_once(token, path, data):
    request = urllib.request.Request(f"{common.GITHUB_API}/{path}", method="GET" if data is None else "POST",
                                     data=None if data is None else json.dumps(data).encode(),
                                     headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json",
                                              "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "pulsar"})
    try:
        answer = urllib.request.build_opener(Stay).open(request, timeout=30)
    except urllib.error.HTTPError as error:
        answer = error
    except (urllib.error.URLError, OSError) as error:
        raise BoxError(f"GitHub could not be asked: {getattr(error, 'reason', error)}") from None
    with answer:
        try:
            said = json.loads(answer.read() or b"null")
        except (ValueError, OSError):
            said = None
        return answer.status, answer.headers, said


def last_day(headers):
    """The day on which the token ends, as GitHub says it, or 90 days from now."""
    found = re.match(r"20\d\d-\d\d-\d\d", headers.get("github-authentication-token-expiration") or "")
    return found.group(0) if found else (dt.datetime.now(dt.timezone.utc) + dt.timedelta(days=DAYS)).date().isoformat()


def reached(token):
    """The repositories that GitHub lists for the token."""
    found, page = [], 1
    while True:
        status, _, listed = ask(token, f"user/repos?per_page=100&page={page}")
        if status != 200 or not isinstance(listed, list):
            raise BoxError(f"GitHub did not say what the token opens (it answered {status})")
        found += [r for r in listed if isinstance(r, dict)]
        if len(listed) < 100:
            return found
        page += 1


def check(token, full):
    """The last day of a token that opens the repository `full` for reading and writing, and nothing else.
    Raises Wrong with the reason."""
    if not TOKEN.fullmatch(token):
        raise Wrong("That is not a fine-grained token. It starts with github_pat_. A token of the old kind (ghp_) opens all your repositories."
                    if token else "Nothing came.")
    login = full.split("/")[0]
    status, headers, me = ask(token, "user")
    if status != 200 or not isinstance(me, dict):
        raise Wrong("GitHub does not know this token. Copy all of it, or make it again." if status == 401 else f"GitHub answered {status} for this token.")
    if str(me.get("login", "")).lower() != login.lower():
        raise Wrong(f"This token is of {me.get('login')}, and this computer works for {login}. Make it with the login {login}.")
    ends = last_day(headers)
    status, _, about = ask(token, f"repos/{full}")
    if status != 200 or not isinstance(about, dict):
        raise Wrong(f"This token does not open {full}. At \"Repository access\", choose \"Only select repositories\", then {full.split('/')[1]}.")
    if about.get("private") is not True:
        raise Wrong(f"{full} is not private. Make it private on GitHub first.")
    if ask(token, f"repos/{full}/git/ref/heads/main")[0] not in (200, 409) or ask(token, f"repos/{full}/git/blobs", {"content": "", "encoding": "utf-8"})[0] != 201:
        raise Wrong("This token cannot read and write the contents. At \"Permissions\", set Contents to \"Read and write\".")
    listed = [r for r in reached(token) if str(r.get("full_name", "")).lower() != full.lower()]
    private = [r["full_name"] for r in listed if r.get("private")]
    if private:
        raise Wrong(f"This token is too wide. It also opens {names(private)}. At \"Repository access\", choose \"Only select repositories\", then {full.split('/')[1]} alone.")
    # GitHub lists each public repository to every token. A write that cannot succeed tells which ones the token may change.
    mine = [r["full_name"] for r in listed if str((r.get("owner") or {}).get("login", "")).lower() == login.lower() and not r.get("archived")]
    if len(mine) > PUBLIC_MOST:
        raise Wrong(f"{login} has {len(mine)} public repositories, and pulsar tries {PUBLIC_MOST} at most. So it cannot say that the token changes none of them, "
                    "and it does not take the token. Use the page with a GitHub account that has fewer.")
    if len(mine) > 50:
        print(f"Pulsar tries the token on your {len(mine)} public repositories. This takes some minutes.", flush=True)
    for other in mine:
        if ask(token, f"repos/{other}/git/refs", {"ref": "refs/heads/pulsar-token-check", "sha": ZERO})[0] in DONE:
            raise Wrong(f"This token is too wide. It can also change {other}. Choose {full.split('/')[1]} alone.")
    more = [name for name, path in MORE.items() if ask(token, f"repos/{full}/{path}")[0] == 200]
    more += [name for name, path in ACCOUNT.items() if ask(token, path)[0] == 200]
    more += ["Commit statuses"] if ask(token, f"repos/{full}/statuses/{ZERO}", {"state": "success"})[0] in DONE else []
    more += ["Gists"] if ask(token, "gists", {})[0] in DONE else []
    if more:
        raise Wrong(f"This token is too wide. It also has the permission {', '.join(more)}. Give it Contents alone. GitHub adds Metadata by itself.")
    return ends


def names(found):
    return ", ".join(found[:3]) + (f" and {len(found) - 3} more" if len(found) > 3 else "")


def seal(text, code, salt):
    """`text` encrypted and signed with `code`, standard library only (it has no AES). PBKDF2-SHA-256 gives
    two keys. The first makes a stream, HMAC-SHA-256 of 0, 1, 2 and so on, that is xored with the text. The
    second signs salt and result (encrypt, then MAC). A new salt each time makes each stream new."""
    keys, data = hashlib.pbkdf2_hmac("sha256", code.encode(), salt, ROUNDS, 64), text.encode()
    stream = b"".join(hmac.digest(keys[:32], i.to_bytes(4, "big"), "sha256") for i in range(len(data) // 32 + 1))
    body = salt + bytes(a ^ b for a, b in zip(data, stream))
    return base64.urlsafe_b64encode(body + hmac.digest(keys[32:], body, "sha256")[:16]).decode().rstrip("=")


def link(address, token, ends):
    """(the page's address with the encrypted token after the #, the characters that open it)."""
    code = "".join(secrets.choice(LETTERS) for _ in range(CODE_LENGTH))
    return f"{address.rstrip('/')}/#s={seal(f'{token} {ends}', code, secrets.token_bytes(16))}", code


def hidden(prompt):
    """One line from the terminal, never shown there."""
    with warnings.catch_warnings():
        warnings.simplefilter("error", getpass.GetPassWarning)
        try:
            return getpass.getpass(prompt).strip()
        except getpass.GetPassWarning:
            raise BoxError("this terminal cannot hide what you paste. Use another one") from None


def show(url, code):
    """The code on the terminal's second screen, which leaves nothing to scroll back to."""
    grid, plain, out = qr.encode(url.encode()), False, sys.stdout
    typed = "-".join(code[i:i + 4] for i in range(0, len(code), 4))
    drawn, said = qr.lines(grid), f"Then type these {len(code)} characters there: {paint.strong(typed)}\nKeep them on this screen until you are in. Nobody else may see them.\n"
    wide, high = len(grid) + 8, len(drawn) + 5
    out.write("\x1b[?1049h")
    try:
        while True:
            size = shutil.get_terminal_size()
            fits = plain or size.columns >= wide and size.lines >= high
            out.write("\x1b[2J\x1b[H" + (
                f"The page opens in your browser. If it does not, open this address there. Send it to nobody.\n\n{url}\n\n{said}" if plain else
                "\n".join(drawn) + f"\nScan it with your phone's camera. {said}" if fits else
                f"This window is too small for the code. Make it {wide} columns wide and {high} lines high.\n"))
            out.flush()
            word = input("Then press Enter: " if not fits else "Enter: done. " if plain else "Enter: done. No phone? Type here: the page opens on this computer. ").strip().lower()
            if word in ("here", "link"):  # `link`: only shown, for another computer
                plain = True
                if word == "here":
                    terminal.open_here(url)
            elif fits:
                return
    finally:
        out.write("\x1b[2J\x1b[H\x1b[?1049l")
        out.flush()


def sign_in(full, address, known="", used=False):
    """Take the person from no token to a phone that is signed in. Returns the token's last day, or `known`.
    `used`: the page showed a project before. One sign-in opens all of a person's projects and computers."""
    login, name = full.split("/")
    if known > dt.date.today().isoformat() and not terminal.says_yes(f"\nA sign-in is good until {known}. Make one more, for another device?"):
        return known
    if known <= dt.date.today().isoformat() and used and terminal.says_yes("\nIs your phone, or another device, signed in to the page already? Then it shows this project too, and you are done."):
        return known
    device = nickname()
    form = token_page(login, name, device)
    print(f"\nSign the device in.\n1. On GitHub's form, at \"Repository access\", choose \"Only select repositories\", then {name}. The rest is filled in.\n"
          f"2. Tap \"Generate token\", copy the token, and paste it here.\n{form}", flush=True)
    terminal.open_here(form)
    for _ in range(TRIES):
        token = hidden("Paste the token (it does not show; Enter alone: later): ")
        if not token:
            break
        try:
            ends = check(token, full)
        except Wrong as error:
            print(f"FAIL  {error}\n      Delete a token that is wrong: {TOKENS}", flush=True)
            continue
        print(f"pass  the token opens {full} and nothing else that pulsar can see. It ends on {ends}", flush=True)
        show(*link(address, token, ends))
        print(f"This computer did not keep the token. To end this sign-in, delete pulsar-page-{device} on GitHub:\n{TOKENS}")
        return ends
    print("No phone is signed in. Go on at any time with: pulsar page")
    return known
