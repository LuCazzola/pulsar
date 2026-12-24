"""Which place takes a job: the first in the person's order that may, that is large enough and that has room now."""
from . import place as places
from . import store, there

FREE_SHARE = 0.1  # a GPU with less of its memory in use is free, when the agent did not say how much it needs


def too_small(job, place, known):
    """Why this job never fits there, "" when it does. Agents read it."""
    if there.unfit(place, known):
        return "is not ready: `pulsar place test` tells the person why"
    if known.get("tested") != place.digest() and not job["test"]:
        return "was not tested since its file changed: the person runs `pulsar place test`"
    images = place.box.get("images", {})
    if job["image"] not in (images or {"": ""}):
        return f"needs `--image`, one of {', '.join(images)}" if images else "has no images: leave `--image` out"
    if missing := [d for d in job["data"] if d not in place.data]:
        return f"does not have the data {', '.join(missing)}"
    for key, word in (("gpus", "GPUs"), ("cpus", "CPUs"), ("memory_gb", "GB of memory"), ("hours", "hours")):
        if place.limit(key) and job[key] > place.limit(key):
            return f"allows {place.limit(key):g} {word} for a job"
    if place.kind != "slurm" and len([g for g in known["gpus"] if g["gb"] >= job["gpu_gb"]]) < job["gpus"]:
        return f"has {len(known['gpus'])} GPUs" + (f" of {max(g['gb'] for g in known['gpus']):g} GB" if known["gpus"] else "")
    return ""


def gpu_hours(place):
    """What its jobs of the last 7 days used; one that runs counts with all the time that it may take."""
    jobs = [j for j in store.every() if j["place"] == place.name and j["started"] and (not j["ended"] or store.hours_since(j["ended"]) < 7 * 24)]
    return sum(j["gpus"] * (store.ran_hours(j) if j["ended"] else max(1.5 * j["hours"], store.ran_hours(j))) for j in jobs)


def full(job, place, known, busy):
    """(why it has no room now or "", the GPUs for the job). `busy`: the jobs that are there."""
    if place.limit("jobs") and len(busy) >= place.limit("jobs"):
        return f"runs {len(busy)} jobs, its limit", []
    if place.limit("gpu_hours_week") and gpu_hours(place) + 1.5 * job["hours"] * job["gpus"] > place.limit("gpu_hours_week"):
        return f"has used {gpu_hours(place):.0f} of its {place.limit('gpu_hours_week'):g} GPU hours in 7 days", []
    if place.limit("disk_gb") and place.kind != "slurm" and known["free_kb"] / 1e6 < place.limit("disk_gb"):
        return "has too little room on its disk", []
    if place.kind == "slurm" or not job["gpus"]:
        return "", []
    taken = {g["uuid"] for other in busy for g in other["gpu"]}
    free = [g for g in known["gpus"] if g["uuid"] not in taken and (
        g["gb"] - g["used_gb"] >= job["gpu_gb"] if job["gpu_gb"] else g["used_gb"] <= FREE_SHARE * g["gb"])]
    return ("", free[:job["gpus"]]) if len(free) >= job["gpus"] else (f"has {len(free)} free GPUs of {len(known['gpus'])}", [])


def candidates(job):
    """The places that the agent's word allows, in the person's order. A cluster has a queue, so no session waits for it."""
    found = [places.read(job["wanted"])] if job["test"] else places.every(job["project"])[0]
    return [p for p in found if job["wanted"] in ("any", p.name) and not (job["waited_for"] and p.kind == "slurm")]


def reasons(job):
    """{nickname: why the job never fits}, for the places that it could go to; "" for one that takes it."""
    return {p.name: too_small(job, p, there.facts(p)) for p in candidates(job)}
