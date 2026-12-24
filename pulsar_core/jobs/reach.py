"""The one way to a place: `sh` here, or `sh` on the other computer through the system's `ssh`. The command is always the
same few words, and the program and its values come on standard input. A session never holds this way: the connection's
socket lies in the runner's state."""
import contextlib
import io
import os
import re
import shlex
import signal
import subprocess
import tempfile
import threading
import uuid

from .. import common
from . import far

# Fixed, whatever the person's own ssh configuration says: no question, no unknown computer, nothing forwarded.
FIXED = ("StrictHostKeyChecking=yes", "ForwardAgent=no", "ForwardX11=no", "ForwardX11Trusted=no", "ClearAllForwardings=yes",
         "PermitLocalCommand=no", "RemoteCommand=none", "Tunnel=no", "UpdateHostKeys=no", "RequestTTY=no", "ConnectTimeout=20",
         "ServerAliveInterval=15", "ServerAliveCountMax=4")
NOISE = 200_000  # what a login shell may say before the program does
NEEDS_LOGIN = re.compile(r"Permission denied|Too many authentication failures|No more authentication methods")
STRANGE_KEY = re.compile(r"Host key verification failed|HOST IDENTIFICATION HAS CHANGED")


class Away(Exception):
    """The place did not answer. `login`: only the person's sign-in helps. `said`: ssh's own words, for the person's
    terminal alone, because they name the computer and the user."""

    def __init__(self, text, login=False, said=""):
        super().__init__(text)
        self.login, self.said = login, said


class Refused(Exception):
    """The place answered, and does not do it. The text can hold private words: `there.py` takes them out."""


def socket_of(place):
    folder = common.STATE / "ssh"
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    return folder / place.name


def options(place, *more):
    """The first value of an option counts, so `more` comes before the fixed ones."""
    return [part for one in (*more, *FIXED, f"ControlPath={socket_of(place)}") for part in ("-o", one)]


def line(place, length):
    """The program is read byte by byte, so that the data after it is left for the program."""
    start = f'eval "$(dd bs=1 count={length} 2>/dev/null)"'
    if place.kind == "here":
        return ["sh", "-c", start]
    # One word for the other side's login shell, whichever that is.
    return ["ssh", *options(place, "BatchMode=yes", "ControlMaster=auto", "ControlPersist=50"), "--", place.private["ssh"], f"sh -c {shlex.quote(start)}"]


def ask(place, act, *values, data=None, into=None, most=2_000_000, seconds=90):
    """The answer of the place's program, as bytes, or written to the file `into`. `data`: a file that it reads."""
    mark = uuid.uuid4().hex
    program = f"set -- {shlex.join([mark, place.kind, act, *map(str, values)])}\n{far.PROGRAM}".encode()
    out, late = into or io.BytesIO(), threading.Event()
    with tempfile.TemporaryFile() as said:  # not a pipe: a shared connection that stays open would hold its end
        run = subprocess.Popen(line(place, len(program)), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=said, start_new_session=True)

        def end():
            with contextlib.suppress(ProcessLookupError):
                os.killpg(run.pid, signal.SIGKILL)

        def feed():
            with contextlib.suppress(OSError):  # it ended early: its code says why
                run.stdin.write(program)
                while data and (piece := data.read(1_000_000)):
                    run.stdin.write(piece)
            with contextlib.suppress(OSError):
                run.stdin.close()
        timer, feeder = threading.Timer(seconds, lambda: (late.set(), end())), threading.Thread(target=feed, daemon=True)
        timer.start()
        feeder.start()
        try:
            head, start, size, sign = b"", False, 0, f"\n{mark}\n".encode()
            while piece := run.stdout.read1(1_000_000):
                if not start:
                    head += piece
                    if sign not in head:
                        if len(head) > NOISE:
                            break
                        continue
                    start, piece = True, head.partition(sign)[2]
                size += len(piece)
                if size > most:
                    raise Refused("the answer is larger than the limit of this place")
                out.write(piece)
        finally:
            if run.poll() is None and (size > most or not start):
                with contextlib.suppress(subprocess.TimeoutExpired):
                    run.wait(2 if size <= most else 0)
                end()
            code = run.wait()
            timer.cancel()
            run.stdout.close()
        feeder.join(5)
        said.seek(0)
        words = said.read(20_000).decode(errors="replace")
    if late.is_set():
        raise Away(f"no answer in {seconds} seconds")
    ours = re.findall(r"^pulsar: (.+)$", words, re.M)
    if code == 7 and ours:
        raise Refused(ours[-1])
    if STRANGE_KEY.search(words):
        raise Away("its host key is not the one that this computer knows", True, words)
    if code == 255 and NEEDS_LOGIN.search(words):
        raise Away("it needs a login", True, words)
    if code or not start:
        raise Away("the connection failed" if place.kind != "here" and code == 255 else f"its program ended with code {code}", said=words)
    return b"" if into else out.getvalue()


def sign_in(place):
    """Open the shared connection with the person at the terminal: ssh itself shows a new host key and asks for what the
    computer wants. The connection stays until the computer or `ssh` ends it. Nothing typed is kept."""
    alive = subprocess.run(["ssh", *options(place, "BatchMode=yes"), "-O", "check", "--", place.private["ssh"]], capture_output=True)
    if alive.returncode == 0:
        return True
    socket_of(place).unlink(missing_ok=True)
    ask_for_it = options(place, "StrictHostKeyChecking=ask", "ControlMaster=yes", "ControlPersist=yes")
    return subprocess.run(["ssh", *ask_for_it, "-N", "-f", "--", place.private["ssh"]]).returncode == 0


def sign_out(place):
    if place.kind != "here":
        subprocess.run(["ssh", *options(place, "BatchMode=yes"), "-O", "exit", "--", place.private["ssh"]], capture_output=True)


def own_names(place):
    """The computer and the user that ssh takes for this place, from the person's configuration, with no connection."""
    if place.kind == "here":
        return []
    said = subprocess.run(["ssh", "-G", "--", place.private["ssh"]], capture_output=True, text=True, timeout=20).stdout
    return [word for key, value in (li.split(" ", 1) for li in said.splitlines() if " " in li)
            if key in ("hostname", "user", "hostkeyalias", "proxyjump") for word in re.split(r"[,@]|:\d+", value) if word and word != "none"]
