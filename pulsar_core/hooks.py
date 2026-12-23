"""The commands that a repository makes a coding agent start outside its sandbox: its hooks. A session writes a
script, and the next tool call starts it with the person's rights. So a hook passes only when each word of it is
understood and each path in it lies in a folder that no agent changes. What cannot be read is refused. The person can
let one line pass as it is: `[sandbox] allow_hooks`, which a computer uses only after its own yes (`consent.py`)."""
import os
import re
import shlex
from pathlib import Path

from .bridge import core
from .connectors.base import TOP
from .files import link_to

# Programs that start the file named after them, with the options that name no other code.
STARTERS = {"python": {"-I", "-u", "-B", "-s", "-E"}, "bash": {"-e", "-u"}, "sh": {"-e", "-u"}, "node": set()}
PLAIN = {"[", "test", "exit", "true", "false", ":", "echo", "printf"}  # they start nothing
ENDS = {"&&", "||", ";", "|", "&", "(", ")"}


def commands_of(line):
    """The simple commands of a shell line, each as its words. ValueError for what this does not read."""
    if re.search(r"[$`\\\n\r*?\[\]{}~<!]", re.sub(r"(?<!\S)\[(?=\s)|(?<=\s)\](?!\S)|(?<=\s)!(?=\s)", "", line)):
        raise ValueError("a variable, a pattern or an escape")
    words = shlex.shlex(re.sub(r"(?<!\S)[12&]?>{1,2} ?(/dev/null|&[12])(?=[\s;|&)]|$)", " ", line), posix=True, punctuation_chars=True)
    words.commenters, words.whitespace_split = "", True
    found = [[]]
    for word in words:
        if word in ENDS:
            found.append([])
        elif set(word) <= set("();<>|&"):
            raise ValueError(f"`{word}`")
        else:
            found[-1].append(word)
    return [words for words in found if words]


def why_loose(line, work, guarded):
    """Why a hook could start what an agent may change, "" when it cannot."""
    def loose(word):
        """Why this word is no safe path, "" for one in a guarded folder and for a word that names no file."""
        if word.startswith(TOP + "/"):
            path = os.path.normpath(word[len(TOP) + 1:])
            folder = os.path.dirname(path)
            if any(folder == n or folder.startswith(n + "/") for n in guarded if n):
                link = link_to(work, path)
                return f"names `{path}`, and `{link.relative_to(work)}` is a link: put the file itself there" if link else ""
            return f"names `{path}`, which an agent may change: " + (f'add "{folder}/" to `[protect] paths`' if folder and not folder.startswith("..") else "move it into a folder of `[protect] paths`")
        if TOP in word or "/" in word or (Path(work) / word).exists():
            return f"names `{word.replace(TOP, '.')}`, and which file that is depends on the folder of the session: write it from the top of the repository, in a folder of `[protect] paths`"
        return ""
    try:
        for program, *rest in commands_of(line):
            starter = STARTERS.get(re.sub(r"^python3?(\.\d+)?$", "python", program))
            if starter is not None:
                while rest and rest[0] in starter:
                    rest = rest[1:]
                if not rest or not rest[0].startswith(TOP + "/"):
                    return loose(rest[0]) if rest and loose(rest[0]) else f"starts `{program}` with no script that pulsar can check: name one in a folder of `[protect] paths`"
            elif program not in PLAIN and not program.startswith(TOP + "/"):
                return loose(program) or f"starts `{program}`, and pulsar cannot tell what that runs: put the line in a script in a folder of `[protect] paths`"
            if why := next(filter(None, map(loose, [program, *rest])), ""):
                return why
    except ValueError as error:
        return f"cannot be read ({str(error)[:60]}): put the line in a script in a folder of `[protect] paths`"
    return ""


def folders_in(paths, agent):
    """The agent's own folders among these paths, at the top and in each lower folder: it can load those too."""
    found = dict.fromkeys(agent.started_folders)
    for path in paths:
        found.update({path[:at + len(place)]: None for place in agent.started_folders if (at := f"/{path}/".find(f"/{place}/")) >= 0})
    return list(found)


def loose_hook(work, config, agent):
    """The first command that the coding agent starts outside its sandbox and that a session could change, with the
    way out; "" when there is none. Links are not its matter: `consent.binding` refuses them."""
    guarded = core.guarded_names(work, config)
    allowed = config.get("sandbox", {}).get("allow_hooks", [])
    for line in agent.started_commands(work, folders_in(core.session_git(work, "ls-files", "-z", "--cached", "--others", "--exclude-standard").stdout.split("\0"), agent)):
        shown = line.replace(TOP, agent.top_word)
        if shown not in allowed and (why := why_loose(line, work, guarded)):
            return (f"the hook `{shown[:120]}` {why}. Or let this one line pass, when you know that no agent can change what it starts: "
                    "write it in `[sandbox] allow_hooks`")
    return ""


def paths_of(line):
    """Every path in the repository that a hook seems to name: for a comparison, so rather one too many."""
    line = re.sub(rf"[\"']?{TOP}[\"']?", ".", re.sub(r"\$\(pwd\)|\$\{?PWD\}?|\$\(git rev-parse --show-toplevel\)", TOP, line))
    words = (os.path.normpath(w) for w in re.split(r"[\s\"'`;|&()<>=]+", line) if w)
    return [w for w in words if w != "." and not w.startswith(("/", "~", "$", ".."))]
