"""The guard of a session.

A hook the runner passes to each agent session, beside the guard of the roles (`hooks/guard.py`), which is the program's too. It holds what needs GitHub's
answer or a memory of the session. It reads the text of a command, so it stops slips and injected requests in
plain sight, not a disguised command."""
import contextlib
import fcntl
import json
import os
import re
import shutil
import sys
import tempfile
import time
import urllib.parse
from pathlib import Path

from . import asking, common, connectors, files, github_app, lines, notebook, records, repositories, shell, states, trust
from .bridge.plain import person_line, sentence_faults


class Refused(Exception):
    pass


GITHUB_URL = re.compile(r"(?:^|[/@]|www\.)(?:github\.com|raw\.githubusercontent\.com|codeload\.github\.com)[:/]+([\w.-]+)/([\w.-]+)(/[^\s?#]*)?", re.I)
# What a session asks GitHub's API to show, below its own repository. The rest can hold anybody's text.
MAY_WRITE = re.compile(r"issues(/[^/?]+(/(labels(/.+)?|comments|assignees|sub_issues?(/priority)?|dependencies/blocked_by(/\d+)?|lock))?)?|labels(/.+)?")
MAY_GET = re.compile(r"(milestones(/[^/]+(/labels)?)?|labels(/[^/]+)?|issues/\d+(/labels)?|pulls/\d+(/(files|commits|merge))?"
                     r"|commits(/(?!.*\bpull/).+)?|branches(/.+)?|rules/branches/.+|compare/[^:]+|contents(/.*)?|readme|languages|topics|tags|activity"
                     r"|releases(/(latest|\d+|tags/.+))?|git/(?!.*\bpull/)(ref|refs|matching-refs|trees|commits|blobs|tags)\b.*)?/?")
HOW_TO_OPEN = ("a pull request is opened, and given a new text, with `pulsar pull --title \"<title>\" --body <file>`, after `pulsar push`. "
               "It goes into your target branch")
HOW_TO_DECIDE = ("a pull request is decided with `pulsar verdict <n> --approve --text <file>` or `--send-back`: it comments, posts the status and merges. "
                 "`pulsar merge <n>` merges one that is approved already")
HOW_TO_LIST = "a list from GitHub has titles that anybody can write. `pulsar issues` and `pulsar pulls` list what the agents may read. What merged is in `git log`"
HOW_TO_RUNS = ("a run of the CI shows titles and output that anybody can write. `pulsar runs --branch <name>` lists the runs of this repository, "
               "and `pulsar runs --log <id>` shows what failed in one")
HOW_TO_UNBLOCK = "`pulsar unblock` puts the blocked issues back into the queue. It believes a comment of the agents or of a trusted person only, and the script believes everybody's"
HOW_TO_STAY = ("an agent session reads its own repository only: another one, and a page of github.com, can hold anybody's text. "
               "Read this one with `git`, `pulsar issue <n>` and `pulsar pulls`")
HOW_TO_NOTE = ("the notebook of a question has commands: `pulsar notebook <n>` writes a plan, a try or the answer, which closes it, and `pulsar record <n>` any other "
               "comment. Move it with `-f labels[]=<state>` written out, never from a file")
HOW_TO_BRING_IN = "bring the target branch in here: `git fetch origin`, `git merge origin/<target>`, then `pulsar push`"
EVIDENCE = re.compile(r"#+ *before and after|no effect claimed", re.I)
HOW_FOR_THE_PERSON = ("add the line `For the person: <what changes for them>`. The person reads it in the report and when they merge, and did not follow the work. "
                      "Now the line")
# What a person runs, never an agent.
OWNER_COMMANDS = ("milestone", "approve", "app", "account", "pause", "resume", "run", "restless", "set", "constellation",
                  "install", "update", "review", "sync", "stop", "page", "publish", "accept", "place")
# What may stand in one command with a verdict: none of them starts a program of the working copy.
BESIDE_A_DECISION = ("cd", "cat", "echo", "printf", "mkdir", "head", "tail")
# With the disk almost full, a session may still look, delete, commit, push and record.
SMALL_COMMANDS = ("rm", "du", "df", "ls", "find", "cat", "cd", "echo", "grep", "head", "tail", "date", "gh", "git", "pulsar")


def file_text(name, cwd):
    """The text of a file a command names, or "" when it cannot be read (not written yet, `-`)."""
    try:
        return (Path(cwd) / Path(name).expanduser()).read_text()
    except (OSError, ValueError):
        return ""


def first_number(words):
    """The number a `gh issue|pr <verb>` command names: digits, a URL's end, or the word as it is."""
    word = next((w for w in words if not w.startswith("-")), "")
    return word.rstrip("/").split("/")[-1].lstrip("#")


AUTHOR_SECONDS = 300  # after it, GitHub is asked again who wrote an issue


