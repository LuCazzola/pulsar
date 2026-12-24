"""What GitHub lets a session write, by the app's permissions and by the workflows of the repository."""
import contextlib
import re
import shutil

from . import common, github_app, repositories
from .remote import FAULTS


def app_checks(repo, url):
    """Each thing the agents' app needs, as (ok, item, detail). Nothing changes on GitHub."""
    owner, name = common.github_name(url)
    out = []
    if not shutil.which("openssl"):
        return [(False, "`openssl` on the PATH", "the runner signs the app's requests with it")]
    try:
        jwt = github_app.app_jwt(repo)
        out.append((True, "the key signs", str(github_app.app_files(repo)[1])))
        app = github_app.github_call("/app", jwt)
        out.append((True, "the app", f"{app.get('slug')}, id {app.get('id')}, acting as {app.get('slug')}[bot]"))
        extra = sorted(set(app.get("permissions") or {}) & {"workflows", "administration"})
        out.append((not extra, "the app cannot change workflow files or settings",
                    "" if not extra else f"it has {', '.join(extra)}: take them away in the app's settings"))
        try:
            installation = github_app.github_call(f"/repos/{owner}/{name}/installation", jwt)
        except github_app.AppError as error:
            if " 404 " not in f" {error} ":
                raise
            return out + [(False, f"installed on {owner}/{name}",
                           "not yet. On the app's page on GitHub press \"Install App\", then \"Install\", choose "
                           f"\"Only select repositories\" and {owner}/{name}. Then run `pulsar app` again")]
        everywhere = installation.get("repository_selection") == "all"  # who has the key makes a token for each of them
        out.append((not everywhere, f"installed on {owner}/{name}{'' if everywhere else ' alone or with others that you chose'}",
                    f"the app is on all repositories of the account, so its key opens each of them. On the app's page press \"Configure\", then \"Only select repositories\" and {owner}/{name}"
                    if everywhere else ""))
    except (github_app.AppError, KeyError, TypeError) as error:
        return out + [(False, "the app answers", str(error))]
    for role in (*github_app.ROLES, "runner"):
        want, who = role == "runner", "the runner's own token" if role == "runner" else f"a token for {role} sessions"
        try:
            token = github_app.app_token(repo, url, role)
        except (github_app.AppError, KeyError, TypeError) as error:
            out.append((False, who, str(error)))
            continue
        for may, what, needs in ((writes_code(owner, name, token), "write code", "Contents"),
                                 (github_app.status_probe(owner, name, token), "post a commit status", "Commit statuses")):
            out.append((may is want, f"{who} {'may' if want else 'cannot'} {what}", "" if may is want else "not known" if may is None else
                        f"the app needs {needs}: Read and write" if want else "GitHub let it: report this as a fault of pulsar"))
    return out


def open_to_workflows(repo, base):
    """Why no agent may start, or "": GitHub gives each workflow a login that writes code, and the agents' work starts
    workflows. A protected branch does not hold that login: it can post the status and merge. Only an approval that a
    person must give does. No answer on the login stops nothing here: `watch.look` looks afterwards."""
    owner, name = common.github_name(repositories.git_try(base, "remote", "get-url", "origin").stdout.strip())
    try:
        branch = repositories.default_branch(base)
        given = (repositories.gh(base, f"repos/{owner}/{name}/actions/permissions/workflow") or {}) if owner else {}
    except FAULTS:
        return ""
    if given.get("default_workflow_permissions") != "write":
        return ""
    with contextlib.suppress(*FAULTS, AttributeError, TypeError):
        reviews = repositories.gh(base, f"repos/{owner}/{name}/branches/{branch}/protection").get("required_pull_request_reviews") or {}
        if reviews.get("required_approving_review_count", 0) > 0 and given.get("can_approve_pull_request_reviews") is False:
            return ""
    return (f"GitHub gives each workflow a login that writes code, and no person must approve a change of `{branch}`, so the agents' work could change it. "
            f"Run: {' '.join(narrow_workflows(owner, name))}")


def narrow_workflows(owner, name):
    return ["gh", "api", "-X", "PUT", f"repos/{owner}/{name}/actions/permissions/workflow", "-f", "default_workflow_permissions=read"]


OWNERS = ".github/workflows/pulsar-owner.yml"  # it passes the owner's own pull requests, and only the default branch's copy runs
EVENT = "pull_request_target"
EVENT_RULE = {"name": "pulsar: the owner's own pull requests", "enforcement": "active", "conditions": {"workflow_path": {"include": [OWNERS], "exclude": []}},
              "rules": [{"type": "restrict_action_events", "parameters": {"allowed_events": [EVENT]}}]}


def owners_workflow_starts(ask):
    """Whether GitHub starts the workflow that passes the owner's pull requests. By default a public repository starts
    none on EVENT, until a policy of its own allows it. None: GitHub did not say. `ask` reads a path of the repository."""
    about = ask("")
    if not isinstance(about, dict) or "private" not in about:
        return None
    if about["private"]:
        return True
    found = ask("actions/policies?per_page=100&has_parents=true")
    if not isinstance(found, dict) or not isinstance(found.get("policies"), list):
        return None
    for one in found["policies"]:
        whole = one if "rules" in one else ask(f"actions/policies/{int(one['id'])}")
        # Seen on GitHub, not in its docs: one that names another workflow ends the default for all of them.
        if whole.get("enforcement") == "active" and any(EVENT in ((r.get("parameters") or {}).get("allowed_events") or []) for r in whole.get("rules") or []):
            return True
    return False


def writing_workflows(base):
    """The workflows of the default branch that ask for a login that writes code or statuses, but pulsar's own."""
    place, out = ".github/workflows/", []
    for path in repositories.git_try(base, "ls-tree", "-r", "--name-only", f"refs/remotes/origin/{repositories.default_branch(base)}", place).stdout.splitlines():
        text = re.sub(r"(?m)#.*$", "", repositories.read_at_default(base, path) or "")
        if path != f"{place}pulsar-owner.yml" and re.search(r"\b(contents|statuses|pull-requests)[\"']?\s*:\s*[\"']?write\b|\bpermissions\s*:\s*[\"']?write-all\b", text):
            out.append(path.removeprefix(place))
    return out


def writes_code(owner, name, token):
    """Whether a token may write code: True, False, or None when unclear."""
    return github_app.may_post(f"/repos/{owner}/{name}/git/refs", token, {"ref": f"refs/heads/{repositories.PREFIX}probe/none", "sha": "0" * 40})


def sessions_write(repo, url):
    """The same for the sessions of a repository: True when one role may write code, False when none may."""
    owner, name = common.github_name(url)
    try:
        found = [writes_code(owner, name, github_app.app_token(repo, url, role)) for role in github_app.ROLES]
    except (github_app.AppError, *FAULTS):
        return None
    return True if True in found else None if None in found else False
