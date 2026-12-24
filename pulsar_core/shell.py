"""Reading a shell command: its simple commands, and what a `gh` or a `git` in it asks for. Text only: nothing
runs here."""
import re
import shlex


def apart(command):
    """A shell line in which a redirection stands apart from the word before it: `list>out` is `list` with its
    output in a file. One to another output, such as `2>&1`, is left out. What stands in quotes stays."""
    out, at, mark = [], 0, ""
    while at < len(command):
        c = command[at]
        if c == "\\" and mark != "'":
            out.append(command[at:at + 2])
            at += 2
            continue
        if c in "'\"" and mark in ("", c):
            mark = "" if mark else c
        found = None if mark else re.match(r"&>>?|<<<|<<-?|[<>]\(|\d*[<>]&\d*-?|>\||<>|>>|[<>]", command[at:])
        if found and found[0] not in ("<(", ">("):
            number = ""
            while out and out[-1].isdigit():  # `2>` names an output, and `a2>` does not
                number = out.pop() + number
            whole = not out or out[-1][-1:] in " \t\n;&|("
            out.append("" if whole else number)
            if not re.fullmatch(r"[<>]&\d*-?", found[0]):
                out.append(" " + (number if whole else "") + found[0].lstrip("&").replace(">|", ">"))
            elif not re.search(r"[\d-]$", found[0]):
                out.append(" >")  # `>& file`
            at += len(found[0])
            continue
        out.append(c)
        at += 1
    return "".join(out)


def simple_commands(command):
    """The simple commands of a shell line, each a list of words. A here-document's text is
    dropped; a `$( )`, a backquote and `sh -c` are opened."""
    command = re.sub(r"(<<-?\s*(['\"]?)(\w+)\2[^\n]*\n).*?\n\s*\3(?=\s|$)", r"\1", command, flags=re.S)
    command = apart(command.replace("\\\n", " "))
    lexer = shlex.shlex(command, posix=True, punctuation_chars=";&|()\n")
    lexer.whitespace, lexer.whitespace_split, lexer.commenters = " \t\r", True, ""
    try:
        words = list(lexer)
    except ValueError:  # an open quote: split it plainly rather than let it pass unread
        words = re.findall(r"[;&|()\n]+|[^\s;&|()]+", command.replace("'", " ").replace('"', " "))
    out, now = [], []
    for word in words + ["\n"]:
        if word and not word.strip(";&|()\n"):
            if now:
                out.append(now)
            now = []
        else:
            now.append(word)
    for words in list(out):
        for i, word in enumerate(words):
            inner = re.findall(r"\$\((.+)\)|`([^`]+)`", word, re.S)
            for part in [a or b for a, b in inner] + ([word] if i and re.fullmatch(r"-\w*c", words[i - 1])
                                                      and any(w.split("/")[-1] in ("sh", "bash", "zsh", "eval") for w in words[:i]) else []):
                if part != command:
                    out += simple_commands(part)
    return out


def option(words, *names):
    """Every value of an option, as `-f x`, `-fx`, `--field x` or `--field=x`."""
    found = []
    for i, word in enumerate(words):
        for name in names:
            if word == name and i + 1 < len(words):
                found.append(words[i + 1])
            elif name.startswith("--") and word.startswith(name + "="):
                found.append(word[len(name) + 1:])
            elif not name.startswith("--") and word.startswith(name) and not word.startswith("--") and len(word) > 2:
                found.append(word[2:].lstrip("="))
    return found


def before_program(words):
    """Whether what follows `words` is the program that runs: only assignments, options and words that start it stand before."""
    return all(re.match(r"\w+=|-|[\d.]+[smhd]?$", w) or w.split("/")[-1] in LEADING for w in words)


LEADING = ("env", "command", "exec", "nohup", "time", "timeout", "sudo", "xargs", "nice", "stdbuf", "if", "then", "elif", "else", "while", "until", "do", "!", "{")
GH_SAME = {"ls": "list", "new": "create"}  # gh's own other names of a verb
# What a session may call by name, noun and verbs. `gh api` has rules of its own, and `writes_code` names the way for the rest.
GH_VERBS = {"api": None, "help": None, "version": None, "completion": None, "issue": ("view", "create", "edit", "comment", "close", "reopen"),
            "pr": ("view", "diff", "checks", "checkout", "comment"), "label": ("list",), "release": ("view", "list"), "repo": ("view", "clone"), "auth": ("status",),
            "ruleset": ("view", "list", "check")}
