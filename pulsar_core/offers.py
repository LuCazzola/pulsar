"""`pulsar available`: the coding agents, models and timers that this computer has."""
import hashlib
import json
import subprocess
from pathlib import Path

from . import accounts, common, connectors, local_settings, routines


def harness_choice(repo, routines, name, middle, key, value):
    """Checks a change of `harness`, `model` or `effort` against the coding agent that will run the
    agent: it must be ready on this computer and have that model and effort. A new coding agent that
    does not have the present model or effort gets others: returns those, None for the repository's own."""
    if key not in ("harness", "model", "effort"):
        return {}
    given = local_settings.local_settings(repo)
    step = routines[f"{repo}-{middle[0] if middle else name}"]
    file = {k: step.get("local", {}).get(k, step.get(k, "")) for k in ("harness", "model", "effort")}  # the repository's own values
    wide = given["agents"].get(common.slug(step["agent"]), {})
    here = given["constellations"].get(name, {}).get("agents", {}).get(middle[0], {}) if middle else wide
    under = {**file, **wide} if middle else file  # what holds when this place says nothing
    now = {**under, **here}
    chosen = (value or under["harness"]) if key == "harness" else now["harness"]
    agent = connectors.agent(chosen)
    if key != "harness":
        good = value is None or (agent.knows_model(value) if key == "model" else value in agent.efforts())
        if not good:
            has = [m for m, _, _ in agent.models(accounts.account_dir(repo, agent))] if key == "model" else agent.efforts()
            common.die(f"{agent.name} has no {key} '{value}'. It has {', '.join(has) or 'none'}")
        return {}
    missing = connectors.missing(agent)
    if missing:
        common.die(f"{agent.name} does not hold what pulsar needs: {'; '.join(missing)}")
    if value is not None:
        state = agent.state(accounts.account_dir(repo, agent))
        if not state.ready:
            common.die(f"{agent.name} is not ready: {state.reason}")
    fits = {"model": lambda m: not m or agent.knows_model(m), "effort": lambda e: not e or e in agent.efforts()}
    other = {"model": agent.model_for(now["model"]), "effort": agent.efforts()[-1] if agent.efforts() else ""}
    return {k: None if fits[k](under[k]) else other[k] for k in ("model", "effort") if not fits[k](now[k])}


def models_in_use(repo=""):
    """{coding agent: [model]} that the agents run with now, as set in the repository or on this machine."""
    used = {}
    for routine in routines.all_routines(repo or None):
        for step in routines.members(routine) if routine.get("constellation") else []:
            now = routines.in_constellation(step, routine["constellation"])
            models = used.setdefault(now.get("harness") or connectors.DEFAULT_AGENT, [])
            if now.get("model") and now["model"] not in models:
                models.append(now["model"])
    return used


def on_this_computer(account=None, repo=""):
    """What the connectors find here: what is installed, and what is configured. `account` is the one to
    look at with the default coding agent, instead of its own default. The models are those to choose
    from, and each one that an agent uses now, so that a present value is never missing."""
    agents, timers, used = [], [], models_in_use(repo)
    for id_, agent in connectors.AGENTS.items():
        folder = account if account and id_ == connectors.DEFAULT_AGENT else agent.default_account()
        state, lacks = agent.state(folder), connectors.missing(agent)
        if lacks:
            state.configured, state.why_not, state.fix = False, f"it does not hold what pulsar needs: {'; '.join(lacks)}", "Use another coding agent"
        models = agent.models(folder) if state.ready else []
        models += [(m, agent.model_name(m), False) for m in used.get(id_, []) if m not in [known for known, _, _ in models]]
        agents.append({"id": id_, "name": agent.name, "installed": state.installed, "version": state.version, "configured": state.configured,
                       "ready": state.ready, "why_not": state.reason, "unchecked": state.unchecked if state.installed else [],
                       "models": [{"id": m, "name": name, "checked": checked} for m, name, checked in models],
                       "efforts": agent.efforts()[::-1] if state.ready else [],
                       "accounts": [{"id": "a" + hashlib.sha256(str(p).encode()).hexdigest()[:8], "name": agent.account_name(p)} for p in agent.accounts()]})
    for id_, timer in connectors.TIMERS.items():
        state = timer.state()
        timers.append({"id": id_, "name": timer.name, "installed": state.installed, "version": state.version, "configured": state.configured,
                       "ready": state.ready, "why_not": state.reason})
    return {"agents": agents, "timers": timers}


def available(repo=""):
    """`available` of the state that the control page reads: the page's keys only, and no path of this computer."""
    found = on_this_computer(accounts.account_dir(repo) if repo else None, repo)
    return {"agents": [{**{k: a[k] for k in ("id", "name", "ready", "efforts")}, "why_not": a["why_not"].replace(str(Path.home()), "~"),
                        "models": [{"id": m["id"], "name": m["name"]} for m in a["models"]]} for a in found["agents"]],
            "accounts": [account for a in found["agents"] for account in a["accounts"]]}


def cmd_available(args):
    """What is installed and configured on this computer, and the one step that repairs what is not."""
    if args.repo:
        repo = args.repo
    else:
        origin = subprocess.run(["git", "remote", "get-url", "origin"], capture_output=True, text=True).stdout.strip()
        repo = routines.repo_slug(origin) if origin else ""
    if args.json and not args.details:
        print(json.dumps(available(repo), ensure_ascii=False, indent=2))
        return
    found = on_this_computer(accounts.account_dir(repo) if repo else None, repo)
    if args.json:
        print(json.dumps(found, ensure_ascii=False, indent=2))
        return
    for item in found["agents"] + found["timers"]:
        print(f"{'ready' if item['ready'] else 'NOT READY'}  {item['name']}" + (f" {item['version']}" if item["version"] else "")
              + (f": {item['why_not']}" if item["why_not"] else ""))
        if item.get("models"):
            print(f"  models: {', '.join(m['id'] + ('' if m['checked'] else ' (not checked)') for m in item['models'])}")
            print(f"  efforts: {', '.join(item['efforts'])}")
        if item.get("accounts"):
            print(f"  accounts with a login: {', '.join(a['name'] for a in item['accounts'])}")
        for line in item.get("unchecked", []):
            print(f"  not checked: {line}")
