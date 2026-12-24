"""`pulsar doctor`: an install against what this runner expects, item by item."""
import hashlib
import json
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from . import (
    accounts, common, connectors, consent, crossing, desk, files, github_app, history, installing, locks, package, places,
    repositories, reviews, rights, routines, states, sync, team, trust,
)
from .bridge import page
from .jobs import place as job_places

STANDARDS, STANDARDS_MOST = ".skills/pulsar/STANDARDS.md", 10


def who_pushes(collaborators):
    """The people among GitHub's list of collaborators who can push."""
    return [c["login"] for c in collaborators if (c.get("permissions") or {}).get("push") and c.get("type") != "Bot"]


def proof_of(config, azimuth):
    """What a passed `pulsar verify` is a proof of: the checks, the setup, the sandbox, and who the agents are."""
    sandbox = {k: v for k, v in config.get("sandbox", {}).items() if k != "verified"}
    return hashlib.sha256(json.dumps([config.get("checks", {}), config.get("environment", {}), sandbox, config.get("identity", {}), azimuth],
                                     sort_keys=True, default=str).encode()).hexdigest()


def verified_line(repo, config, azimuth):
    """(ok, detail) of the date in config.toml. Anybody can write a date, so the proof is this computer's own note."""
    date = config.get("sandbox", {}).get("verified")
    if not date:
        return False, "finish /pulsar:init"
    proof = files.load(installing.setup_file(repo), {}).get("proof") or {}
    if not proof:
        return None, f"{date}, by the repository's word. This computer ran no test of it: `pulsar verify` does"
    if proof.get("of") != proof_of(config, azimuth):
        return False, (f"the checks, the setup or the sandbox changed since this computer tested them on {proof.get('on')}. "
                       "Run in a terminal: pulsar setup apply")
    return True, f"{proof.get('on')}, on this computer"


ANY_SOURCE = (None, -1)  # how GitHub writes "any source" for a required check


def needs_review(protection):
    """Whether a protected branch takes no merge without the status `pulsar/review`."""
    checks = protection.get("required_status_checks") or {}
    return states.REVIEW in checks.get("contexts", []) or any(c.get("context") == states.REVIEW for c in checks.get("checks", []))


def review_source(protection):
    """The app whose status a branch takes for `pulsar/review`: its id, or None for any source.
    GitHub's old `contexts` form picks the app that posted the status last, so it can be wrong."""
    checks = (protection.get("required_status_checks") or {}).get("checks", [])
    found = next((c.get("app_id") for c in checks if c.get("context") == states.REVIEW), None)
    return None if found in ANY_SOURCE else found


def source_fix(owner_repo, branch, protection, app_id):
    """The command that makes a branch take `pulsar/review` from `app_id` (-1: any source), its
    other required checks as they are."""
    now = protection.get("required_status_checks") or {}
    checks = [{"context": c.get("context"), "app_id": -1 if c.get("app_id") in ANY_SOURCE else c["app_id"]}
              for c in now.get("checks", []) if c.get("context") != states.REVIEW] + [{"context": states.REVIEW, "app_id": app_id}]
    body = json.dumps({"strict": bool(now.get("strict")), "checks": checks})
    return f"echo {shlex.quote(body)} | gh api -X PATCH repos/{owner_repo}/branches/{branch}/protection/required_status_checks --input -"


def gh_scopes():
    """The scopes of the `gh` login, or None when gh does not list them (a fine-grained token)."""
    status = subprocess.run(["gh", "auth", "status", "-h", "github.com"], capture_output=True, text=True)
    for line in (status.stdout + status.stderr).splitlines():
        if "Token scopes:" in line:
            return set(re.findall(r"'([^']+)'", line)) or {s.strip() for s in line.split(":", 1)[1].split(",") if s.strip()}
    return None


