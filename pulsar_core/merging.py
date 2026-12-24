"""The way of approved work into the collection branch, its pull request for the owner, and `pulsar approve`."""
import os
import urllib.parse
from pathlib import Path

from . import common, github_app, pause, repositories, reviews, routines, states, trust, workcopy
from .remote import Hands


def unvouched(base, target, head):
    """Why the owner's word is needed before `head` of `target` merges into the default branch, or "".
    It is not when no protected file differs and each commit of `target` since then is one of three:
    the merge of a pull request that the reviewer approved, a merge of the default branch that holds what
    git itself makes of it, or the owner's own push. GitHub's record says who pushed, never the author line."""
    theirs, policy = f"refs/remotes/origin/{repositories.default_branch(base)}", trust.policy_of(base)
    if not policy["app"]:
        return "`[identity] github_app` in config.toml names no app, so GitHub cannot tell the agents' work from yours"
    every = lambda path: trust.gh_all(base, "repos/{owner}/{repo}" + path)  # noqa: E731
    forks = repositories.git_try(base, "merge-base", "--all", theirs, head)  # several, when the two were merged crosswise
    diffs = [repositories.git_try(base, "diff", "--name-only", "--no-renames", "--no-ext-diff", "-z", start, head) for start in (theirs, *forks.stdout.split())]
    listed = repositories.git_try(base, "rev-list", "--first-parent", f"{theirs}..{head}")
    if forks.returncode or listed.returncode or any(d.returncode for d in diffs):
        return "this computer does not have its last commit yet"
    config = repositories.config_of(base)
    rules = workcopy.guard_lists(repositories.read_at_default(base, ".skills/pulsar/hooks/guard.py") or "", config)
    here, *since = [set(filter(None, d.stdout.split("\0"))) for d in diffs]
    touched = sorted(f for f in here & set.union(*since) if any(common.path_matches(f, r) for r in rules))
    if touched:
        return f"it changes the protected file {touched[0]}"
    pulls = {p["merge_commit_sha"]: p for p in every(f"/pulls?state=closed&base={target}") if p.get("merged_at")}
    pushes = repositories.gh(base, f"repos/{{owner}}/{{repo}}/activity?ref=refs/heads/{target}&activity_type=push&actor={policy['owner']['login']}&per_page=100") or []
    pushed = {sha for e in pushes if trust.standing(e.get("actor"), policy) == "owner"
              for sha in repositories.git_try(base, "rev-list", "--first-parent", f"{e['before']}..{e['after']}").stdout.split()}
    for sha in listed.stdout.split():
        ours, *brought = repositories.git_try(base, "rev-parse", f"{sha}^@").stdout.split() or [""]
        if len(brought) == 1 and repositories.git_try(base, "merge-base", "--is-ancestor", brought[0], theirs).returncode == 0:
            made = repositories.git_try(base, "merge-tree", "--write-tree", ours, brought[0])
            if made.returncode == 0 and made.stdout.strip() == repositories.git_try(base, "rev-parse", f"{sha}^{{tree}}").stdout.strip():
                continue
        by = None if brought else pulls.get(sha)  # `merge_one` squashes: a merge commit holds more than was reviewed
        if sha not in pushed and not (by and trust.pull_kind(by, policy) == "agent" and reviews.reviewed(every, by["head"]["sha"], policy, by["number"], target)):
            return f"the reviewer did not approve commit {sha[:7]}"
    return ""


def vouch(base, pull):
    """Post `pulsar/review` on the head of the agents' collected work when each part of it is approved
    already and no check failed, so the owner only presses Merge. Returns why not, or ""."""
    sha, target = pull["head"]["sha"], pull["head"]["ref"]
    policy = trust.policy_of(base)
    review, checks = reviews.review_of(base, sha, policy)
    if review == "success":  # a status is not believed for its state: the record is looked at each time
        return "" if reviews.owner_approved(lambda path: trust.gh_all(base, "repos/{owner}/{repo}" + path), sha, policy) else unvouched(base, target, sha)
    why = "pulsar is paused" if pause.on(base.parent.name) else "the review refused it" if review == "failure" else f"its checks: {checks}" if checks in ("failure", "pending") else unvouched(base, pull["head"]["ref"], sha)
    if not why:
        repositories.gh(base, f"repos/{{owner}}/{{repo}}/statuses/{sha}", "POST",
           {"state": "success", "context": states.REVIEW, "description": "The reviewer approved each change in it"})
    return why


def open_collection_pulls(repo):
    """Keep one pull request open for each collection branch that is ahead of the default
    branch. The owner merges it: nothing reaches the default branch another way."""
    routines_here = [r for r in routines.all_routines(repo) if r.get("constellation") and repositories.collection(r.get("target", ""))]
    if not routines_here or pause.on(repo):
        return
    try:
        base = repositories.base_clone(repo, routines_here[0]["url"])
        default, policy = repositories.default_branch(base), trust.policy_of(base)
        if not policy["me"]:
            return  # it is not known which of them the runner opened
        for target in sorted({r["target"] for r in routines_here}):
            ahead = repositories.git_try(base, "rev-list", "--count", f"refs/remotes/origin/{default}..refs/remotes/origin/{target}").stdout.strip()
            if not ahead.isdigit() or int(ahead) == 0:
                continue
            owner = repositories.gh(base, "repos/{owner}/{repo}")["owner"]["login"]
            opened = repositories.gh(base, f"repos/{{owner}}/{{repo}}/pulls?state=open&head={owner}:{target}&base={default}")
            for theirs in [p for p in opened if trust.pull_kind(p, policy) != "collection"]:
                # GitHub allows one for two branches. Somebody else's would carry the runner's word, and its text is theirs.
                repositories.gh(base, f"repos/{{owner}}/{{repo}}/pulls/{theirs['number']}", "PATCH", {"state": "closed"})
                opened.remove(theirs)
            vouch(base, opened[0] if opened else repositories.gh(base, "repos/{owner}/{repo}/pulls", "POST", {
                "title": f"Agents' work: {target} into {default}", "head": target, "base": default,
                "body": (f"The work the agents merged into `{target}` and that `{default}` does not have yet. "
                         "Pulsar's reviewer approved each change on its own pull request.\n\n"
                         "This pull request is yours. Merge it with a merge commit, so the two branches keep one history. "
                         "It stays open and grows until you do. The control page says when GitHub needs "
                         "your approval first: `pulsar approve <this number>`.")}))
    except (*common.GH_FAULTS, SystemExit):
        pass  # the next pass tries again; a pass does not fail for it


