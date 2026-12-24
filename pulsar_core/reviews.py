"""What an approval is worth: the reviewer's status, the checks, the `[merge]` rules, and one merge by them."""
import contextlib

from . import common, consent, github_app, repositories, states, trust
from .remote import FAULTS, No, delete_branch


def approval(number, base):
    """The words of the reviewer's status. A status is a commit's, and two pull requests can have one commit: so
    they name the pull request and the branch that it goes into, and `reviewed` reads them."""
    return f"The reviewer approved #{number} into {base}"[:140]


def last_review(every, sha):
    """The newest review status of a commit, or None. Only this list says who posted it."""
    return next((s for s in every(f"/commits/{sha}/statuses") if s.get("context") == states.REVIEW), None)


def reviewed(every, sha, policy, number, base):
    """Whether the reviewer, which is the agents' app, approved this commit for this pull request and this base.
    The newest status counts, and only this list says who posted it."""
    last = last_review(every, sha)
    return bool(last) and last.get("state") == "success" and trust.standing(last.get("creator"), policy) == "agents" \
        and (last.get("description") == approval(number, base)
             or last.get("description") == "The reviewer approved it" and str(last.get("created_at") or "9") < "2027")  # from before 0.3.17


def owner_approved(every, sha, policy):
    """Whether the newest review status of a commit is the owner's own. Everybody who can push can post one."""
    last = last_review(every, sha)
    return bool(last) and last.get("state") == "success" and trust.standing(last.get("creator"), policy) == "owner"


def checks_of(api, sha):
    """What every check of a commit says, on all pages (`checks_said`)."""
    return checks_said(trust.each_page(api, f"/commits/{sha}/check-runs", "check_runs"), trust.each_page(api, f"/commits/{sha}/status", "statuses"))


def merge_rules(routine, base, hands):
    """What `merge_one` needs to know of the repository, from the settings accepted here and GitHub."""
    config, there = consent.accepted_config(base), hands.api("")
    if there["default_branch"] != repositories.default_branch(base):
        raise ValueError(repositories.other_default(there["default_branch"], repositories.default_branch(base)))
    app = github_app.app_identity(routine["repo"])["login"]

    def drop(branch, sha):
        with contextlib.suppress(No, *FAULTS):  # else `desk.sweep` does it after the pass
            delete_branch(hands, base, branch, sha)  # not when something was pushed there since
    return {"api": hands.api, "every": hands.every, "drop": drop, "target": routine.get("target", ""), "default": repositories.default_branch(base), "merge": merge_policy(base),
            "runs_checks": bool(config.get("ci", {}).get("runs_checks")),
            "policy": {**trust.trust_settings(config), "app": app, "owner": there["owner"], "me": trust.my_id(), "scope": config.get("review", {}).get("scope", "agents")}}


def merge_one(rules, number):
    """Merge one pull request that the reviewer approved, or say why not: ("merged" | "wait" | "skip",
    a line or ""). Only an agent's, into the constellation's own target and never the default branch;
    its head, as it is now, carries `pulsar/review` = success posted by the reviewer, and no check of
    it failed or runs. The merge names that head, so a push in between stops it."""
    api, every, target, policy = rules["api"], rules["every"], rules["target"], rules["policy"]
    if not target or target == rules["default"] or target in rules["merge"]["owner_branches"]:
        return "skip", ""
    pull = api(f"/pulls/{number}")
    sha = pull["head"]["sha"]
    if trust.pull_kind(pull, policy) != "agent" or pull.get("draft") or pull["base"]["ref"] != target or pull.get("state") != "open":
        return "skip", ""
    if not reviewed(every, sha, policy, number, target):
        return "skip", ""
    checks = checks_of(api, sha)
    if checks in ("failure", "pending") or checks == "none" and rules["runs_checks"]:
        return "wait", f"#{number} is approved and waits: " + ("no check ran, and `[ci] runs_checks` is true" if checks == "none" else "a check has not passed")
    if rules["merge"]["owner_merges"]:
        files = every(f"/pulls/{number}/files")
        if len(files) < pull["changed_files"]:
            raise ValueError("GitHub did not list all its files")
        names = [n for f in files for n in (f["filename"], f.get("previous_filename")) if n]
        if any(common.path_matches(n, p) for n in names for p in rules["merge"]["owner_merges"]):
            return "skip", ""  # the page and `pulsar waiting` say that it waits for the owner
    if pull.get("mergeable") is False:
        return "wait", f"#{number} is approved and does not merge cleanly into {target}: the reviewer sends it back"
    api(f"/pulls/{number}/merge", "PUT", {"merge_method": "squash", "sha": sha})
    rules["drop"](pull["head"]["ref"], sha)
    return "merged", f"#{number} merged: the reviewer had approved it"