HOW_GH = "a session uses the parts of `gh` that a rule can read, and `gh {}` is not one of them. Read with `pulsar issue <n>`, `pulsar issues`, `pulsar pulls`, `pulsar runs` or `gh api`"


def gh_plain(words):
    """The same command with gh's own second names written as the first: `gh issue ls` is `gh issue list`."""
    words = list(words)
    for at, word in enumerate(words):
        if word.split("/")[-1] == "gh":
            places = gh_places(words, at)
            if len(places) > 1:
                words[places[1]] = GH_SAME.get(words[places[1]], words[places[1]])
    return words


def gh_places(words, at):
    """The places of the noun and the verb of the `gh` at `at`."""
    found, i = [], at + 1
    while i < len(words) and len(found) < 2:
        if words[i].startswith("-"):
            i += 2 if words[i] in ("-R", "--repo", "--hostname") else 1
        else:
            found.append(i)
            i += 1
    return found


def gh_call(words):
    """(method, path, fields, input file) of a `gh api` command, or None."""
    rest = gh_words(words, "api")
    if rest is None:
        return None
    fields = [f.partition("=")[::2] for f in option(rest, "-f", "-F", "--field", "--raw-field")]
    given = option(rest, "--input")
    method = (option(rest, "-X", "--method") or ["POST" if fields or given else "GET"])[-1].upper()
    skip = {"-X", "--method", "-f", "-F", "--field", "--raw-field", "--input", "-H", "--header", "-q", "--jq", "-t", "--template",
            "--cache", "--hostname", "-p", "--preview"}
    path = next((w for i, w in enumerate(rest) if not w.startswith("-") and (i == 0 or rest[i - 1] not in skip)), "")
    return method, re.sub(r"^https?://api\.github\.com", "", path).lstrip("/"), fields, given[-1] if given else ""


def repo_path(path):
    """(owner/name, the rest) of a REST path. The first is "" where the command writes the session's own
    repository, or a variable. `repos/$repo/issues/5` has both names in one variable."""
    found = re.match(r"repos/(\$\{?\w+\}?)/(?=(?:issues|pulls|commits|milestones|actions|branches|contents|git|check-runs|labels|compare|releases|comments|events)\b)", path) \
        or re.match(r"repos/([^/?]+/[^/?]+)(?:/|(?=\?)|$)", path) or re.match(r"(repositories/[^/?]+)(?:/|(?=\?)|$)", path)
    if not found:
        return "", path
    return "" if re.search(r"[${]", found[1]) else found[1], path[found.end():]


def git_verb(words):
    """The subcommand of a git command, or ""."""
    at = next((i for i, w in enumerate(words) if w.split("/")[-1] == "git"), None)
    rest = [] if at is None else words[at + 1:]
    while rest and rest[0].startswith("-"):
        rest = rest[2:] if rest[0] in ("-C", "-c", "--git-dir", "--work-tree", "--namespace") else rest[1:]
    return rest[0] if rest else ""


def gh_words(words, *names):
    """The words after `gh <names>`, or None."""
    for at, word in enumerate(words):
        rest, wanted = words[at + 1:], list(names)
        while word.split("/")[-1] == "gh" and rest and wanted:  # `gh -R o/r issue view` is `gh issue view -R o/r`
            if rest[0].startswith("-"):
                rest = rest[2:] if rest[0] in ("-R", "--repo", "--hostname") else rest[1:]
            elif rest[0] == wanted[0]:
                rest, wanted = rest[1:], wanted[1:]
            else:
                break
        if not wanted:
            return rest
    return None


GH_VALUES = ("--json", "-q", "--jq", "-t", "--template", "-R", "--repo", "--color", "-b", "--branch", "-i", "--interval", "-e", "--exclude", "--hostname")


def gh_named(rest):
    """What a reading `gh issue|pr <verb>` names: its words without the options, their values and what goes to a file."""
    named, skip = [], False
    for word in rest:
        if skip:
            skip = False
        elif re.match(r"\d*[<>]", word):
            skip = bool(re.fullmatch(r"\d*[<>]+&?", word))
        elif word.startswith("-"):
            skip = word in GH_VALUES
        else:
            named.append(word)
    return named
