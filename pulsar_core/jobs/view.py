"""What agents, the person and the page see of jobs and places: nicknames, and no private word."""
import json
import sys

from .. import common
from . import names, place as places, store, there

SHOWN = 50  # jobs, on the page
NOTE_SIGNS = 500


def spent(job):
    return store.ran_hours(job) if job["state"] in store.ACTIVE else job["ran"]


def line(job):
    """One job in one line."""
    done = f", {job['progress'][0]} of {job['progress'][1]}" if job["progress"] else ""
    return common.plain_line(f"{job['id']}  {job['state']:<8} {job['name'][:50]}  " + (f"#{job['issue']}  " if job["issue"] else "") + f"{job['place'] or 'no place yet'}  "
            f"{spent(job):.1f} of {job['hours']:g} h{done}" + (f"  ({job['note']})" if job["note"] else ""))


def whole(job):
    out = [line(job), f"command: {' '.join(job['run'])[:500]}", *(["commit: " + job["sha"]] if job["sha"] else [])]
    out += [f"results: {job['files']} files, `pulsar job result {job['id']}`"] if job["files"] else []
    out += [f"not brought: {why}" for why in job["missing"]]
    return "\n".join([*map(common.plain_line, out), "", "the end of its log:", *map(common.plain_line, job["tail"].splitlines()[-20:])])


def known_of(place):
    """What a person's file and the last look say of one place."""
    known, busy = there.facts(place), [j for j in store.active() if j["place"] == place.name]
    clean = there.names_at(place).clean
    taken = {g["uuid"] for j in busy for g in j["gpu"]}
    return {"name": place.name, "kind": place.kind, "about": clean(place.about), "jobs": len(busy), "jobs_most": place.limit("jobs"),
            "gpus": [{"name": clean(g["name"]), "gb": g["gb"], "used_gb": g["used_gb"], "taken": g["uuid"] in taken} for g in known.get("gpus", [])],
            "away": (known.get("away") or {}).get("since", ""), "needs_login": bool((known.get("away") or {}).get("login")),
            "ready": known.get("tested") == place.digest()}


def places_text(project):
    """What an agent needs to choose a place, and the method with it."""
    good, bad = places.every(project)
    out = []
    for place in good:
        one, limits = known_of(place), ", ".join(f"{key.replace('_', ' ')} {value:g}" for key, value in place.limits.items() if value)
        out += [f"{one['name']}: {one['about'] or place.kind}",
                *(["  not usable: " + ("it needs a login of the person" if one["needs_login"] else "the person did not test it yet")] if one["needs_login"] or not one["ready"] else []),
                f"  jobs there now: {one['jobs']}" + (f". Limits: {limits}" if limits else ""),
                *([f"  GPU: {g['name']}, {g['gb']:g} GB, {'taken by a job' if g['taken'] else str(g['used_gb']) + ' GB in use'}" for g in one["gpus"]]),
                f"  images: {', '.join(place.box.get('images', {})) or 'none, a job uses the programs of the computer'}",
                f"  data: {', '.join(f'/data/{name}' for name in place.data) or 'none'}",
                "  network inside a job: " + ("yes. A job can send away what it reads" if place.box.get("network") else "no")]
    if not out:
        return "This project has no place for jobs. The person connects one with `pulsar place add`." + (" Some files of places have a fault: `pulsar place list` tells the person." if bad else "")
    return "\n".join([*out, "", METHOD])


METHOD = """First a run of some seconds with `--wait`, to see that it works. Measure one step of it.
Estimate the hours from that, then start the long job. Write checkpoints and results into the folder of `--results`.
A job is stopped at 1.5 times its estimate. Its issue waits as `blocked`, and comes back when the job ended.
Then end your work on that issue: do not wait in the session."""


def cleaner(place):
    """What takes the private words out of a text about a job. Without a place (None), those of this computer."""
    return (there.names_at(place) if place else names.Names(names.words_here())).clean


def facts_of(job, place):
    """A job as the page has it. `most`: the hours after which it is stopped."""
    clean = cleaner(place)
    return {**{k: job[k] for k in ("id", "issue", "place", "state", "gpus", "progress", "asked", "started", "ended", "hours", "files")},
            "name": clean(job["name"]), "note": clean(job["note"])[:NOTE_SIGNS], "stopping": bool(store.stopping(job)),
            "most": round(there.allowed_seconds(job, place) / 3600 if place else 1.5 * job["hours"], 2)}


def for_page(repo, said=None):
    """`jobs` of state.json. Nothing here changes by the minute: each change is a commit to the page's repository.
    `said`: what the person and the agent said about a job, by its id."""
    out, known = [], {place.name: place for place in places.every()[0]}
    for job in reversed(store.every(repo)[-SHOWN:]):
        one = {**facts_of(job, known.get(job["place"])), "say": [], "thinking": False, "why": "", **(said or {}).get(job["id"], {})}
        try:
            json.dumps(one, ensure_ascii=False).encode()
            out.append(one)
        except ValueError as error:  # one bad record does not take the page from all projects
            print(f"{job['id']} is not shown on the page: {common.first_line(error)[:200]}", file=sys.stderr)
    return out


def places_for_page(project):
    shown = [known_of(place) for place in places.every(project)[0]]
    return [{**one, "gpus": [{key: gpu[key] for key in ("name", "gb", "taken")} for gpu in one["gpus"]]} for one in shown]