def merge_approved(routine):
    """Merge what the reviewer approved and GitHub did not merge then (a wrong protection, an
    outage): no reviewer looks at an approved head again. No model takes part. It
    goes out as the app, so GitHub's protection holds for it. Returns one line for each pull
    request it touched."""
    repo, target = routine["repo"], routine.get("target", "")
    if not common.github_name(routine["url"])[0] or not target or pause.on(repo):
        return []
    lines, base = [], common.STATE / "repos" / repo / "base"
    try:
        with Hands(routine) as hands:
            rules = reviews.merge_rules(routine, base, hands)
            for listed in [p for p in hands.every("/pulls?state=open") if (p.get("base") or {}).get("ref") == target]:
                number = listed.get("number")
                try:
                    lines += filter(None, [reviews.merge_one(rules, number)[1]])
                except (github_app.AppError, RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
                    lines.append(f"#{number} is approved or could be, and did not merge: {common.first_line(error)[:200]}. "
                                 "`pulsar doctor` checks the branch protection")
    except (github_app.AppError, RuntimeError, ValueError, OSError, KeyError, TypeError, SystemExit) as error:
        return lines + [f"approved pull requests were not looked at: {common.first_line(error)[:160]}"]
    return lines


def cmd_waiting(args):
    """The pull requests nothing but a person or the reviewer can move. With the repository
    paused, the reviewer does not run: `pulsar review <pr>` reviews one all the same."""
    repo = args.repo or routines.repo_here()
    routines_here = routines.all_routines(repo)
    if not routines_here:
        common.die(f"no routines for '{repo}'")
    base = repositories.base_clone(repo, routines_here[0]["url"])
    policy = reviews.pull_policy(base)
    pulls = [reviews.pull_state(base, p, policy) for p in repositories.gh(base, "repos/{owner}/{repo}/pulls?state=open&per_page=100")]
    pulls = reviews.owner_marks(base, pulls)
    waiting = [p for p in pulls if p["waits"]]
    for pull in waiting:
        what = "the reviewer" if pull["waits"] == "review" else "you, to merge it"
        print(f"#{pull['number']:<5} waits for {what:18} {pull['title'][:60]}  {pull['html_url']}")
    for pull in pulls:
        if pull["kind"] in trust.STRANGERS:
            print(f"#{pull['number']:<5} {trust.STRANGERS[pull['kind']]}: pulsar leaves it alone, you decide  {pull['html_url']}")
    if not waiting:
        print("no pull request waits")
    elif pause.on(repo) and any(p["waits"] == "review" for p in waiting):
        print(f"{repo} is paused, so the reviewer does not run and these cannot merge: "
              "`pulsar review <pr>` reviews one now, `pulsar resume` starts the agents again")


def cmd_approve(args):
    """The owner's own approval: the status that lets a pull request merge, posted by the owner
    and saying so. For when no reviewer can run (a pause, an update in progress) or the owner
    has read the change."""
    if os.environ.get("PULSAR_CAN"):
        common.die("`pulsar approve` is the owner's command; an agent session does not approve")
    try:
        pull = repositories.gh(Path.cwd(), f"repos/{{owner}}/{{repo}}/pulls/{args.pr}")
        sha, ref = pull["head"]["sha"], pull["head"]["ref"]
        if args.commit and (len(args.commit) < 7 or not sha.startswith(args.commit.lower())):
            common.die(f"nothing was approved: #{args.pr} is at {sha[:10]} now, not at {args.commit}. Read what came after it")
        pushed = repositories.gh(Path.cwd(), f"repos/{{owner}}/{{repo}}/activity?ref=refs/heads/{urllib.parse.quote(ref)}&per_page=1") or []
        by = next((str((e.get("actor") or {}).get("login") or "") for e in pushed if e.get("after") == sha), "") or "somebody that GitHub does not name"
        repositories.gh(Path.cwd(), f"repos/{{owner}}/{{repo}}/statuses/{pull['head']['sha']}", "POST",
           {"state": "success", "context": states.REVIEW, "description": "Approved by the owner with `pulsar approve`"})
    except common.GH_FAULTS as error:
        common.die(f"could not approve pull request #{args.pr}: {common.first_line(error)}")
    print(f"#{args.pr} \"{common.plain_line(pull.get('title', ''))}\", commit {sha[:10]}, last pushed by {common.plain_line(by)}: {states.REVIEW} is posted as approved by the owner. "
          f"Nobody reviewed it for you; merge it when its other checks pass.")