def cmd_doctor(args):
    """Check the install of the repository at `path` against what this runner expects. One
    line per item: pass, FAIL (with the fix) or note. It changes nothing but the timers,
    which it brings in step as every run does."""
    checkout = Path(args.path).resolve()
    url = common.sh("git", "config", "--get", "remote.origin.url", cwd=checkout)  # as written, not as `insteadOf` rewrites it
    repo = routines.repo_slug(url)
    failed = []

    def say(ok, item, detail=""):
        word = "pass" if ok else "note" if ok is None else "FAIL"
        if ok is False:
            failed.append(item)
        print(f"{word}  {item}" + (f": {detail}" if detail else ""))

    def api(path):
        try:
            return repositories.gh(base, f"repos/{{owner}}/{{repo}}/{path}".rstrip("/"))
        except (RuntimeError, ValueError, OSError) as error:
            return {"_error": common.first_line(error)[:120]}

    # The runner
    say(common.INSTALLED.is_file(), "runner installed", str(common.INSTALLED) if common.INSTALLED.is_file() else "run `pulsar install` from the plugin")
    if args.plugin and common.INSTALLED.is_file():
        same = package.same(args.plugin, common.INSTALLED)
        say(same, "runner is the plugin's", "" if same else "the installed copy differs from the plugin's (an older version, or a local "
            "patch): `pulsar install` from the plugin replaces it, and a local patch is lost")
    agents = routines.agents_of(repo)
    for tool in dict.fromkeys([*(a.program for a in agents), "git", "gh", *(tool for a in agents for tool in a.sandbox_tools)]):
        say(bool(shutil.which(tool)), f"`{tool}` on the PATH")
    for agent in agents:
        account = accounts.account_dir(repo, agent)
        say(agent.logged_in(account), f"the agents' {agent.account_word} is logged in",
            f"{account}; `pulsar account <folder>` changes it" if agent.logged_in(account) else
            f"{account} holds no login. {agent.login_step(account)}. Or choose another account with `pulsar account <folder>`")
        lacks = connectors.missing(agent)
        say(not lacks, f"{agent.name} holds every rule that pulsar needs", "; ".join(lacks))
        if accounts.account_mismatch(repo, agent):
            say(None, f"this session's {agent.account_word}", accounts.account_mismatch(repo, agent))
    link = installing.command_link()
    say(True if link.is_symlink() and link.resolve() == common.INSTALLED.resolve() else None, "`pulsar` in a terminal",
        str(link) if link.is_symlink() else f"not linked: in a terminal, run {common.INSTALLED}")
    scopes = gh_scopes() if shutil.which("gh") else None
    if scopes is not None:
        say("workflow" in scopes, "the gh login can push a workflow file",
            "" if "workflow" in scopes else "GitHub refuses a push of .github/workflows/ without the scope `workflow`: "
            "run `gh auth refresh -h github.com -s workflow` in a terminal")
    for name, why in job_places.every()[1].items():
        say(False, f"the place {name}", why)
    older = repositories.newer_files(repositories.base_clone(repo, url))
    say(not older, "runner is as new as the repository's files", older)
    timer = connectors.timer()
    lasts = timer.outlives_login()
    say(lasts, "timers outlive the login", "" if lasts else timer.outlive_step)
    # The agents' identity on GitHub: their own app
    for ok, item, detail in rights.app_checks(repo, url):
        say(ok, item, detail)
    owner, name = common.github_name(url)
    with tempfile.TemporaryDirectory() as probe:  # where git would push, after insteadOf and pushInsteadOf
        common.sh("git", "init", "-q", probe)
        common.sh("git", "-C", probe, "remote", "add", "origin", f"https://github.com/{owner}/{name}.git")
        rewritten = common.sh("git", "-C", probe, "remote", "get-url", "--push", "origin", check=False)
    direct = rewritten.startswith("https://github.com/") or Path(rewritten).is_dir()  # a folder: the tests, as in app_session
    say(direct, "the agents push over https, as the app",
        "" if direct else f"your git config rewrites https://github.com/ to "
        f"{rewritten}, so a push would leave with your own credentials and runs refuse to start: remove that `insteadOf`")
    say(None, "the login inside a session", "not tested here, because it costs a short session: `pulsar verify --login`")
    # The files on the default branch
    base = repositories.base_clone(repo, url)
    try:
        config = repositories.config_of(base)
    except ValueError as error:
        config = {}
        say(False, "config.toml", f"not valid TOML: {error}")
    sandbox = config.get("sandbox", {})
    good, detail = verified_line(repo, config, repositories.read_at_default(base, ".skills/azimuth/azimuth.toml") is not None)
    say(good, "sandbox verified", detail)
    say(sandbox.get("bash_sandbox", True), "bash sandbox on")
    domains = sandbox.get("allowed_domains", [])
    say("github.com" in domains and "api.github.com" in domains, "network allows GitHub", ", ".join(domains))
    say(True if sandbox.get("deny_read") else None, "home folder hidden from sessions",
        ", ".join(sandbox.get("deny_read", [])) or "`deny_read` is empty; set it on a public repository")
    opened = places.problems(sandbox)
    say(not opened, "no session gets a place with tools, keys or start-up files", "; ".join(opened) + ". A working copy stands alone. "
        "A Python that uv installed needs ~/.local/share/uv/python, and only that" if opened else "")
    setup_roles = config.get("environment", {}).get("setup_roles", ["code", "review"])
    say(None, "roles that run the setup", ", ".join(setup_roles))
    if config.get("environment", {}).get("setup_sandbox", True) is False:
        say(None, "the setup command runs without its sandbox", "`setup_sandbox = false`: what the project's dependencies bring runs as you, before each session")
    say(team.guard_file().is_file(), "pulsar's own guard is there for each session")
    rules = [line for line in (repositories.read_at_default(base, STANDARDS) or "").splitlines() if line.startswith("- ")]
    say(None if len(rules) > STANDARDS_MOST else True, "the project's standards are short",
        f"{STANDARDS} has {len(rules)} lines with `- `, and agents keep {STANDARDS_MOST} at most in mind" if len(rules) > STANDARDS_MOST else "")
    older = common.version_key(str(config.get("version", "0"))) < common.version_key(common.VERSION)
    say(None if older else True, "the repository's pulsar files are of this version", f"they are of {common.plain_line(str(config.get('version', 'no version')))}, and this pulsar is {common.VERSION}. "
        "`/pulsar:init` updates them" if older else "")
    say(True, "agent sessions start without connectors", "this runner sets it for every agent session")
    # Who is trusted
    about = api("")
    owner_kind = (about.get("owner") or {}).get("type") if isinstance(about, dict) else None
    for line in trust.trust_lines(config, owner_kind == "Organization", lambda login: repositories.gh(base, f"users/{login}")):
        say(*line)
    linked = ""
    try:
        consent.refuse_links(consent.paths_in(base, consent.head_of(base)))
    except consent.Unknown as error:
        linked = str(error)
    say(not linked, "pulsar's own files are no links", linked)
    if not linked:
        left = crossing.left_at(base)
        say(None if left else True, "the repository has no files of an older pulsar", "it has agents, a guard or texts that this version does not use. `pulsar setup clean` opens a "
            "pull request that takes them out. Merge it when everybody here has this version" if left else "")
    # GitHub
    full_name = f"{owner}/{name}"
    branch = repositories.default_branch(base)
    writes = rights.sessions_write(repo, url)

    def protected(name):
        """GitHub's protection of a branch, {} without one."""
        found = api(f"branches/{name}/protection")
        return found if isinstance(found, dict) and "_error" not in found else {}
    protection = protected(branch)
    say(*desk.lock_line(branch, protection, writes))
    # A workflow runs with a login of its own. The agents' work starts workflows, so that login may not write by default.
    jobs = api("actions/permissions/workflow")
    level = jobs.get("default_workflow_permissions") if isinstance(jobs, dict) else None
    say(None if level is None else level == "read", "a workflow gets no login that writes by itself",
        "" if level == "read" else "GitHub did not say what a workflow may do" if level is None else
        f"GitHub gives each workflow a login that writes code, statuses and releases{'' if protection else f', and nothing protects {branch}'}. "
        f"A protected branch does not stop a status that such a login posts. Run: gh api -X PUT repos/{full_name}/actions/permissions/workflow -f default_workflow_permissions=read")
    if repositories.read_at_default(base, rights.OWNERS) and repositories.config_at(base).get("review", {}).get("scope", "agents") == "agents":
        starts = rights.owners_workflow_starts(api)
        say(starts, "GitHub starts the workflow that passes your own pull requests", "" if starts else "GitHub did not say" if starts is None else
            f"no policy of this public repository allows `{rights.EVENT}` for it. When a pull request of yours gets no status {states.REVIEW}: `pulsar setup`")
    asking = rights.writing_workflows(base)
    say(None, "workflows that ask for a login that writes", f"{', '.join(asking)}. When one runs on the agents' branches, it runs their code with that login: "
        "start it on your own branches only" if asking else "none but pulsar's own")
    say(*locks.trial(repo, url))
    if protection:
        reviewer = needs_review(protection)
        say(reviewer, f"{branch} requires the status {states.REVIEW}")
        if reviewer:
            # The owner's workflow, `pulsar approve` and the reviewer post it here: three sources.
            source = review_source(protection)
            say(source is None, f"{branch} takes {states.REVIEW} from any source",
                "" if source is None else f"it takes it from app {source} only, so GitHub refuses the merge when the owner's "
                f"workflow, `pulsar approve` or the reviewer posted it. Run: {source_fix(full_name, branch, protection, -1)}")
        say(bool(protection.get("required_pull_request_reviews") is not None or protection.get("required_status_checks")),
            f"{branch} takes changes through pull requests")
        say(bool((protection.get("enforce_admins") or {}).get("enabled")), f"protection of {branch} binds administrators too")
        everybody, asks = api("collaborators?per_page=100"), protection.get("required_pull_request_reviews") or {}
        pushers = who_pushes(everybody) if isinstance(everybody, list) else []
        if len(pushers) > 1:
            lacks = (f"{len(pushers)} people can push, and GitHub asks for no approval: each of them alone can change what runs on your computer"
                     if not asks.get("required_approving_review_count") else "an approval stays when a new commit comes after it" if not asks.get("dismiss_stale_reviews")
                     else "who pushes the last commit can approve it too" if not asks.get("require_last_push_approval") else "")
            say(not lacks, f"no single person changes {branch}",
                f"{lacks}. `pulsar setup` offers the protection that asks for it" if lacks else "")
    # GitHub tells the agents from the owner: the collection branch takes the
    # agents' work only through a reviewed pull request. Administrators stay free of it,
    # because the runner brings the default branch in with the owner's login at each sync.
    named = config.get("identity", {}).get("github_app", "")
    try:
        mine = github_app.app_identity(repo)
        slug_now, app_id = mine["slug"], mine["id"]
    except (github_app.AppError, KeyError, OSError):
        slug_now, app_id = "", None
    say(bool(named) and named == slug_now, "the owner's workflow knows the agents' app",
        f"`[identity] github_app = \"{slug_now}\"`" if named == slug_now and named else
        f"the default branch on GitHub has no `[identity] github_app = \"{slug_now or '<the app>'}\"` in "
        ".skills/pulsar/config.toml yet. `/pulsar:init` writes it in a pull request, and this line passes once that "
        "merges. Until then the workflow passes a pull request of the agents on a branch outside agents/pulsar/")
    for target in sorted({r.get("target") for r in routines.all_routines(repo) if repositories.collection(r.get("target") or "")} or {repositories.COLLECT}):
        guard = protected(target)
        say(*desk.lock_line(target, guard, writes))
        if not guard and writes is False:
            continue  # no session changes it, and the runner merges only what the reviewer approved
        reviewer = needs_review(guard)
        say(reviewer and guard.get("required_pull_request_reviews") is not None,
            f"{target} takes the agents' work only through a reviewed pull request",
            "" if reviewer else f"protect it: a pull request and the status {states.REVIEW} required, administrators "
            "not bound (`/pulsar:init` applies it after your yes)")
        if reviewer:
            source, fix = review_source(guard), source_fix(full_name, target, guard, app_id)
            good = f"{target} takes {states.REVIEW} from the agents' app"
            if app_id is None:
                say(False, good, "the app's id could not be read, so this is not checked: run `pulsar app`")
            elif source is None:
                say(None, good, f"it takes it from any source: merges work. To take it from app {app_id} alone, run: {fix}")
            else:
                say(source == app_id, good, f"app {app_id}" if source == app_id else
                    f"it takes it from app {source}, and the agents' app is {app_id}: GitHub refuses every merge (HTTP 405). Run: {fix}")
    workflow = repositories.read_at_default(base, ".github/workflows/pulsar-owner.yml")
    if config.get("review", {}).get("scope") == "all":
        say(None, "the reviewer decides every pull request, the owner's too", '`[review] scope = "all"`')
    else:
        say(bool(workflow), "the owner's pull requests merge without the reviewer",
            "" if workflow else ".github/workflows/pulsar-owner.yml is not on the default branch, so the owner's pull requests wait "
            'for a status nobody posts: `/pulsar:init` installs it, or set `[review] scope = "all"`')
    labels = api("labels?per_page=100")
    names = {label.get("name") for label in labels} if isinstance(labels, list) else set()
    wanted = {"ci"} | (set() if (base / ".skills/azimuth/azimuth.toml").exists() or repositories.read_at_default(base, ".skills/azimuth/azimuth.toml")
                       else set(states.WORK_STATES))
    missing = sorted(wanted - names)
    say(not missing if isinstance(labels, list) else False, "labels", "missing: " + ", ".join(missing) if missing else "")
    milestones = api("milestones?state=open&per_page=100")
    has_bucket = isinstance(milestones, list) and any((m.get("title") or "").lower() == states.BUCKET.lower() for m in milestones)
    say(has_bucket, f"the milestone {states.BUCKET}", "" if has_bucket else "missing: /pulsar:init creates it")
    try:
        owned, unread = reviews.merge_policy(base)["owner_branches"], ""
    except ValueError as error:
        owned, unread = [], str(error)
    say(not unread, "the settings that this computer accepted can be read", unread)
    for name in owned:
        say(bool(common.sh("git", "rev-parse", "--verify", "--quiet", f"refs/remotes/origin/{name}", cwd=base, check=False)), f"owner branch {name} exists")
    # The constellations
    reason = sync.sync_quietly(repo, url)
    say(not reason, "timers in step with the default branch", reason.removeprefix("pulsar: "))
    for routine in routines.all_routines(repo):
        if routine.get("constellation"):
            active = history.active_now(routine)
            state = ("restless run" if active and active.get("mode") == "restless" else "running" if active
                     else "on, " + routine["schedule"] if routine.get("schedule") and routine.get("enabled", True) else "off (by hand only)")
            say(None, f"constellation {routine['constellation']}", state)
    for ok, item, detail in page.doctor_lines(repo, url):
        say(ok, item, detail)
    if config.get("report", {}).get("sheet") or config.get("notify", {}).get("push"):
        say(None, "`[report] sheet` and `[notify] push`", "gone since 0.2: delete them. `pulsar page` shows the project, and GitHub's app tells you of a question")
    print(f"\n{len(failed)} failed" + (": " + ", ".join(failed) if failed else ""))
    sys.exit(1 if failed else 0)
