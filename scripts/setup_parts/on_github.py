"""The gates on GitHub: the labels, the agents' app, the pull request, its merge, and the branch of the agents' work."""
import os
import time

from pulsar_core import github_app, newapp, repositories, rights, states, terminal, trust

from . import repo_files
from .project import BRANCH
from .steps import Stop, last_line

WAIT_SECONDS = float(os.environ.get("PULSAR_SETUP_WAIT") or 12 * 3600)  # for the merge
LOOK_SECONDS = float(os.environ.get("PULSAR_SETUP_LOOK") or 30)


def labels_there(s):
    return {label.get("name") for label in trust.gh_all(s.root, f"repos/{s.owner}/{s.name}/labels")}


def gate_labels(s):
    have = labels_there(s)
    missing = [n for n in s.labels() if n not in have]
    if missing:
        raise Stop("labels are missing: " + ", ".join(missing))
    bucket = bucket_of(s)
    if not bucket or bucket.get("state") == "closed":
        raise Stop(f"the milestone {states.BUCKET} is " + ("closed" if bucket else "missing"))
    return f"{len(s.labels())} labels, and the milestone {states.BUCKET}"


def bucket_of(s):
    return next((m for m in s.api("milestones?state=all&per_page=100") or [] if (m.get("title") or "").lower() == states.BUCKET.lower()), None)


def do_labels(s):
    have = labels_there(s)
    for name in s.labels():
        if name not in have:
            s.api("labels", "POST", {"name": name, "color": "5319e7" if name != "ci" else "0e8a16", "description": "pulsar"})
    bucket = bucket_of(s)
    if not bucket:
        s.api("milestones", "POST", {"title": states.BUCKET, "description": states.ISSUELESS})
    elif bucket.get("state") == "closed":
        s.api(f"milestones/{bucket['number']}", "PATCH", {"state": "open"})


def gate_identity(s):
    if not github_app.has_app(s.repo):
        raise Stop("the agents have no GitHub App yet. `pulsar app` shows the steps: the browser, then your terminal", "you")
    wrong = [f"{item}: {detail}" if detail else item for ok, item, detail in rights.app_checks(s.repo, s.url) if not ok]
    if wrong:
        raise Stop("; ".join(wrong) + ". Then run: pulsar app", "you")
    if not s.installed() and ("identity", "github_app") in repo_files.config_gaps(s, s.config()):
        raise Stop("config.toml does not name the app yet. Run: pulsar setup apply")
    return github_app.app_identity(s.repo)["login"]


def do_identity(s):
    if newapp.app_by_program():
        newapp.make_app(s.repo, s.url)
    if github_app.has_app(s.repo) and not s.installed():
        repo_files.do_files(s)  # config.toml names the app


def uncommitted(s):
    changed = s.branch() == BRANCH and s.git("status", "--porcelain", "-uall", "--", *repo_files.managed(s)).stdout.strip()
    return changed or [p for p in repo_files.managed(s) if s.on_branch(p) is None]


def commit(s):
    repo_files.do_branch(s)
    ignored = s.git("check-ignore", *repo_files.managed(s)).stdout.split()
    if ignored:
        raise Stop(f"git ignores {', '.join(ignored[:3])}, and the agents need it in the repository. Take it out of .gitignore", "you")
    for path in repo_files.SHARED:  # the person's own unsaved change to a shared file never goes into this commit
        before = s.git("show", f"HEAD:{path}")
        old = before.stdout if before.returncode == 0 else None
        if (s.root / path).read_text() != repo_files.shared(s, path, old):
            raise Stop(f"{path} has a change that is not pulsar's. Commit that change on your own branch first", "you")
    s.git("add", "-A", "--", *repo_files.managed(s))
    done = s.git("commit", "-q", "-m", "Set up pulsar", "--", *repo_files.managed(s))
    if done.returncode != 0:
        raise Stop(f"git could not commit: {last_line(done)}")


def remote_sha(s, branch):
    return (s.git("ls-remote", "origin", f"refs/heads/{branch}").stdout.split() or [""])[0]


def on_github(s):
    """Whether the branch of the setup is on GitHub as it is here."""
    return remote_sha(s, BRANCH) == s.git("rev-parse", f"refs/heads/{BRANCH}").stdout.strip()


def setup_pull(s):
    return next(iter(s.api(f"pulls?state=open&head={s.owner}:{BRANCH}&base={s.default()}") or []), None)


def gate_pr(s):
    if s.installed():
        return "merged"
    if uncommitted(s):
        raise Stop("pulsar's files are not committed")
    if not on_github(s):
        raise Stop(f"`{BRANCH}` is not on GitHub as it is here")
    pull = setup_pull(s)
    if not pull:
        raise Stop("no pull request is open")
    return pull.get("html_url") or f"#{pull['number']}"


def do_pr(s):
    if uncommitted(s):
        commit(s)
    if not on_github(s):
        done = s.git("push", "-q", "origin", f"refs/heads/{BRANCH}:refs/heads/{BRANCH}")
        if done.returncode != 0:
            raise Stop(f"git could not push `{BRANCH}`: {last_line(done)}")
    if setup_pull(s):
        return
    last = next(iter(s.api(f"pulls?state=closed&head={s.owner}:{BRANCH}&base={s.default()}") or []), None)
    if last and not last.get("merged_at"):
        raise Stop(f"you closed the pull request {last.get('html_url', '')}. Open it again there to go on", "you")
    s.api("pulls", "POST", {"title": "Set up pulsar", "head": BRANCH, "base": s.default(), "body": (
        "Pulsar's files, made by `pulsar setup`.\n\n"
        "- The agents start only after you merge this.\n"
        "- `.skills/pulsar/config.toml` holds the settings. Change them here before you merge, or later in a pull request.\n"
        "- After the merge, the setup goes on by itself: it protects the branches and makes the timers. "
        "When it does not run any more, run `pulsar setup apply`.")})


def gate_merged(s):
    if not s.installed():
        pull = setup_pull(s)
        raise Stop(f"merge the pull request: {(pull or {}).get('html_url') or 'the one from ' + BRANCH}. Then run: pulsar setup apply", "you")
    return f"on {s.default()}"


def do_merged(s):
    """Wait for the person's merge. It asks GitHub twice a minute, for some hours, then it stops with the next command."""
    pull = setup_pull(s) or {}
    end = time.monotonic() + WAIT_SECONDS
    if pull and WAIT_SECONDS:
        print(f"wait  merge the pull request: {pull.get('html_url')}\n      The setup goes on by itself after it.", flush=True)
        terminal.open_here(pull.get("html_url"))
    while time.monotonic() < end:
        time.sleep(min(LOOK_SECONDS, max(0, end - time.monotonic())))
        s.base = None  # fetched again
        try:
            if s.installed():
                return
            now = s.api(f"pulls/{pull['number']}") if pull else {}
        except (RuntimeError, OSError, SystemExit):
            continue  # the line is down for a moment
        if now.get("state") == "closed" and not now.get("merged_at"):
            raise Stop(f"you closed the pull request {now.get('html_url', '')}. Open it again there, then run: pulsar setup apply", "you")
    s.base = None


def gate_collection(s):
    if not remote_sha(s, repositories.COLLECT):
        raise Stop(f"the branch `{repositories.COLLECT}` is not there yet")
    return repositories.COLLECT


def do_collection(s):
    problem = repositories.follow_default(s.fetch(), repositories.COLLECT)
    if problem:
        raise Stop(problem)
