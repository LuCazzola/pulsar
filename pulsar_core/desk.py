"""The desk: a session asks here for what its own token may not do on GitHub, and the runner does it.

A session's token reads code and writes none, so no command of a session, however it is written,
puts code on GitHub. `pulsar push`, `pull`, `verdict`, `merge` and `drop` leave a request in the
working copy. The runner takes it outside the sandbox, checks it against GitHub and its own clone,
and acts with a token that lives for this one request and that no session can read. A request is
data from the session: nothing in it is run, no link is followed, and no git of the runner opens
the session's repository. Commits come as a git bundle, which the session makes in its sandbox."""
import contextlib
import datetime as dt
import json
import os
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

from . import (
    asking, common, connectors, files, github_app, locks, notebook, pause, reading, records, remote, repositories,
    reviews, session_guard, states, trust, workcopy,
)
from .jobs import asked as jobs
from .locks import Locks

BEGUN_SECONDS = 7 * 86400  # after it, work of another agent that nobody merged and that no pull request has stops nobody
DECISION_SECONDS = 600  # from the command that the guard saw to its request
BUNDLE_BYTES = 300_000_000
WORKFLOWS = ".github/workflows/"
SHA = re.compile(r"[0-9a-f]{40}")


def work_branch_of(agent):
    return f"{repositories.PREFIX}{common.slug(agent)}/"


