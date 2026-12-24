"""`pulsar sync`: the routines and timers here, as the default branch and this machine's settings say."""
import contextlib
import io
import json
import re
import sys
import tomllib
from pathlib import Path

from . import accounts, common, connectors, consent, github_app, local_settings, places, repositories, reviews, routines
from .connectors import ConnectorError


def setup_unfinished(repo):
    """Whether the first timers of a repository would start before `pulsar setup` measured every
    gate on this computer: the date in config.toml comes with the files, and anybody can write it.
    A repository that has its timers here goes on as it was."""
    if any(r.get("constellation") for r in routines.all_routines(repo)):
        return False
    try:
        return not json.loads((common.STATE / "setup" / f"{repo}.json").read_text()).get("ready")
    except (OSError, ValueError):
        return True


def sync_quietly(repo_name, url):
    """Sync with nobody watching: returns "" or the reason it could not be done."""
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            sync_repo(repo_name, url)
    except SystemExit as stop:
        return str(stop.code)
    except ConnectorError as error:
        return str(error)
    except (RuntimeError, ValueError, OSError, KeyError, TypeError, AttributeError) as error:  # a file with a wrong form
        return f"pulsar's files on the default branch cannot be used: {common.first_line(error)[:200]}"
    return ""


def cmd_sync(args):
    checkout = Path(args.path).resolve()
    url = common.sh("git", "remote", "get-url", "origin", cwd=checkout)
    repo_name = routines.repo_slug(url)
    sync_repo(repo_name, url)
    if accounts.account_mismatch(repo_name):
        print(f"note: {accounts.account_mismatch(repo_name)}", file=sys.stderr)
    if not github_app.has_app(repo_name):
        print("warning: the agents have no GitHub App on this computer, so none of them runs: `pulsar app` makes it", file=sys.stderr)