def pull_policy(checkout):
    """The policy for telling pull requests apart; without GitHub's answer nobody is the owner."""
    try:
        return trust.policy_of(checkout)
    except (*common.GH_FAULTS, SystemExit):
        return {}


def pull_state(checkout, p, policy):
    pull = {"kind": trust.pull_kind(p, policy), "number": p["number"], "title": trust.title_for_reading(p, policy), "html_url": p["html_url"],
            "branch": p["head"]["ref"], "base": (p.get("base") or {}).get("ref", ""), "draft": p.get("draft", False),
            "labels": [label["name"] for label in p["labels"]], "review": "", "checks": ""}
    sha = p["head"].get("sha")
    if sha:
        try:
            pull["review"], pull["checks"] = review_of(checkout, sha, policy)
        except RuntimeError:
            pass
    pull["waits"] = waits_for(pull)
    return pull


def checks_said(runs, statuses):
    """What GitHub's check runs and commit statuses of one commit say together: "failure",
    "pending", "success", or "none" when no check ran at all. A run that was skipped proves
    nothing, and the review's own status is no check."""
    others = [s.get("state") for s in statuses if s.get("context") != states.REVIEW]
    ended = [run.get("conclusion") for run in runs if run.get("status") == "completed"]
    if any(c not in ("success", "neutral", "skipped") for c in ended) or any(s not in ("success", "pending") for s in others):
        return "failure"
    if len(ended) < len(runs) or "pending" in others:
        return "pending"
    return "success" if "success" in ended + others else "none"


def review_of(checkout, sha, policy):
    """(review, checks) of a head commit: the state of the newest review status when the reviewer or the owner
    posted it, else "", because everybody who can push can post one; and what `checks_said` makes of every check."""
    ask, path = lambda one: repositories.gh(checkout, one), f"repos/{{owner}}/{{repo}}/commits/{sha}"
    statuses = trust.each_page(ask, f"{path}/status", "statuses")
    last = next((s for s in trust.each_page(ask, f"{path}/statuses") if s.get("context") == states.REVIEW), {})
    review = last.get("state", "") if trust.standing(last.get("creator"), policy) in ("agents", "owner") else ""
    return review, checks_said(trust.each_page(ask, f"{path}/check-runs", "check_runs"), statuses)


def waits_for(pull):
    """What an open pull request waits for: "review" when only the review status is missing,
    "owner" when it is approved and left for the owner to merge, else ""."""
    if pull.get("draft") or pull.get("kind") == "fork":  # a stranger's: nothing of pulsar takes it
        return ""
    if repositories.collection(pull.get("branch", "")):  # the agents' work on its way to the default branch
        return "owner"
    if pull.get("review") in ("", "pending") and pull.get("checks") != "failure":
        return "review"
    if pull.get("review") == "success" and pull.get("owner"):
        return "owner"
    return ""


def merge_policy(base):
    """`[merge]` of the config that this computer accepted. By default the reviewer merges every pull
    request it approves; these two lists name what waits for the owner instead."""
    try:
        merge = consent.accepted_config(base).get("merge", {})
    except consent.Unknown:  # then it is not known what waits for the owner
        raise
    except (ValueError, SystemExit):  # no config, or a clone with no default branch yet
        merge = {}
    return {key: [v for v in merge.get(key, []) if isinstance(v, str) and v] for key in ("owner_merges", "owner_branches")}


def owner_marks(checkout, pulls):
    """Mark the pull requests only the owner merges, and say what each waits for."""
    try:
        policy = merge_policy(checkout)
    except ValueError as error:
        common.die(str(error))
    for pull in pulls:
        owner = pull.get("base") in policy["owner_branches"]
        if not owner and policy["owner_merges"]:
            try:
                files = repositories.gh(checkout, f"repos/{{owner}}/{{repo}}/pulls/{pull['number']}/files?per_page=100") or []
            except RuntimeError:
                files = []
            owner = any(common.path_matches(f.get("filename", ""), p) for f in files for p in policy["owner_merges"])
        pull["owner"] = owner
        pull["waits"] = waits_for(pull)
    return pulls
