"""The private words of a place: its host, addresses, user, account and folders. The runner takes them out of each text
before an agent, an issue or the page can read it. A word that cannot be cut out of a file holds that file back."""
import getpass
import re
import socket
from pathlib import Path

HIDDEN = "[hidden]"
# To hide these would hide half of each log, and none of them tells which computer it is.
USUAL = frozenset("""gpu gpus cpu cpus normal debug long short batch main all default home root user users scratch work data local localhost localdomain
    tmp temp test tests admin guest login node nodes compute cluster server host internal private storage projects project group shared
    share pulsar jobs job queue high low small large ubuntu debian docker python opt usr var mnt media srv net org com edu gov lan none
    interactive production public general standard free prod dev""".split())
WHOLE, ANYWHERE, IN_BYTES = 2, 4, 5  # signs: from this many a word is hidden where it stands alone, anywhere, and looked for in a binary file


def split_host(host):
    """A computer's name and its parts. An address stays whole."""
    if re.fullmatch(r"[0-9.]+|[0-9a-fA-F:]*:[0-9a-fA-F:]*", host):
        return [host]
    labels = host.split(".")
    return [host, ".".join(labels[1:]) if len(labels) > 2 else "", *labels]


def split_path(path):
    """A folder, and the first name in it: on a shared disk often that of the centre or the group."""
    first = path.strip("/").split("/")[0]
    return [path.rstrip("/"), first if first != "~" and path.strip("/") != first else ""]


def words_here():
    """Those of this computer."""
    return {w.casefold() for w in (getpass.getuser(), *split_path(str(Path.home())), *split_host(socket.gethostname())) if w}


def words_of(place, facts):
    """Every private word that is known of a place and of this computer, but the short names that agents use."""
    private, found = place.private, [*words_here()]
    for host in (*facts.get("hosts", []), *private.get("ssh", "").split("@")):
        found += split_host(host)
    for path in (facts.get("home", ""), private.get("folder", ""), *place.data.values(), *place.box.get("programs", []),
                 *(pin.partition("@")[0] for pin in place.box.get("images", {}).values() if pin.startswith(("/", "~")))):
        found += split_path(path)
    found += [facts.get("user", ""), *(private.get(k, "") for k in ("account", "partition", "qos")), *private.get("hide", [])]
    return {w.casefold() for w in found if w} - {*place.data, *place.box.get("images", {})}


def open_words(words):
    """Those that stay in the texts, because they are too usual or too short."""
    return {w for w in words if w in USUAL or len(w) < WHOLE}


class Names:
    def __init__(self, words):
        self.words = sorted(set(words) - open_words(words), key=len, reverse=True)
        self.text = re.compile(self.pattern(self.words), re.I)
        self.bytes = re.compile(self.pattern([w for w in self.words if len(w) >= IN_BYTES]).encode(), re.I)

    @staticmethod
    def pattern(words):
        parts = []
        for word in words:
            row = re.fullmatch(r"([a-z-]{2,}?)(\d+)", word)  # the next computer of the row says as much as this one
            this = re.escape(row[1]) + r"\d+" if row and row[1] not in USUAL else re.escape(word)
            parts.append(this if len(word) >= ANYWHERE else rf"(?<![A-Za-z0-9]){this}(?![A-Za-z0-9])")
        return "|".join(parts) or r"(?!)"

    def clean(self, text):
        return self.text.sub(HIDDEN, text)

    def of_log(self, data, from_start, ended):
        """The lines of a log, without private words and without a terminal's signs. A line that was cut can hold half
        a name, so it goes: the first one of a part from the middle, and the last one while the log still grows."""
        text = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b[^\[]|[\x00-\x08\x0b-\x1f\x7f]", "", data.decode(errors="replace").replace("\r", "\n"))
        lines = text.split("\n")
        return self.clean("\n".join(lines[0 if from_start else 1:None if ended else -1]).strip("\n"))

    def in_file(self, path):
        """Whether a file of any size and kind holds a private word as it is written."""
        with open(path, "rb") as file:
            before = b""
            while piece := file.read(4_000_000):
                if self.bytes.search(before + piece):
                    return True
                before = piece[-400:]
        return False