class Guard:
    """One look of the session guard at a tool call, with the session's memory."""

    def __init__(self, work, efforts=()):
        self.efforts = list(efforts)  # of the coding agent, lowest first
        self.starts = []  # what the session starts on with this call: the runner takes its lock
        self.read = []  # the commits that a reviewer checks out with this call
        self.work = Path(work)
        self.session = json.loads((self.work.parent / trust.SESSION_FILE).read_text())
        self.memory_file = self.work.parent / "guard.json"
        self.lock = open(self.work.parent / "guard.lock", "w")
        fcntl.flock(self.lock, fcntl.LOCK_EX)
        try:
            self.memory = json.loads(self.memory_file.read_text())
        except (OSError, ValueError):
            self.memory = {}

    def save(self):
        files.write_whole(self.memory_file, json.dumps(self.memory))

    def ask(self, path, *more):
        """GitHub's answer. `gh` runs beside the working copy with the repository named, so it never
        takes the repository from a git configuration."""
        named = self.session.get("repository")
        return repositories.gh(self.work.parent, path, *more, env=dict(os.environ, GH_REPO=named)) if named else repositories.gh(self.work, path, *more)

    def text(self, name, cwd):
        """The text of a file that a command names, or "". The hook runs outside the sandbox: a file that
        the session could not read itself, also through a link, is not read for it."""
        path = (Path(cwd) / Path(name).expanduser()).resolve()
        inside = any(path.is_relative_to(Path(f).resolve()) for f in (self.work, tempfile.gettempdir()))
        state = common.STATE.resolve()
        if not inside or path.is_relative_to(state) and not path.is_relative_to(self.work.resolve()):
            return ""
        return file_text(path, cwd)

    def policy(self):
        if "owner" not in self.memory:
            self.memory["owner"] = {k: v for k, v in self.ask("repos/{owner}/{repo}")["owner"].items() if k in ("login", "id", "type")}
        return dict(self.session, owner=self.memory["owner"])

    def trusted_issue(self, number, doing):
        """Refuse unless a trusted person or the agents' app opened issue `number`."""
        number = str(number).strip("'\"#")
        if not number.isdigit():
            raise Refused(f"{doing} needs the issue's number in the command itself, not `{number}`: its author is checked first. "
                          "Write one command for each issue, with its number")
        known = self.memory.setdefault("authors", {})
        if number not in known or not 0 <= time.time() - known[number].get("at", 0) < AUTHOR_SECONDS:  # a stranger can change it later
            found = self.ask(f"repos/{{owner}}/{{repo}}/issues/{number}")
            known[number] = {k: (found.get("user") or {}).get(k) for k in ("login", "id", "type")}
            known[number].update(person=trust.assigned(found), at=time.time(), mark=lines.mark_in(found, self.session.get("marks", [])))
            if trust.standing(known[number], self.policy()):
                stranger, agents = trust.changed_by(self.ask, found, self.policy())
                known[number]["proposal"] = agents and trust.standing(known[number], self.policy()) != "agents"
                if stranger:
                    known[number].update(login=f"{stranger} (who changed it)", id=None, type="")
        if not trust.may(known[number], self.policy(), "queue"):
            raise Refused(f"#{number} was opened by {known[number]['login'] or 'nobody known'}, who is not trusted here (RULES.md, rule 8), "
                          "so it is no work. Leave it as it is for the human and take other work. The human makes it work with an "
                          "issue of their own, or with that login in `[trust] people` of config.toml")
        if doing == "reading an issue" and known[number].get("proposal"):
            raise Refused(f"an agent changed #{number} after its author wrote it, and this way of reading does not say so. Read it with `pulsar issue {number}`")
        if known[number]["person"] and doing not in ("reading an issue", "writing on an issue"):
            raise Refused(f"#{number} is assigned to {known[number]['person']}, so a person works on it: leave it as it is and take other work")

    def own_pull(self, pull, doing):
        policy, number = self.policy(), pull.get("number")
        kind = trust.pull_kind(pull, policy)
        if kind in trust.STRANGERS:
            raise Refused(f"#{number} {trust.STRANGERS[kind]}: {doing} is not for an agent. "
                          "Leave it to the human: no checkout, no review, no comment")
        if doing != "fetching it" and not trust.reviewable(pull, policy):
            raise Refused(f"#{number} is not an agent's pull request here ({kind}, opened by {(pull.get('user') or {}).get('login')}): "
                          f"{doing} is not yours. `pulsar pulls` lists the ones you decide")
        # The status lets a pull request merge wherever it goes, and the default branch takes it too.
        # So it counts for the agents' own target only. A person's pull request may go anywhere.
        base, target = (pull.get("base") or {}).get("ref"), self.target()
        if doing != "fetching it" and (kind == "agent" or doing.startswith("merging it")) and base != target:
            raise Refused(f"#{number} goes into `{base}`, and this session merges into `{target}` only: {doing} is refused. "
                          "Leave it open, and name it in your report")

    def target(self):
        """The branch that the session's pull requests merge into. Unknown is a refusal."""
        found = self.session.get("target") or os.environ.get("PULSAR_TARGET", "")
        if not found:
            raise Refused("this session has no target branch, so it opens, approves and merges no agent's pull request. "
                          "Start it as a part of a constellation")
        return found

    def pull(self, number, doing):
        number = str(number).strip("'\"#")
        if not number.isdigit():
            raise Refused(f"{doing} needs the pull request's number in the command itself, not `{number}`: whose it is is checked first")
        self.own_pull(self.ask(f"repos/{{owner}}/{{repo}}/pulls/{number}"), doing)
        self.starts += [number] if self.session.get("can") == "review" else []

    # -- the commands

    def bash(self, command, cwd):
        self.line = command
        commands = [shell.gh_plain(words) for words in shell.simple_commands(command)]
        self.decision(commands)
        self.own_repository(commands, cwd)
        self.room(commands)
        for words in commands:
            for i, word in enumerate(words[:-1]):
                if word.split("/")[-1] == "pulsar" and first_number(words[i + 2:]).isdigit():
                    if words[i + 1] == "reply":
                        self.memory.setdefault("replied", []).append(int(first_number(words[i + 2:])))
                    if words[i + 1] in ("record", "ask", "notebook"):
                        self.memory.setdefault("recorded", []).append(first_number(words[i + 2:]))
        for start, text in re.findall(r"^([^\n]*<<-?\s*['\"]?\w+[^\n]*)\n(.*?)\n\s*\w+\s*$", command, re.S | re.M):
            if re.search(r">\s*['\"]?\S*\.pulsar-run/report\.md", start):
                self.report(text)
        for words in commands:
            for i, word in enumerate(words[:-1]):
                if word.split("/")[-1] == "pulsar" and words[i + 1] in OWNER_COMMANDS:
                    raise Refused(f"`pulsar {words[i + 1]}` is the owner's command")
            call = shell.gh_call(words)
            self.writes_code(words, call)
            if call:
                self.api(*call, cwd)
            self.elsewhere(words)
            self.gh_verbs(words, cwd)
            self.states(words)
            if any(w.split("/")[-1] == "pulsar" for w in words) and "record" in words and shell.option(words, "--ask"):
                raise Refused(records.HOW_TO_ASK)
            if shell.git_verb(words) in ("switch", "checkout", "worktree"):
                self.starts += [found.group(1) if self.session.get("can") in (*github_app.WRITERS, "challenge") else word.removeprefix("origin/") for word in words[1:]
                                if (found := re.search(r"/issue-(\d+)$", word)) or self.session.get("can") == "review" and re.fullmatch(r"[0-9a-f]{7,40}", word)]
                if self.session.get("can") == "review" and "--" not in words:
                    self.read += [word for word in words[1:] if re.fullmatch(r"[0-9a-f]{40}", word)]
            if any(w.split("/")[-1] == "git" for w in words):
                self.strangers_refs(words)

    def strangers_refs(self, words, how="fetching it"):
        """GitHub keeps the head of every pull request as `refs/pull/<n>/head`, those of forks too."""
        for word in words:
            for number in re.findall(r"(?:^|[+:/])pull/([^/\s:]+)/(?:head|merge)", word) or re.findall(r"(?:^[+^]?|[+:=.]|refs/)pull/([^/\s:?&]+)", word):
                self.pull(number, how)
            if re.search(r"refs/pull\b/?($|[:?&])", word) or re.match(r"[+^]?refs/(?!heads/|tags/|remotes/|pulsar/)[^:]*\*", word) or word.startswith("--mirror"):
                raise Refused("this brings in the pull requests of strangers too. Name what you need: a branch, or `refs/pull/<n>/head` of an agent's pull request")

    def elsewhere(self, words):
        """Text of another repository, or a page of github.com. `curl` can be written in many ways: this
        stops a slip, and is no lock."""
        own, names = self.session.get("repository", "").lower(), [w.split("/")[-1] for w in words]
        foreign = lambda name: bool(own) and name.lower().removesuffix(".git") != own and not re.search(r"[${]", name)  # noqa: E731
        if "gh" in names:
            after = words[names.index("gh") + 1:]
            given = shell.option(after, "-R", "--repo") + [w.split("=", 1)[1] for w in words if re.match(r"GH_(REPO|HOST)=", w)]
            given += [n for verb in ("view", "clone") for n in shell.gh_named(shell.gh_words(words, "repo", verb) or [])[:1]]
            if any(foreign("/".join(g.rstrip("/").split("/")[-2:])) for g in given):
                raise Refused(HOW_TO_STAY)
        if not {"curl", "wget", "git", "gh"} & set(names):
            return
        for owner, name, rest in (m.groups() for w in words for m in [GITHUB_URL.search(w)] if m):
            page = re.match(r"/(issues|pulls?|discussions|commits?|compare|search|network|forks|wiki)\b", rest or "")
            download = {"curl", "wget"} & set(names) and re.match(r"/(releases/download|archive|tar\.gz|zip)/", rest or "")
            if foreign(f"{owner}/{name}") and not download or page and {"curl", "wget"} & set(names):
                raise Refused(HOW_TO_STAY)

    def own_repository(self, commands, cwd):
        """The coding agent can run git outside the sandbox in the folder of a command. The configuration of a
        repository that the session made names programs, and git would start them there."""
        def foreign(folder):
            folder, own = Path(folder).resolve(), (self.work / ".git").resolve()
            top = next((p for p in (folder, *folder.parents) if os.path.lexists(p / ".git") or (p / "HEAD").is_file() and (p / "objects").is_dir()), None)
            # `.git` itself and each folder in it have such a `top` too, and are refused: any of them can be made a repository.
            if top is None or top == self.work.resolve() and not (top / ".git").is_symlink():
                return False
            named = re.fullmatch(rb"gitdir: (.+)\n?", repositories.plain_file(top, ".git", 10_000) or b"")  # a working tree of `git worktree`
            its = named and (top / os.fsdecode(named.group(1))).resolve()
            return not (its and its.parent == own / "worktrees" and repositories.plain_file(its, "commondir", 100) == b"../..\n")
        at = Path(cwd)
        for number, words in enumerate(commands):
            if words[0] in ("cd", "pushd"):
                to = next((w for w in words[1:] if not w.startswith("-")), "")
                at = Path(os.path.normpath(at / Path(to).expanduser())) if to else at
            elif number:
                continue
            if at.is_dir() and foreign(at):
                raise Refused(f"{at} is git's own folder, or a git repository of its own. Do not work in it: `cd {self.work}`, and use `git -C <folder>`, "
                              "or put the commands in a script")

    def decision(self, commands):
        """Note a verdict, a merge or the points on a result that the model types, for the desk to take once. A program that the
        reviewer runs can ask the desk too, and must never decide on its own pull request: so the decision
        stands alone in its command, with its number, and any later command ends one that was not used."""
        self.memory.pop("decision", None)
        found = [(words, i) for words in commands for i, w in enumerate(words[:-1])
                 if w.split("/")[-1] == "pulsar" and words[i + 1] in ("verdict", "merge", "challenge")]
        if not found:
            return
        beside = [words[0] for words in commands if words is not found[0][0] and words[0] not in BESIDE_A_DECISION]
        if len(found) > 1 or found[0][1] or beside:
            raise Refused(f"`pulsar {found[0][0][found[0][1] + 1]}` is a command of its own{f', and `{beside[0][:60]}` stands beside it' if beside else ''}: nothing else goes in it "
                          f"but {', '.join(f'`{b}`' for b in BESIDE_A_DECISION)}. Run the checks first, read what they say, then decide in the next command")
        words = found[0][0]
        number = next((w for w in words[2:] if re.fullmatch(r"#?[0-9]{1,9}", w)), "")
        if not number:
            raise Refused(f"write the {'issue' if words[1] == 'challenge' else 'pull request'}'s number in the command itself: `pulsar {words[1]} <n>`")
        self.memory["decision"] = {"act": words[1], "number": int(number.lstrip("#")), "approve": "--approve" in words, "at": time.time()}

    def room(self, commands):
        """Little room left on the disk, or a run over `[limits] run_gb`: nothing that writes more."""
        free, floor = shutil.disk_usage(self.work).free / 1e9, self.session.get("free_gb", 0) / 2
        used, limit = 0.0, self.session.get("run_gb", 0)
        if limit:
            used = float(file_text("size", self.work.parent) or 0)
        why = (f"the disk has {free:.1f} GB free" if free < floor else
               f"this run uses {used:.1f} GB, and `[limits] run_gb` is {limit:g}" if limit and used > limit else "")
        if not why:
            return
        for words in commands:
            grows = words[0] == "git" and ("clone" in words or "worktree" in words and "add" in words)
            if grows or not (words[0].split("/")[-1] in SMALL_COMMANDS or any(w.endswith("set_state.py") for w in words)):
                raise Refused(f"{why}: free some first. Remove what you made and no longer need, such as a second working tree "
                              "(`git worktree remove --force <folder>`) or its environment (`rm -r <folder>`), then go on. "
                              "Commit and push your work before that")

    def task(self, number, taken):
        """Count the tasks of a session that has its branches pushed, and refuse one past `max_tasks`."""
        number, most, tasks = str(number).strip("'\"#"), self.session.get("max_tasks"), self.memory.setdefault("tasks", [])
        if self.session.get("can") not in github_app.WRITERS or number in tasks:
            return
        mark = self.memory.get("authors", {}).get(number, {}).get("mark")
        if taken and mark is not None and mark != self.session.get("mark", mark):
            raise Refused(f"#{number} has {f'the label `{mark}`' if mark else 'no label of your line'}, so another line of agents takes it. Take a task that `pulsar issues` lists")
        if most and len(tasks) >= most:
            raise Refused(f"this session took its {most} task(s) (max_tasks): {', '.join('#' + t for t in tasks)}. Finish those, "
                          f"write your report and end. The next session takes #{number}")
        if taken:
            tasks.append(number)

    def pull_body(self, body, text):
        """The text of a pull request an agent opens: its evidence, and whose issue it fixes."""
        if self.session.get("can") != "code":
            return
        if not EVIDENCE.search(body):
            raise Refused("the pull request does not show its effect. Add a section `## Before and after`, with both values or files "
                          "and the commands (PROTOCOL.md says how), or the line `No effect claimed: <why>`. "
                          "Write the text to a file first, then pass it with `-F body=@<file>`")
        line = person_line(text) or person_line(body)
        if sentence_faults(line):
            raise Refused(f"{HOW_FOR_THE_PERSON} {'; it '.join(sentence_faults(line))}")
        for number in re.findall(r"\bFixes #(\d+)", body):
            self.trusted_issue(number, "claiming an issue")
        self.written("pull request", text)

    def written(self, kind, text):
        """A text for the human: refused twice at most for its shape, so it never stops the work."""
        faults = records.writing_faults(text)
        tries = self.memory.setdefault("writing", {})
        if faults and tries.get(kind, 0) < 2:
            tries[kind] = tries.get(kind, 0) + 1
            raise Refused(f"the human reads this {kind}, and it breaks WRITING.md of pulsar. Split these, and lose no fact:\n- "
                          + "\n- ".join(faults[:6]) + (f"\n- and {len(faults) - 6} more" if len(faults) > 6 else "") + "\nThen send it again")

    def file(self, given, cwd):
        """The report, written with a file tool."""
        if any((Path(cwd) / name).resolve() == (self.work / common.SCRATCH / "report.md").resolve() for name in given["paths"]):
            self.report(given["content"])

    def report(self, text):
        if text.lower().lstrip().startswith("blocked:"):  # that one carries an exact error
            return
        left = [n for n in self.session.get("questions", []) if n not in self.memory.get("replied", [])]
        if left and self.memory.get("reminded", 0) < 2:
            self.memory["reminded"] = self.memory.get("reminded", 0) + 1
            raise Refused(f"the human asked something about {', '.join(f'#{n}' for n in left)}, and it has no reply yet. "
                          "Read it with `pulsar issue <n>`, and answer with `pulsar reply <n> --text \"...\"`. Then write the report")
        noted, pulls = set(self.memory.get("recorded", [])), self.memory.get("pulls", {})
        bare = [t for t in self.memory.get("tasks", []) if t not in noted and not any(p in noted for p, issue in pulls.items() if issue == t)]
        if bare and self.memory.get("unrecorded", 0) < 2:
            self.memory["unrecorded"] = self.memory.get("unrecorded", 0) + 1
            raise Refused(f"you worked on {', '.join('#' + t for t in bare)} and left no record there, so the next session knows nothing. "
                          "`pulsar record <n> --done \"...\" --left \"...\"` writes it. Then write the report")
        self.written("report", text)

    def no_mention(self, texts):
        for text in texts:
            if records.mention(text):
                raise Refused(records.mention(text))

    def ready(self, number):
        """What the planner queues can be taken by a session that knows nothing else of it."""
        if self.session.get("can") != "plan":
            return
        found = self.ask(f"repos/{{owner}}/{{repo}}/issues/{number}")
        body, own = found.get("body") or "", trust.standing(found.get("user"), self.policy()) == "agents"
        lacks = [f"the section \"{name}\"" for name, needed in (("Context", own), ("Acceptance checks", True)) if needed and not re.search(rf"(?im)^\W*{name}\b", body)]
        lacks += ["a milestone"] if own and not found.get("milestone") else []
        if lacks:
            raise Refused(f"#{number} lacks {' and '.join(lacks)}: whoever takes it knows only what it says. Write that into the issue, then move it")

    def by_script(self, labels):
        """With azimuth one script moves an issue: a label by hand leaves the issue in two states."""
        if self.session.get("azimuth") and labels & self.queue_labels(states.WORK_STATES):
            raise Refused("move an issue with `python3 .skills/azimuth/tools/set_state.py <n> <state>`: it takes the old state's label away too")

    def queue_labels(self, states=trust.QUEUE_STATES):
        labels = self.session.get("labels", {})
        return {labels.get(s, s) for s in states} | set(states)

    def api(self, method, path, fields, given, cwd):
        if re.match(r"graphql\b", path):
            raise Refused("agent sessions use GitHub's REST calls, which the rules can read: `gh api repos/...`, not `gh api graphql`")
        named, tail = shell.repo_path(path)
        own = self.session.get("repository", "").lower()
        if own and named and not named.startswith("repositories/") and named.lower() != own:
            raise Refused(HOW_TO_STAY)
        if method == "GET":
            plain_tail = urllib.parse.unquote(tail)
            self.strangers_refs([plain_tail, *(f"{k}={v}" for k, v in fields)])
            if re.match(r"actions/|commits/[^?]+/(comments|pulls)(/|\?|$)|(deployments|forks|stargazers|subscribers|contributors|notifications)\b", tail):
                raise Refused(HOW_TO_RUNS if tail.startswith("actions/") else HOW_TO_LIST)
            if re.match(r"(issues|pulls|events|issues/events)/?(\?|$)|search/", tail):
                raise Refused(HOW_TO_LIST)
            if re.match(r"(issues|pulls)/([^/?]+/)?comments\b|pulls/[^/?]+/reviews\b|issues/[^/?]+/(events|timeline)\b", tail):
                raise Refused("comments can be anybody's text. Read them with `pulsar issue <n>`, for an issue or a pull request: "
                              "it checks each author with GitHub and says whether the human answered")
            one = re.match(r"issues/([^/?]+)(\?|/labels\b|$)", tail)
            if one:
                self.trusted_issue(one.group(1), "reading an issue")
            one = re.match(r"pulls/([^/?]+)", tail)
            if one:
                self.readable_pull(one.group(1))
            if path.split("?")[0] not in ("user", "rate_limit") and (tail == path or not MAY_GET.fullmatch(plain_tail.split("?")[0])):
                raise Refused(f"`gh api` shows an agent session the parts of its own repository that no stranger writes, and `{path[:80]}` is not one of them. {HOW_TO_LIST}")
            return
        if re.match(r"milestones\b", tail):
            raise Refused("milestones belong to the human. A finished one stays open: say in your report that it is met, and go to the next one")
        if re.match(r"issues(/[^/?]+(/labels)?)?(\?|$)", tail) and method != "DELETE":
            text = self.text(given, cwd) if given else ""
            if any(label in value for label in self.queue_labels((states.HUMAN_STATE,)) for key, value in fields if key.startswith("labels")) \
                    or any(f'"{label}"' in text for label in self.queue_labels((states.HUMAN_STATE,))):
                raise Refused(records.HOW_TO_ASK)
        if re.match(r"issues/comments/", tail):
            raise Refused("a comment stays as it was written, also one of the owner. Write a new one with `pulsar record <n>`")
        if not MAY_WRITE.fullmatch(tail.split("?")[0]):
            raise Refused(f"a session writes issues, their labels and their comments with `gh api`, and `{path[:80]}` is not one of them. Write the path out, "
                          "with no variable but the number: `repos/<owner>/<name>/issues/<n>`")
        try:
            sent = json.loads(self.text(given, cwd)) if given else {}
        except ValueError:
            sent = {}
        sent = sent if isinstance(sent, dict) else {}
        self.no_mention([self.text(v[1:], cwd) if v.startswith("@") else v for k, v in fields if k in ("body", "title")]
                        + [str(sent[k]) for k in ("body", "title") if k in sent])
        if re.match(r"issues\b", tail):
            given_labels = {v for k, v in fields if k.startswith("labels")} | ({urllib.parse.unquote(tail.split("/labels/", 1)[1].split("?")[0])} if "/labels/" in tail else set())
            self.by_script(given_labels)
        if one := re.match(r"issues/([^/?]+)", tail):
            self.trusted_issue(one.group(1), "writing on an issue")
            if self.session.get("can") == "research" and ("/comments" in tail or given or "state" in dict(fields) or any(k.startswith("labels") and v[:1] in "@$" for k, v in fields)):
                raise Refused(HOW_TO_NOTE)
        issue = re.match(r"issues/([^/?]+)(/labels)?(\?|$)", tail)
        if issue and method != "DELETE":
            queued = any(label in value for label in self.queue_labels() for _, value in fields) \
                or any(key.startswith("labels") and value.startswith(("@", "$")) for key, value in fields)
            text = self.text(given, cwd) if given else ""
            # A body that cannot be read here counts as one that queues: the author is then checked.
            if queued or given and (not text or any(label in text for label in self.queue_labels())):
                self.trusted_issue(issue.group(1), "queueing an issue")
                if re.fullmatch(r"\d+", issue.group(1)) and any(label in value for label in self.queue_labels(("ready-for-agent",)) for _, value in fields):
                    self.ready(issue.group(1))
            if any(label in value for label in self.queue_labels(trust.TAKE_STATES) for _, value in fields):
                self.task(issue.group(1), True)
                if any(label in value for label in self.queue_labels(("in-review",)) for _, value in fields):
                    self.to_review(issue.group(1))

    def readable_pull(self, number):
        """A pull request that a session may read: opened from this repository by somebody who is trusted (`own_pull`), and
        with no word of a stranger in its title and text."""
        number = str(number).strip("'\"#")
        if not number.isdigit():
            raise Refused(f"write the pull request's number in the command itself, not `{number}`: whose it is is checked first")
        pull = self.ask(f"repos/{{owner}}/{{repo}}/pulls/{number}")
        self.own_pull(pull, "fetching it")
        stranger, _ = trust.changed_by(self.ask, pull, self.policy())
        if stranger:
            raise Refused(f"{stranger}, who is not trusted here, changed the title or the text of #{number}. Read its code with `git`, and leave its text to the human")

    def gh_allowed(self, words):
        """Only what a rule here reads: a new verb, an alias or an extension of `gh` would pass every rule by its name."""
        for at, word in enumerate(words):
            if word.split("/")[-1] != "gh" or not shell.before_program(words[:at]):
                continue
            noun, verb, *_ = [*(words[i] for i in shell.gh_places(words, at)), "", ""]
            if noun and not re.match(r"\d*[<>]", noun) and "--help" not in words and "-h" not in words \
                    and (noun not in shell.GH_VERBS or shell.GH_VERBS[noun] is not None and verb and verb not in shell.GH_VERBS[noun]):
                raise Refused(shell.HOW_GH.format(f"{noun} {verb}".strip()[:60]))

    def gh_verbs(self, words, cwd):
        for noun, verb in (("issue", "comment"), ("pr", "comment"), ("issue", "create"), ("issue", "edit")):
            rest = shell.gh_words(words, noun, verb)
            if rest is not None:
                self.no_mention([self.text(f, cwd) for f in shell.option(rest, "-F", "--body-file")] + shell.option(rest, "-b", "--body", "-t", "--title"))
        if any(shell.gh_words(words, *listed) is not None for listed in (("issue", "list"), ("issue", "status"), ("search",), ("status",), ("pr", "list"), ("pr", "status"))):
            raise Refused(HOW_TO_LIST)
        if any(shell.gh_words(words, "run", verb) is not None for verb in ("list", "ls", "view", "watch", "download")) or shell.gh_words(words, "workflow", "view") is not None:
            raise Refused(HOW_TO_RUNS)
        if any(shell.gh_words(words, *own) is not None for own in (("alias",), ("extension",))):
            raise Refused("a session uses `gh` as it is: an alias or an extension is a command that no rule can read")
        for verb in ("view", "diff", "checks"):
            rest = shell.gh_words(words, "pr", verb)
            # Without a number, `gh` takes any open pull request of the branch, also a stranger's.
            for name in (shell.gh_named(rest) or [""]) if rest is not None and "--help" not in rest else []:
                found = re.fullmatch(r"(?:https://.*/pull/|#)?(\d+)(?:/.*)?", name)
                self.readable_pull(found[1] if found else name)
        for noun in ("issue", "pr"):
            view = shell.gh_words(words, noun, "view")
            if view is not None:
                if "--comments" in view or "-c" in view or any(re.search(r"\b(comments|reviews|latestReviews)\b", j) for j in shell.option(view, "--json")):
                    raise Refused("comments can be anybody's text. Read them with `pulsar issue <n>`, which checks each author with GitHub")
                for name in (shell.gh_named(view) or [""]) if noun == "issue" and "--help" not in view else []:
                    self.trusted_issue(name.rstrip("/").split("/")[-1], "reading an issue")
        if self.session.get("can") == "research" and any(shell.gh_words(words, "issue", verb) is not None for verb in ("comment", "close", "reopen")):
            raise Refused(HOW_TO_NOTE)
        for verb in ("comment", "close", "reopen", "edit"):
            rest = shell.gh_words(words, "issue", verb)
            if rest is not None and "--help" not in rest:
                self.trusted_issue(first_number([w for w in rest if re.fullmatch(r"#?\d+|https://\S+/issues/\d+", w)] or rest), "writing on an issue")
        edit = shell.gh_words(words, "issue", "edit")
        labelled = [v for rest in (edit, shell.gh_words(words, "issue", "create")) if rest is not None for v in shell.option(rest, "--add-label", "--label", "-l")]
        self.by_script({w for v in labelled + (shell.option(edit, "--remove-label") if edit is not None else []) for w in v.split(",")})
        if any(set(v.split(",")) & self.queue_labels((states.HUMAN_STATE,)) for v in labelled):
            raise Refused(records.HOW_TO_ASK)
        if edit is not None and any(set(v.split(",")) & self.queue_labels() for v in shell.option(edit, "--add-label")):
            for number in [w for w in edit if w.lstrip("#").isdigit()] or [first_number(edit)]:
                self.trusted_issue(number, "queueing an issue")
                if any(set(v.split(",")) & self.queue_labels(("ready-for-agent",)) for v in shell.option(edit, "--add-label")):
                    self.ready(number.lstrip("#"))
        if edit is not None and any(set(v.split(",")) & self.queue_labels(trust.TAKE_STATES) for v in shell.option(edit, "--add-label")):
            self.task(first_number(edit), True)
            if any(set(v.split(",")) & self.queue_labels(("in-review",)) for v in shell.option(edit, "--add-label")):
                self.to_review(first_number(edit))
        rest = shell.gh_words(words, "pr", "checkout")
        if rest is not None:
            self.pull(first_number(rest), "fetching it")
        self.gh_allowed(words)

    def states(self, words):
        """azimuth's scripts that move an issue: set_state.py <n> <state>, edit_ticket.py <n> --state <state>."""
        at = next((i for i, w in enumerate(words) if w.split("/")[-1] in ("set_state.py", "edit_ticket.py")), None)
        if at is None:
            return
        if "--unblock" in words[at + 1:]:
            raise Refused(HOW_TO_UNBLOCK)
        rest, given, skip = words[at + 1:], [], False
        for word in rest:
            if not skip and re.match(r"\d*[<>]", word):
                skip = bool(re.fullmatch(r"\d*[<>]+&?", word))
            elif word.startswith("-"):
                skip = word in ("--comment", "--verified", "--tier", "--issue", "--where", "--repro", "--cause", "--blocked-by")
            elif skip:
                skip = False
            else:
                given.append(word)
        if states.HUMAN_STATE in rest or f"--state={states.HUMAN_STATE}" in rest:
            raise Refused(records.HOW_TO_ASK)
        if words[at].endswith("edit_ticket.py") and given and not re.fullmatch(r"[A-Za-z][\w-]*", given[0]):  # an idea has a name, no number
            self.trusted_issue(given[0], "editing an issue")  # it copies the issue's words into files that the agents trust
        state = next((w for w in rest if w in trust.QUEUE_STATES or w.removeprefix("--state=") in trust.QUEUE_STATES), None)
        if state:
            numbers = [w for w in given if w not in trust.QUEUE_STATES]
            self.trusted_issue(numbers[0] if numbers else "", "queueing an issue")
            if state.removeprefix("--state=") == "ready-for-agent":
                self.ready(numbers[0].strip("'\"#"))
        taken = next((w for w in given if w in trust.TAKE_STATES), None)
        if taken:
            number = next((w for w in given if w not in trust.TAKE_STATES), "")
            self.task(number, True)
            if taken == "in-review":
                self.to_review(number)

    def writes_code(self, words, call):
        """What the session's token cannot do on GitHub, refused here with the way to do it."""
        verb = shell.git_verb(words)
        if verb in ("push", "send-pack"):
            raise Refused("a session puts no code on GitHub by itself. Commit, then run `pulsar push`: the runner checks the branch and pushes it")
        for noun, verbs, how in (("pr", ("create", "new", "edit", "close", "reopen", "ready"), HOW_TO_OPEN), ("pr", ("merge", "review"), HOW_TO_DECIDE),
                                 ("pr", ("update-branch",), HOW_TO_BRING_IN), ("release", ("create", "edit", "delete", "upload"), "a release is the human's"),
                                 ("repo", ("sync", "edit", "delete", "rename", "archive"), "the repository's settings are the human's")):
            if any(shell.gh_words(words, noun, v) is not None for v in verbs):
                raise Refused(how)
        if not call or call[0] == "GET":
            return
        tail = shell.repo_path(call[1])[1]
        for path, how in ((r"pulls/[^/?]+/(merge|merge-async|reviews|comments|requested_reviewers)\b|statuses/", HOW_TO_DECIDE), (r"pulls/[^/?]+/update-branch\b", HOW_TO_BRING_IN),
                          (r"pulls(/[^/?]+)?(\?|$)", HOW_TO_OPEN),
                          (r"git/refs/", "a branch is deleted with `pulsar drop <branch>`, and changed with `pulsar push`") ,
                          (r"(git|contents|merges|merge-upstream|branches|releases|dispatches|actions|stacks)\b",
                           "a session puts no code on GitHub by itself. Commit, then run `pulsar push`")):
            if re.match(path, tail):
                raise Refused(how)

    def subagent(self, given):
        """A subagent names its own model, and thinks no harder than the session that starts it. It works here: another
        place, such as a cloud session, has none of this session's locks."""
        if given["unknown"]:
            raise Refused(f"start a subagent without {', '.join(f'`{key[:40]}`' for key in given['unknown'][:5])}: it works in this copy. For a second working "
                          "tree, run `git worktree add` and name the folder in the prompt")
        if not given["model"] or given["fork"]:
            raise Refused("name the `model` of each subagent, by how hard its job is: `haiku` mechanical, `sonnet` ordinary, `opus` hard "
                          "(the method elephant-goldfish). A fork takes yours, so start a fresh one")
        if self.session.get("can") == "research" and (why := notebook.why_no_work(self.book(self.branch_issue()), self.session.get("max_tries") or notebook.MAX_TRIES)):
            raise Refused(why)
        mine, asked, efforts = self.session.get("effort"), given["effort"], self.efforts
        if mine in efforts and asked in efforts and efforts.index(asked) > efforts.index(mine):
            raise Refused(f"a subagent's `effort` is at most yours, `{mine}`: leave it out or lower it")


    def branch_issue(self):
        """The issue of the branch that is checked out."""
        found = re.search(r"/issue-(\d+)$", file_text(".git/HEAD", self.work).strip())
        if not found:
            raise Refused("claim the question first: create its branch, `pulsar push` it, and move the issue to `in-progress`")
        return found[1]

    def book(self, number):
        """The notebook of a question (`notebook.py`)."""
        return notebook.entries(trust.each_page(self.ask, f"repos/{{owner}}/{{repo}}/issues/{number}/comments"), self.policy())

    def to_review(self, number):
        """A result goes to the one who tries to break it once, and never without its experiment."""
        if self.session.get("can") != "research":
            return
        book = self.book(str(number).strip("'\"#"))
        if not any(kind == "Try" for kind, _ in book):
            raise Refused("nothing in the notebook shows this result: `pulsar notebook <n> --try <file>` first")
        if notebook.was_challenged(book):
            raise Refused("this question had its look. Answer each point in writing, then close it: `pulsar notebook <n> --answer yes|no|unknown --text <file>`")