class Desk:
    """The runner's side for one session."""

    def __init__(self, work, routine, config, held=None, trial=False):
        """`trial`: the login test of `pulsar verify`, and no session that works."""
        self.trial = trial
        self.locks = held or Locks(routine)
        self.work, self.routine, self.config = Path(work), routine, config
        self.can, self.agent = routine.get("can", "code"), routine.get("agent") or routine["id"]
        self.target = routine.get("target", "")
        self.answers = self.work.parent / asking.ANSWERS
        self.answers.mkdir(exist_ok=True)
        self.seen = set(self.names())  # what a session that was cut left behind is not done now
        self.stop = threading.Event()
        self.thread = threading.Thread(target=self.serve, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_):
        """The request that runs is ended first: a push is not left half done."""
        self.stop.set()
        self.thread.join(timeout=remote.WAIT_SECONDS)
        jobs.put_away(self.answers)

    def names(self):
        try:
            return [n[:-5] for n in os.listdir(self.work / common.SCRATCH / asking.ASKS) if re.fullmatch(r"[0-9a-f-]{36}\.json", n)]
        except OSError:
            return []

    def serve(self):
        while not self.stop.wait(0.15):
            self.locks.renew()
            for name in sorted(set(self.names()) - self.seen):
                self.seen.add(name)
                ok, text = self.answer(name)
                try:
                    files.write_whole(self.answers / f"{name}.json", json.dumps({"ok": ok, "text": text}))
                except (OSError, ValueError) as error:  # a full disk ends no later request, nor the locks' signs
                    print(f"{self.routine['id']}: an answer could not be written: {common.first_line(error)}", file=sys.stderr)

    def answer(self, name):
        """(done, one text) of a request. Whatever goes wrong is an answer: a doubt does nothing."""
        try:
            given = json.loads(repositories.plain_file(self.work, f"{common.SCRATCH}/{asking.ASKS}/{name}.json", 1_000_000) or b"")
            if any("\ud800" <= sign <= "\udfff" for sign in json.dumps(given, ensure_ascii=False)):
                raise remote.No("a word of this request holds half a sign, which no file can keep. Write it as plain text")
            if given["do"] == "jobs" and not self.trial:  # it asks nothing of GitHub, so it works in a pause too
                return True, jobs.look(self, given)
            act = {"push": self.push, "pull": self.pull, "verdict": self.verdict, "merge": self.merge, "drop": self.drop,
                   "comment": self.comment, "take": self.take, "held": self.held, "log": self.log, "job": self.job,
                   "challenge": self.challenge}[given["do"]]
            if (self.can == "challenge") != (given["do"] == "challenge") and given["do"] not in ("take", "held", "log"):
                raise remote.No("a `challenge` session writes one thing: its points, with `pulsar challenge <n> --text <file>`" if self.can == "challenge" else "only a `challenge` session does this")
            if pause.on(self.routine["repo"]) and not self.asked_for(given):
                raise remote.No("pulsar is paused here, so nothing goes to GitHub: commit, write your report and end")
            base = repositories.base_clone(self.routine["repo"], self.routine["url"])
            with remote.Hands(self.routine) as hands:
                return True, act(given, name, base, hands)
        except (remote.No, session_guard.Refused) as why:
            return False, str(why)
        except subprocess.TimeoutExpired:
            return False, "GitHub did not answer in time. Look at GitHub, then try again"
        except SystemExit as stop:
            return False, str(stop.code).removeprefix("pulsar: ")
        except Exception as error:  # noqa: BLE001 - told to the session, and nothing was assumed
            return False, f"it was not done: {common.first_line(error)[:300]}"

    def asked_for(self, given):
        """`pulsar review <n>` works in the person's own pause: the verdict and comments of that pull request, and what
        only reads or holds a lock. No merge: that waits for the end of the pause. The login test of `pulsar verify` works
        in each pause: it asks what others hold, and for one push that is a dry run and names no commit."""
        if self.trial:
            return given["do"] == "held" or given["do"] == "push" and given.get("dry") is True and given.get("sha") == ""
        number = self.routine.get("asked_for")
        return bool(number) and not pause.why(self.routine["repo"]) and (
            given["do"] in ("take", "held", "log") or given["do"] in ("verdict", "comment") and str(given.get("number")) == str(number))

    # -- what each request must be

    def role(self, *cans):
        if self.can not in cans:
            raise remote.No(f"a `{self.can}` session does not do this: it is for {' and '.join(f'`{c}`' for c in cans)} sessions")

    @contextlib.contextmanager
    def guard(self):
        """The session guard's rules and memory, held as for a tool call."""
        guard = session_guard.Guard(self.work)
        try:
            yield guard
        finally:
            guard.save()
            guard.lock.close()

    def decided(self, act, given):
        """A decision counts only when the model itself typed it: the session guard, which runs outside the
        sandbox, noted that very command. The code under review runs in the same sandbox as the reviewer's
        commands and can leave a request here too, so a request alone decides nothing."""
        with self.guard() as guard:
            noted, read = guard.memory.pop("decision", None) or {}, guard.memory.get("read", [])
        if type(given["number"]) is not int or noted.get("act") != act or noted.get("number") != given["number"] \
                or act == "verdict" and noted.get("approve") is not given["approve"] \
                or not 0 <= time.time() - noted.get("at", 0) <= DECISION_SECONDS:
            raise remote.No(f"nobody typed this decision. Write `pulsar {act} {given['number']} ...` as a command of its own, not in a script")
        return read

    def shut(self, base):
        """The branches that no request changes, whatever they are called."""
        return {repositories.default_branch(base), self.target, repositories.COLLECT, *reviews.merge_policy(base)["owner_branches"]}

    def own_branch(self, branch, base):
        """A work branch of this very agent, by its whole name."""
        mine = work_branch_of(self.agent)
        if not isinstance(branch, str) or not re.fullmatch(re.escape(mine) + r"[A-Za-z0-9_][\w.-]*", branch, re.A) \
                or ".." in branch or branch.endswith((".lock", ".")) or branch in self.shut(base):
            raise remote.No(f"you push only to your own work branches, `{mine}<name>`, not to `{str(branch)[:100]}`. "
                     f"Make one: `git switch -c {mine}issue-<n>`")
        return branch

    def protected(self, folder, sha, base):
        """The files that a commit changes, and those of them that only a person changes. The rules come
        from the accepted commit. A file that is as it is on the default or the target branch is no change."""
        main = remote.tip(folder, repositories.default_branch(base))
        fork = remote.git(folder, "merge-base", "--all", main, sha, check=False)
        if fork.returncode != 0:
            raise remote.No("this branch has no commit in common with the default branch. Start it from your target branch")

        def differs(start):
            return set(filter(None, remote.git(folder, "diff", "--name-only", "--no-renames", "--no-ext-diff", "-z", start, sha).split("\0")))
        # Two branches that were merged crosswise have several commits in common: a change since any of them counts.
        changed = set.union(*map(differs, fork.stdout.split()))
        for start in filter(None, [main, self.target and remote.tip(folder, self.target)]):
            changed &= differs(start)
        rules = workcopy.guard_lists(self.config)
        rules += [f for a in connectors.AGENTS.values() for f in a.started_files]
        return changed, sorted(f for f in changed if any(common.path_matches(f, r) for r in rules))

    def not_ours(self, folder, sha):
        """The first new commit that names another address than the agents' app, or "". A commit of somebody else that
        a rebase or a cherry-pick made again keeps its author and the time, so it is on GitHub too."""
        def named(*which):
            return [line.split("\0") for line in remote.git(folder, "log", "--format=%h%x00%ce%x00%ae%x00%at", *which).splitlines()]
        ours = github_app.app_identity(self.routine["repo"])["email"]
        odd = [commit for commit in named(sha, "--not", "--remotes=origin") if commit[1:3] != [ours, ours]]
        there = {tuple(commit[2:]) for commit in named("--remotes=origin")} if odd else set()
        return next((commit[0] for commit in odd if commit[1] != ours or tuple(commit[2:]) not in there), "")

    # -- the requests

    def take(self, given, name, base, hands):
        """The lock of what the session starts on: an issue, or a pull request by its number, its branch or a commit of it.
        A reviewer checks out a commit by its whole number: a branch in the working copy can be old, and the code
        under review can move it."""
        wanted, pull = str(given["what"]), None
        if self.can == "review":
            pull = next((p for p in ours(hands.every("/pulls?state=open"), base)
                         if wanted in (str(p["number"]), p["head"]["ref"]) or len(wanted) > 6 and p["head"]["sha"].startswith(wanted)), None)
            if pull and not re.fullmatch(r"\d{1,9}|[0-9a-f]{40}", wanted):
                raise remote.No(f"check #{pull['number']} out by its commit, so that your verdict is about what you read: git fetch origin && git checkout --detach {pull['head']['sha']}")
            wanted = pull["number"] if pull else ""
        if re.fullmatch(r"\d{1,9}", str(wanted)):
            if self.can in github_app.WRITERS:
                self.not_begun(base, hands, wanted)
            self.locks.take(f"{'pull' if self.can == 'review' else 'issue'}-{wanted}", hands)
        return ""

    def begun(self, base):
        """{issue: [(branch, commit)]}: work of the project's other agents that is on GitHub and not in the target
        yet. A lock ends with its session, and the label can still say that the issue is free."""
        found, into = {}, [t for t in (self.target and remote.tip(base, self.target), remote.tip(base, repositories.default_branch(base))) if t]
        for line in remote.git(base, "for-each-ref", "--format=%(objectname) %(committerdate:unix) %(refname:lstrip=3)", f"refs/remotes/origin/{repositories.PREFIX}").splitlines():
            sha, when, branch = line.split(" ", 2)
            issue = re.fullmatch(re.escape(repositories.PREFIX) + r"[\w.-]+/issue-(\d+)", branch)
            if issue and not branch.startswith(work_branch_of(self.agent)) and time.time() - int(when) < BEGUN_SECONDS \
                    and remote.git(base, "rev-list", "--max-count=1", sha, "--not", *into):
                found.setdefault(issue.group(1), []).append((branch, sha))
        return found

    def not_begun(self, base, hands, issue):
        """Refuse an issue that another agent has under way. Its branch stays that agent's: it goes on with it."""
        there = self.begun(base).get(str(issue), [])
        opened = ours(hands.every("/pulls?state=open"), base)
        there += [(p["head"]["ref"], p["head"]["sha"]) for p in opened if re.fullmatch(re.escape(repositories.PREFIX) + rf"[\w.-]+/issue-{int(issue)}", p["head"]["ref"])
                  and not p["head"]["ref"].startswith(work_branch_of(self.agent))]
        for branch, sha in there:
            if any(p["head"]["ref"] == branch for p in opened) or not finished(hands, base, branch, sha, self.target):
                raise remote.No(f"#{issue} is under way: the {branch.split('/')[-2]} has work for it on `{branch}`. Take the next one")

    def held(self, given, name, base, hands):
        """What other agents work on, here and on other computers: `pulsar issues` and `pulsar pulls` leave it out."""
        begun = {f"issue-{n}": work[0][0] for n, work in self.begun(base).items()} if self.can in github_app.WRITERS else {}
        return json.dumps({**begun, **self.locks.held(hands)})

    def log(self, given, name, base, hands):
        """The end of the log of each failed job of a run. The log lies on another host, which no session reaches."""
        if type(given["run"]) is not int:
            raise remote.No("name the run by its id: `pulsar runs` lists them")
        run = hands.api(f"/actions/runs/{given['run']}")
        if not reading.own_run(run, trust.policy_of(base)):
            raise remote.No("this run is of a fork or another repository, so its log is anybody's text: leave it")
        jobs = [j for j in hands.api(f"/actions/runs/{given['run']}/jobs?per_page=100").get("jobs", []) if j.get("conclusion") in ("failure", "timed_out")]
        out = []
        for job in jobs[:5]:
            text = github_app.github_file(f"/repos/{hands.owner}/{hands.name}/actions/jobs/{int(job['id'])}/logs", hands.token, 20_000_000)
            lines = [re.sub(r"^\S+Z ", "", line)[:400] for line in re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", text).splitlines()]
            out += [f"=== {job.get('name')}: {job.get('conclusion')}", *lines[-150:]]
        return "\n".join(out) or f"no job of this run failed: it is {run.get('conclusion') or run.get('status')}"

    def push(self, given, name, base, hands):
        self.role(*github_app.WRITERS)
        branch, sha, was = self.own_branch(given["branch"], base), str(given["sha"]), str(given["was"])
        if not sha and given["dry"]:
            sha = remote.tip(base, repositories.default_branch(base))
        if not SHA.fullmatch(sha) or was and not SHA.fullmatch(was):
            raise remote.No("a push names whole commit ids")
        with remote.tray(base) as folder:
            if given["new"]:
                data = repositories.plain_file(self.work, f"{common.SCRATCH}/{asking.ASKS}/{name}.bundle", BUNDLE_BYTES)
                if data is None:
                    raise remote.No(f"the commits did not arrive, or they are larger than {BUNDLE_BYTES // 1_000_000} MB. Take large files out of them")
                (folder / "in.bundle").write_bytes(data)
                # Git before 2.46 does not check the objects of a bundle that it fetches, so its pack is checked here.
                checked = remote.git(folder, "index-pack", "--stdin", "--fix-thin", "--fsck-objects", check=False, data=data.partition(b"\n\n")[2])
                if checked.returncode != 0:
                    raise remote.No("the commits cannot be taken: " + common.last_line(checked.stderr, "no reason given"))
                got = remote.git(folder, "fetch", "-q", "--no-tags", str(folder / "in.bundle"), "refs/pulsar/push:refs/pulsar/new", check=False)
                if got.returncode != 0:
                    raise remote.No("the commits cannot be taken: " + common.last_line(got.stderr, "no reason given")
                             + ". Run `git fetch origin`, then try again")
                if remote.git(folder, "rev-parse", "refs/pulsar/new") != sha:
                    raise remote.No("the commits that arrived are not the one that was named")
            elif remote.git(folder, "cat-file", "-t", sha, check=False).stdout.strip() != "commit":
                raise remote.No("GitHub does not have this commit. Run `git fetch origin`, then try again")
            if name := self.not_ours(folder, sha):
                raise remote.No(f"commit {name} names somebody else as who made it. Commit with the name and the address that the session has: "
                         "`git rebase --exec 'git commit --amend --no-edit --reset-author' <the commit before it>`")
            if remote.tip(folder, branch) != was:
                raise remote.No(f"`{branch}` exists already: another session has this task. Take the next one" if not was else
                         f"`{branch}` changed on GitHub since you read it. Run `git fetch origin`, and bring its commits into yours")
            if was and not given["force"] and remote.git(folder, "merge-base", "--is-ancestor", was, sha, check=False).returncode != 0:
                raise remote.No("this push would drop commits that are on GitHub. After a rebase of your own branch, use `pulsar push --force`")
            touched = self.protected(folder, sha, base)[1]
            if touched:
                raise remote.No("this branch changes protected files, which only the human changes: " + ", ".join(touched[:8])
                         + ". Take that change out: `git checkout origin/HEAD -- <file>`, then commit. To propose it, ask with `pulsar ask`")
            issue = re.search(r"/issue-(\d+)", branch)
            if issue and not given["dry"]:
                self.claim(issue.group(1), base, hands, "claiming an issue")
            hands.push(folder, f"{sha}:refs/heads/{branch}", was, given["dry"])
        return f"{branch} could go to GitHub" if given["dry"] else f"{branch} is at {sha[:10]} on GitHub"

    def pull(self, given, name, base, hands):
        """Open the pull request of a pushed branch, into the target, or give an open one its new text."""
        self.role("code")
        branch, title, body = self.own_branch(given["branch"], base), " ".join(str(given["title"]).split()), str(given["body"]).strip()
        if not self.target or self.target == repositories.default_branch(base):
            raise remote.No("this session has no target branch of the agents, so it opens no pull request")
        sha = remote.tip(base, branch)
        if not sha:
            raise remote.No(f"`{branch}` is not on GitHub: `pulsar push` first")
        records.refuse_mention(f"{title}\n{body}")
        issue = re.search(r"/issue-(\d+)", branch)
        if issue:
            named = re.findall(r"\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?) #(\d+)", body, re.I)
            if not re.match(rf"Fixes #{issue.group(1)}: \S", body) or set(named) != {issue.group(1)}:
                raise remote.No(f"one pull request is for one issue. The text starts with `Fixes #{issue.group(1)}: <what fixed it>`, and closes no other issue")
        with self.guard() as guard:
            guard.pull_body(body, body)
        with remote.tray(base) as folder:
            changed, touched = self.protected(folder, sha, base)
        if touched:
            raise remote.No("this branch changes protected files: " + ", ".join(touched[:8]))
        if not changed:
            raise remote.No("this branch changes nothing yet")
        ci = {f for f in changed if f.startswith(WORKFLOWS)}
        if ci and ci != changed:
            raise remote.No(f"a change of the CI goes alone in its own pull request. Take {', '.join(sorted(ci)[:5])} out of this one")
        opened = [p for p in ours(hands.every("/pulls?state=open"), base) if p["head"]["ref"] == branch and p["base"]["ref"] == self.target]
        if opened:
            hands.api(f"/pulls/{opened[0]['number']}", "PATCH", {"title": title, "body": body})
            made = opened[0]
        else:
            made = hands.api("/pulls", "POST", {"title": title, "body": body, "head": branch, "base": self.target})
        if ci:
            hands.api(f"/issues/{made['number']}/labels", "POST", {"labels": ["ci"]})
        if issue:
            with self.guard() as guard:
                guard.memory.setdefault("pulls", {})[str(made["number"])] = issue.group(1)
        return f"#{made['number']} {'has the new text' if opened else 'is open'}: {made.get('html_url', '')}"

    def reviewed(self, given, hands, doing):
        """The pull request that a reviewer names, when it is one that the reviewer decides."""
        self.role("review")
        if type(given["number"]) is not int:
            raise remote.No("name the pull request by its number")
        pull = hands.api(f"/pulls/{given['number']}")
        if pull.get("state") != "open":
            raise remote.No(f"#{given['number']} is not open")
        with self.guard() as guard:
            guard.own_pull(pull, doing)
        self.locks.take(f"pull-{given['number']}", hands)
        return pull

    def verdict(self, given, name, base, hands):
        """The reviewer's decision, whole: the comment, the status on the commit that was read, and then
        the merge, or the issue back to the builder."""
        self.role("review")
        read = self.decided("verdict", given)
        pull, number = self.reviewed(given, hands, "posting its status"), given["number"]
        # Nothing of the working copy counts here, because the code under review runs there too. `read` are the
        # commits that the reviewer's own commands named, kept by the session guard where no session writes.
        sha = pull["head"]["sha"]
        if sha not in read or given.get("sha") and not sha.startswith(str(given["sha"]).lower()):
            raise remote.No(f"#{number} is at {sha[:10]}, and you did not check that commit out in this session. "
                     f"Run `git fetch origin && git checkout --detach {sha}`, read that, then decide")
        if not str(given["body"]).strip():
            raise remote.No("say in the text what you checked, or what must change")
        records.refuse_mention(given["body"])
        with self.guard() as guard:  # a status is the commit's, so it counts for each pull request with this head
            for other in ours(hands.api(f"/commits/{sha}/pulls"), base):
                if other.get("state") == "open" and other["head"]["sha"] == sha:
                    guard.own_pull(other, "posting its status")
        rules = reviews.merge_rules(self.routine, base, hands)
        agents = trust.pull_kind(pull, rules["policy"]) == "agent"
        if given["approve"]:
            checks = reviews.checks_of(hands.api, sha)
            if checks in ("failure", "pending") or checks == "none" and rules["runs_checks"]:
                raise remote.No({"failure": f"a check of #{number} failed: send it back", "pending": f"the checks of #{number} still run: ask again in 5 minutes",
                          "none": f"no check ran on #{number}, and `[ci] runs_checks` is true: leave it to the next review session"}[checks])
            if agents:
                with remote.tray(base) as folder:
                    touched = self.protected(folder, sha, base)[1]
                if touched:
                    raise remote.No(f"#{number} changes protected files ({', '.join(touched[:5])}), which no agent does: send it back")
        with self.guard() as guard:
            note = guard.session
        hands.api(f"/issues/{number}/comments", "POST", {"body": records.record_text(note, "", "", "", given["body"], dt.datetime.now())})
        hands.api(f"/statuses/{sha}", "POST", {"state": "success" if given["approve"] else "failure", "context": states.REVIEW,
                                              "description": reviews.approval(number, pull["base"]["ref"]) if given["approve"] else "The reviewer sent it back"})
        if given["approve"]:
            if pause.on(self.routine["repo"]):
                return f"#{number} is approved. Pulsar is paused, so nothing merges now"
            line = reviews.merge_one(rules, number)[1] if pull["base"]["ref"] == self.target else ""
            return line or f"#{number} is approved, and waits for the human to merge it"
        issue = re.search(r"/issue-(\d+)", pull["head"]["ref"])
        if agents and issue:
            states.move_issue(hands, note.get("labels", {}), issue.group(1), "changes-requested")
        return f"#{number} is sent back"

    def challenge(self, given, name, base, hands):
        """What an agent found against a result, once for each question, and the way back to the one who answers it."""
        self.decided("challenge", given)
        number, text = given["number"], str(given["body"]).strip()
        if type(number) is not int or not text:
            raise remote.No("name the issue by its number, and say what you did to break its result")
        if weak := notebook.points_faults(text):
            raise remote.No(f"each point needs a number or a run, or it is an opinion: {'; '.join(weak[:3])}")
        records.refuse_mention(text)
        with self.guard() as guard:
            guard.trusted_issue(number, "writing on an issue")
            note, policy = guard.session, guard.policy()
        found = [label["name"] for label in hands.api(f"/issues/{number}").get("labels", [])]
        if note.get("labels", {}).get("in-review", "in-review") not in found or note.get("mark") and note["mark"] not in found:
            raise remote.No(f"#{number} is no result that waits for you: `pulsar issues` lists those in `in-review`")
        if notebook.was_challenged(notebook.entries(hands.every(f"/issues/{number}/comments"), policy)):
            raise remote.No(f"#{number} has its points already, and they are written once for each question")
        self.locks.take(f"issue-{number}", hands)
        hands.api(f"/issues/{number}/comments", "POST", {"body": records.record_text(note, "", "", "", f"### {records.KINDS[2]}\n\n{text}", dt.datetime.now())})
        states.move_issue(hands, note.get("labels", {}), number, "changes-requested")
        return f"your points are on #{number}, and its author answers them"

    def merge(self, given, name, base, hands):
        """Merge what the reviewer approved, at the approved commit."""
        self.role("review")
        self.decided("merge", given)
        self.reviewed(given, hands, "merging it")
        state, line = reviews.merge_one(reviews.merge_rules(self.routine, base, hands), given["number"])
        if state != "merged":
            raise remote.No(line or f"#{given['number']} is not merged: its last commit has no approval of the reviewer (`pulsar verdict` gives it), or the human merges it")
        return line

    def drop(self, given, name, base, hands):
        """Delete a work branch: this agent's own, or one that is finished or was never used."""
        branch = given["branch"]
        if not isinstance(branch, str) or not re.fullmatch(re.escape(repositories.PREFIX) + r"[\w.-]+/[\w.-]+", branch, re.A) or branch in self.shut(base):
            raise remote.No(f"only a work branch, `{repositories.PREFIX}<agent>/<name>`, can be deleted")
        now = remote.tip(base, branch)
        if not now:
            return f"{branch} is not on GitHub"
        if not (self.can in github_app.WRITERS and branch.startswith(work_branch_of(self.agent))) and not finished(hands, base, branch, now, self.target):
            raise remote.No(f"`{branch}` has work that is merged nowhere, or somebody touched its issue in the last hour. Leave it")
        remote.delete_branch(hands, base, branch, now)
        return f"{branch} is deleted"

    def comment(self, given, name, base, hands):
        body = str(given["body"])
        if type(given["number"]) is not int or not trust.RECORD_LINE.match(body):
            raise remote.No("a comment starts with the header line: `pulsar record` writes it")
        records.refuse_mention(body)
        pull = hands.api(f"/pulls/{given['number']}")
        with self.guard() as guard:
            guard.own_pull(pull, "fetching it")  # any pull request but a stranger's
        hands.api(f"/issues/{given['number']}/comments", "POST", {"body": body})
        return f"commented on #{given['number']}"

    def job(self, given, name, base, hands):
        """A long command for a place that the person connected. The session gets no way to that place."""
        self.role(*github_app.WRITERS)
        return jobs.start(self, given, base, hands, work_branch_of(self.agent))

    def claim(self, issue, base, hands, doing):
        """An issue that this session may change: free or its own, of a trusted person, and within `max_tasks`."""
        self.not_begun(base, hands, issue)
        self.locks.take(f"issue-{issue}", hands)
        with self.guard() as guard:
            guard.trusted_issue(issue, doing)
            guard.task(issue, False)


def ours(pulls, base):
    """Those that somebody trusted opened from a branch of this repository. A stranger's fork can use the name of
    any branch, and a stranger can open one from any branch that is there."""
    policy = trust.policy_of(base) if pulls else {}
    return [p for p in pulls or [] if trust.pull_kind(p, policy) not in trust.STRANGERS]


def finished(hands, base, branch, sha, target):
    """Whether nothing is lost with a branch: its pull request ended at this very commit, and somebody trusted opened
    it, or it has no commit of its own and nobody touched its issue for an hour."""
    pulls = [p for p in ours(hands.api(f"/pulls?state=all&head={hands.owner}:{branch}&per_page=100"), base) if p["head"]["ref"] == branch]
    if any(p.get("state") == "open" for p in pulls):
        return False
    if any(p["head"]["sha"] == sha for p in pulls):
        return True
    tips = [t for t in (remote.tip(base, b) for b in {target, repositories.default_branch(base)} if b) if t]
    issue = re.search(r"/issue-(\d+)", branch)
    if remote.git(base, "rev-list", "--count", sha, "--not", *tips) != "0" or not issue:
        return False
    touched = dt.datetime.fromisoformat(hands.api(f"/issues/{issue.group(1)}")["updated_at"].replace("Z", "+00:00"))
    return dt.datetime.now(dt.timezone.utc) - touched > dt.timedelta(hours=1)


def sweep(routine):
    """After a pass: delete each work branch whose pull request ended. No session has to remember it."""
    if not common.github_name(routine["url"])[0] or pause.on(routine["repo"]):
        return []
    lines = []
    try:
        base = repositories.base_clone(routine["repo"], routine["url"])
        with remote.Hands(routine) as hands:
            locks.sweep(routine["repo"], hands)
        tips = dict(line.split(" ") for line in remote.git(base, "for-each-ref", "--format=%(refname:lstrip=3) %(objectname)", f"refs/remotes/origin/{repositories.PREFIX}").splitlines())
        work = {b: s for b, s in tips.items() if "/" in b.removeprefix(repositories.PREFIX) and b not in reviews.merge_policy(base)["owner_branches"]}
        if not work:
            return []
        with remote.Hands(routine) as hands:
            ended = {(p["head"]["ref"], p["head"]["sha"]) for p in ours(hands.api("/pulls?state=closed&sort=updated&direction=desc&per_page=100"), base)}
            opened = {p["head"]["ref"] for p in ours(hands.every("/pulls?state=open"), base)}
            for branch, sha in work.items():
                if (branch, sha) in ended and branch not in opened:
                    remote.delete_branch(hands, base, branch, sha)
                    lines.append(f"{branch} deleted: its pull request ended")
    except (remote.No, github_app.AppError, *remote.FAULTS) as error:
        lines.append(f"leftover branches were not looked at: {common.first_line(error)[:160]}")
    return lines


def lock_line(branch, protected, writes):
    """(ok, item, detail) for one branch: whose lock keeps a session from changing it."""
    locks = (["GitHub's branch protection"] if protected else []) + (["pulsar's: no session token writes code"] if writes is False else [])
    return (bool(locks), f"a lock on {branch}", " and ".join(locks) or
            "none. GitHub does not protect it, and nothing shows that a session's token cannot write code: `pulsar app` checks the app")
