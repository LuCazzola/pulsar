"""Branch protection on GitHub: as it is, and as pulsar needs it."""

from pulsar_core import common, github_app, repositories, rights, routines, states

from .steps import NoPlan, Stop

AN_APP = "<the agents' app>"  # in a plan, which can come before the app
FLAGS = ("required_linear_history", "allow_force_pushes", "allow_deletions", "block_creations",
         "required_conversation_resolution", "lock_branch", "allow_fork_syncing")


def names_of(holders):
    return {"users": [u["login"] for u in holders.get("users", [])], "teams": [t["slug"] for t in holders.get("teams", [])],
            "apps": [a["slug"] for a in holders.get("apps", [])]}


def protection_body(now, source=None, admins=False, second=False):
    """What to send GitHub: the protection as it is, with what pulsar needs. GitHub replaces all of it, so
    each setting that is there now is sent again. `source` is the app that must post the review, -1
    for any; None gives the protection as it is. `second`: another person approves the last commit."""
    now = now or {}
    status = now.get("required_status_checks") or {}
    checks = [{"context": c["context"], "app_id": -1 if c.get("app_id") is None else c["app_id"]}
              for c in status.get("checks") or [{"context": c} for c in status.get("contexts", [])]]
    if source is not None:
        checks = [c for c in checks if c["context"] != states.REVIEW] + [{"context": states.REVIEW, "app_id": source}]
    checks.sort(key=lambda c: c["context"])
    reviews = now.get("required_pull_request_reviews")
    if reviews is not None:
        kept = {k: reviews[k] for k in ("dismiss_stale_reviews", "require_code_owner_reviews", "required_approving_review_count",
                                        "require_last_push_approval") if k in reviews}
        kept.update({k: names_of(reviews[k]) for k in ("dismissal_restrictions", "bypass_pull_request_allowances") if reviews.get(k)})
        reviews = kept
    elif source is not None:
        reviews = {"required_approving_review_count": 0}
    if second:  # the last push too: who pushes the last commit cannot be the one who approves it
        reviews.update(required_approving_review_count=max(1, reviews.get("required_approving_review_count") or 0), dismiss_stale_reviews=True,
                       require_last_push_approval=True)
    limits = now.get("restrictions")
    body = {"required_status_checks": {"strict": bool(status.get("strict")), "checks": checks} if checks or status else None,
            "enforce_admins": admins or bool((now.get("enforce_admins") or {}).get("enabled")),
            "required_pull_request_reviews": reviews, "restrictions": names_of(limits) if limits else None}
    body.update({k: bool(now[k].get("enabled")) for k in FLAGS if isinstance(now.get(k), dict)})
    return body


def protections(s, app=None, answers=None):
    """(branch, its protection as it is, as it must be) for each branch that pulsar holds. `app` must post the
    review on the agents' branches: administrators stay free there, because the runner writes as the owner."""
    sources, second = {s.default(): -1}, bool((answers or s.record.get("answers") or {}).get("second_person"))
    app = app or github_app.has_app(s.repo) and github_app.app_identity(s.repo)["id"]
    if app:
        named = {r["target"] for r in routines.all_routines(s.repo) if repositories.collection(r.get("target") or "")}
        sources.update({branch: app for branch in sorted({repositories.COLLECT} | named)})
    out = []
    for branch, source in sources.items():
        now = s.protection(branch)
        out.append((branch, protection_body(now), protection_body(now, source, admins=source == -1, second=second and source == -1)))
    return out


def workflow_starts(s, scope):
    """`rights.owners_workflow_starts` for a repository that has that workflow at work."""
    def ask(path):
        try:
            return s.api(path)
        except RuntimeError as error:
            if "404" in str(error):  # a GitHub that has no such policies
                return None
            raise
    return scope != "agents" or rights.owners_workflow_starts(ask)


def gate_events(s):
    found = workflow_starts(s, s.merged_config().get("review", {}).get("scope", "agents"))
    if found is False:
        raise Stop(f"GitHub blocks {rights.OWNERS} in a public repository, so your own pull requests cannot merge")
    return "GitHub starts the workflow for your own pull requests" if found else "GitHub has no policy for workflows here"


def do_events(s):
    if not s.record.get("events"):
        raise Stop(f"your yes did not hold the policy that lets GitHub start {rights.OWNERS}. Run `pulsar setup plan` again", "you")
    s.api("actions/policies", "POST", rights.EVENT_RULE)


def gate_protect(s):
    try:
        found = protections(s)
    except NoPlan as none:
        if rights.sessions_write(s.repo, s.url) is False:
            return "pulsar's lock: no session can write code on GitHub, and GitHub has no protection for this repository"
        raise none
    for branch, now, then in found:
        if not any(now.values()):
            raise Stop(f"{branch} has no protection")
        if now != then:
            raise Stop(f"{branch} is not protected as pulsar needs: {', '.join(k for k in then if now[k] != then[k])}")
    return ", ".join(branch for branch, _, _ in found)


def do_protect(s):
    agreed = s.record.get("protect") or {}
    seen = {branch: common.digest(then) for branch, _, then in protections(s, AN_APP)}  # as the plan showed it, before the app had an id
    for branch, now, then in protections(s):
        if now == then:
            continue
        if agreed.get(branch) != seen[branch]:
            raise Stop(f"the protection of {branch} is not what you saw when you said yes. Run `pulsar setup plan` again", "you")
        s.api(f"branches/{branch}/protection", "PUT", then)