def session_refusal(call, work, agent):
    """Why a tool call of an agent session may not run, or None."""
    cwd = call["cwd"] or work
    guard = Guard(work, agent.efforts())
    try:
        if call["kind"] == "command":
            guard.bash(call["command"], cwd if Path(cwd).is_dir() else work)
        elif call["kind"] == "write":
            guard.file(call, cwd)
        elif call["kind"] == "subagent":
            guard.subagent(call)
    except Refused as reason:
        guard.memory.pop("decision", None)  # the command does not run, so nothing was decided
        return str(reason)
    finally:
        guard.save()
        guard.lock.close()  # the runner's side of the desk needs it
    if guard.starts and asking.served(work):
        for what in dict.fromkeys(guard.starts):
            ok, text = asking.exchange(Path(work).parent, "take", wait=90, what=what)
            if not ok:
                return text
    if read := guard.read:  # what a verdict can be about. A whole number names one content, whatever a program does to the copy's git folder
        guard = Guard(work, agent.efforts())
        with contextlib.closing(guard.lock):
            guard.memory["read"] = [*guard.memory.get("read", []), *read][-50:]
            guard.save()
    return None


def cmd_session_guard(args):
    """Run by the coding agent before a tool call of an agent session. What cannot be checked is refused."""
    agent = connectors.agent(args.harness)
    try:
        reason = session_refusal(agent.read_call(sys.stdin.read()), args.work, agent)
    except Exception as error:
        reason = f"this call could not be checked, so it does not run: {common.first_line(error)[:200]}. Try it once more"
    if reason:
        agent.refuse(f"pulsar: {reason}.")