def sync_repo(repo_name, url):
    base = repositories.base_clone(repo_name, url)
    if repositories.moved_default(base):
        common.die(repositories.other_default(repositories.moved_default(base), repositories.default_branch(base)))
    config_text = repositories.read_at_default(base, ".skills/pulsar/config.toml")
    if config_text is None:
        common.die("no .skills/pulsar/config.toml on the default branch yet; sync again after it merges")
    try:
        config = tomllib.loads(config_text)
    except tomllib.TOMLDecodeError as error:
        common.die(f".skills/pulsar/config.toml on the default branch is not valid TOML: {error}")
    if not config.get("sandbox", {}).get("verified"):
        common.die("sandbox is not verified in .skills/pulsar/config.toml; finish /pulsar:init first")
    if setup_unfinished(repo_name):
        common.die("the setup is not finished on this computer, so no agent starts here: run `pulsar setup` in the repository")
    if places.problems(config["sandbox"]):
        common.die("the settings on the default branch open what no session may have, so nothing starts: " + "; ".join(places.problems(config["sandbox"])))
    unaccepted = consent.check(repo_name, base)
    if unaccepted:
        common.die(unaccepted)
    timezone = config.get("schedule", {}).get("timezone", "")

    def zoned(schedule):
        return schedule if not schedule or not timezone or re.search(r"[A-Za-z]+/[A-Za-z_]+$|UTC$", schedule) else f"{schedule} {timezone}"
    wanted = {}
    for name in repositories.names_at(base, "agents", ".md"):
        meta, body = repositories.parse_agent(repositories.read_at_default(base, name))
        agent = meta.get("name") or Path(name).stem
        schedule = zoned(meta.get("schedule", ""))
        if schedule:
            local_settings.check_schedule(schedule)
        can = meta.get("can", "code")
        if can not in ("code", "review", "plan"):
            common.die(f"{name}: `can` must be code, review or plan, not '{can}'")
        if meta.get("harness", connectors.DEFAULT_AGENT) not in connectors.AGENTS:
            common.die(f"{name}: `harness` is one of {', '.join(connectors.AGENTS)}, not '{meta['harness']}'")
        wanted[f"{repo_name}-{common.slug(agent)}"] = {
            "id": f"{repo_name}-{common.slug(agent)}",
            "repo": repo_name,
            "url": url,
            "agent": agent,
            "can": can,
            "prompt": f"Follow .skills/pulsar/PROTOCOL.md as agent {agent}.",
            "method": meta.get("method", ""),
            "schedule": schedule,
            "model": meta.get("model", ""),
            "effort": meta.get("effort", ""),
            "max_minutes": int(meta.get("max_minutes", 120)),
            "max_tasks": int(meta.get("max_tasks", 1)),
            **({"harness": meta["harness"]} if meta.get("harness") else {}),
            # What the agent is for, in its own first sentence: shown to the human, never run.
            "about": re.split(r"(?<=[.!?])\s", " ".join(body.split()), maxsplit=1)[0][:200],
        }
    # A constellation: agents that run one after another, in order, on one schedule.
    for name in repositories.names_at(base, "constellations", ".toml"):
        spec = tomllib.loads(repositories.read_at_default(base, name))
        rid = f"{repo_name}-{common.slug(Path(name).stem)}"
        if rid in wanted:
            common.die(f"{name}: an agent already has the name '{Path(name).stem}'")
        members = spec.get("agents", [])
        if not members:
            common.die(f"{name}: `agents` is empty")
        for member in members:
            if f"{repo_name}-{common.slug(member.split(':')[0])}" not in wanted:
                common.die(f"{name}: no agent '{member.split(':')[0]}' in .skills/pulsar/agents/")
        schedule = zoned(spec.get("schedule", ""))
        if schedule:
            local_settings.check_schedule(schedule)
        # A loop: agents of this constellation that run again, round after round, while one of them
        # still finds work. It is what lets a builder answer its reviewer in the same pass.
        loop = spec.get("loop", [])
        plain = [m.split(":")[0] for m in members]
        if loop and not any(plain[i:i + len(loop)] == loop for i in range(len(plain))):
            common.die(f"{name}: `loop` must name agents of `agents`, next to each other and in the same order")
        max_rounds = int(spec.get("max_rounds", 3))
        runs = int(spec.get("runs", 1))
        if runs < 1:
            common.die(f"{name}: `runs` must be 1 or more")
        target = spec.get("target") or repositories.COLLECT
        if repositories.collection(target):  # pulsar's own: made when missing, and kept in step with the default branch
            problem = repositories.follow_default(base, target)
            if problem:
                common.die(f"{name}: {problem}")
        if not common.sh("git", "rev-parse", "--verify", "--quiet", f"refs/remotes/origin/{target}", cwd=base, check=False):
            common.die(f"{name}: target branch '{target}' does not exist on the remote")
        if target in reviews.merge_policy(base)["owner_branches"]:
            common.die(f"{name}: its target '{target}' is an owner branch (`[merge] owner_branches`), which no agent merges into; "
                "give the constellation another target, or take the branch off the list")
        wanted[rid] = {"id": rid, "repo": repo_name, "url": url, "constellation": Path(name).stem,
                       "description": spec.get("description", ""), "agents": members, "loop": loop, "max_rounds": max_rounds if loop else 1,
                       "schedule": schedule, "target": target, "runs": runs,
                       "prefer": [str(m) for m in spec.get("prefer", [])]}
    for name, table in local_settings.local_settings(repo_name)["constellations"].items():
        rid = f"{repo_name}-{name}"
        if table.get("removed"):
            if "constellation" in wanted.get(rid, {}):
                del wanted[rid]
        elif "order" in table:
            problem = (f"an agent has the name '{name}'" if "agent" in wanted.get(rid, {}) else
                       next((f"the repository has no agent '{a}'" for a in table["order"] if "agent" not in wanted.get(f"{repo_name}-{common.slug(a)}", {})), "")
                       or ("" if rid in wanted else repositories.follow_default(base, repositories.COLLECT)))
            if problem:
                print(f"note: this machine's agents of '{name}' are left out: {problem}")
                continue
            ours = wanted.get(rid) or {"id": rid, "repo": repo_name, "url": url, "constellation": name, "description": table.get("description", ""), "agents": [], "loop": [],
                                       "max_rounds": 1, "schedule": "", "target": repositories.COLLECT, "runs": 1, "prefer": [], "own": True}
            if ours["agents"]:
                ours["changed"] = True
            order, count = table["order"], len(ours["loop"])
            if not count or not any(order[i:i + count] == ours["loop"] for i in range(len(order))):
                # An agent that writes code and the reviewer right after it answer each other in the same run.
                can = [wanted[f"{repo_name}-{common.slug(a)}"]["can"] for a in order]
                pair = next((i for i in range(len(can) - 1) if can[i:i + 2] == ["code", "review"]), None)
                ours["loop"] = [] if pair is None else order[pair:pair + 2]
                ours["max_rounds"] = 3 if ours["loop"] else 1
            named = {m.split(":")[0]: m for m in ours["agents"]}  # with the method that the repository's file picks
            ours["agents"] = [named.get(a, a) for a in order]
            wanted[rid] = ours
    existing = {r["id"]: r for r in routines.all_routines(repo_name)}
    for rid, routine in wanted.items():
        old = existing.get(rid)
        # An `off` from before 0.3 (`pulsar disable`) holds until `pulsar set <x>.enabled on`. A value from
        # this machine's file ends with its line.
        routine["enabled"] = old.get("enabled", True) if old and "enabled" not in old.get("local", {}) else True
    local_settings.apply_local(repo_name, wanted, zoned, [Path(m).stem for m in repositories.names_at(base, "methods", ".md")])
    for rid, routine in wanted.items():
        old = existing.get(rid)
        if not old and routines.routine_path(rid).exists() and routines.load_routine(rid).get("repo") != repo_name:
            common.die(f"the name {rid} is taken here by {routines.load_routine(rid).get('repo')}: give this agent or constellation another name")
        action = "unchanged" if old == routine else ("update" if old else "create")
        if action != "unchanged":
            routines.save_routine(routine)
        print(f"{action:10} {rid:30} {routine['schedule'] or '(no schedule)'}")
    for rid in existing.keys() - wanted.keys():
        routines.delete_routine(rid)
        print(f"{'remove':10} {rid:30} nothing makes it any more. Kept: {routines.routine_path(rid).with_suffix('.removed')}")
