"""What the runner asks of a place, and what it remembers of one: the facts that the place told, whether it answers, and
whether its box passed the test. Each answer has a fixed form and is read as data; all other text leaves here without
private words."""
import json
import re
import threading
from pathlib import PurePosixPath

from .. import common, connectors, files, places as closed, routines
from . import box, names, place as places, reach, store

LOOK, MOVE = 90, 4 * 3600  # seconds for a question, and for code or results
LOG_BYTES = 200_000  # of a running job's log, for one look
LOG_WHOLE = 5_000_000  # of its log when it ended
WAITS = ("PENDING", "CONFIGURING", "REQUEUED", "SUSPENDED", "RESIZING")
RUNS = ("RUNNING", "COMPLETING", "STAGE_OUT", "SIGNALING")
ENDS = {"TIMEOUT": "out of time", "OUT_OF_MEMORY": "out of memory", "NODE_FAIL": "a computer of the place failed", "PREEMPTED": "the place gave its turn to another job",
        "CANCELLED": "somebody or the place ended it", "DEADLINE": "out of time", "BOOT_FAIL": "a computer of the place failed"}
_notes = threading.Lock()  # the watcher looks at several places at once


def facts_file(name):
    return store.folder("places") / f"{name}.json"


def facts(place):
    return files.load(facts_file(place.name), {})


def note(place, **new):
    with _notes:
        files.write_whole(facts_file(place.name), json.dumps({**facts(place), **new}))


def forget(name):
    facts_file(name).unlink(missing_ok=True)


def names_at(place, *hosts):
    known = facts(place)
    return names.Names(names.words_of(place, {**known, "hosts": [*known.get("hosts", []), *hosts]}))


def ask(place, act, *values, **more):
    """`reach.ask`, with the note whether the place answers. A refusal comes without private words."""
    try:
        said = reach.ask(place, act, *values, **more)
    except reach.Away as why:
        known = facts(place)
        note(place, away={"since": known["away"]["since"] if known.get("away") else store.now(), "why": str(why), "login": why.login})
        raise
    except reach.Refused as why:
        raise reach.Refused(names_at(place).clean(common.plain_line(why))[:400]) from None
    if facts(place).get("away"):
        note(place, away=None)
    return said


def lines_of(said):
    """[(key, value)] of an answer that has one fact on each line."""
    return [tuple(line.split(" ", 1)) for line in said.decode(errors="replace").splitlines() if " " in line]


def opened(place):
    """The folders that pulsar or a job uses there: that of the jobs first, then what a job can read."""
    return [place.private.get("folder") or str(store.folder("here")), *place.data.values(), *place.box.get("programs", [])]


def look(place):
    """Ask the place what it is and what is free there."""
    said = lines_of(ask(place, "look", *opened(place), seconds=LOOK))
    one = dict(said)
    numbers = {key: int(one[key]) for key in ("uid", "gid", "free_kb") if re.fullmatch(r"\d{1,18}", one.get(key, ""))}
    if len(numbers) != 3 or not re.fullmatch(r"(/[\w.+-]+)+", one.get("home", ""), re.A):
        raise reach.Refused("the place did not say its user, its home folder and its free room")
    minors = dict(v.split(" ") for k, v in said if k == "minor" and re.fullmatch(r"GPU-[\w-]+ \d{1,3}", v))
    gpus = [re.split(", *", v, maxsplit=4) for k, v in said if k == "gpu"]
    known = dict(at=store.now(), home=one["home"], real=[v for k, v in said if k == "real"], user=one.get("user", ""), **numbers, has=[v for k, v in said if k == "has"],
                 hosts=list(dict.fromkeys([*(v for k, v in said if k == "host" and v), *reach.own_names(place)])),
                 gpus=[{"index": int(g[0]), "uuid": g[1], "minor": int(minors.get(g[1], g[0])), "gb": round(int(g[2]) / 1024, 1), "used_gb": round(int(g[3]) / 1024, 1), "name": common.plain_line(g[4])[:60]}
                       for g in gpus if len(g) == 5 and all(n.isdigit() for n in (g[0], g[2], g[3])) and re.fullmatch(r"GPU-[\w-]+", g[1])])
    note(place, **known)
    return facts(place)


def unfit(place, known):
    """Why no job may go to a place, whatever the job is; "" when jobs may."""
    if not known.get("home"):
        return "nobody tested this place yet"
    if known["uid"] == 0:
        return "the user there is root, and a job of root is not closed in: use another user"
    if names.Names(names.words_of(place, known)).clean(place.name) != place.name:
        return "its nickname holds a private word, such as the name of the computer: give the file another name"
    needs = {"apptainer": ("apptainer", "singularity")}.get(place.box["kind"], (place.box["kind"],))
    if not set(needs) & set(known["has"]) and place.kind != "slurm":  # there, the computer that people log in to can lack it
        return f"`{place.box['kind']}` is not installed there, and no job runs without a box"
    tools = {"tar", "timeout", "du", "sha256sum", *(("sbatch", "squeue", "scancel") if place.kind == "slurm" else ("flock", "setsid"))}
    if tools - set(known["has"]):
        return f"these programs are missing there: {', '.join(sorted(tools - set(known['has'])))}"
    return opens_too_much(place, known)


def opens_too_much(place, known):
    """Why a folder of the file gives a job more than it says; "" when none does. Each is compared as it is written, and
    as the place has it after its links."""
    written = [places.at_home(path, known["home"]) for path in opened(place)]
    if len(known.get("real", [])) != len(written) + 1 or not all(path.startswith("/") for path in known["real"]):
        return "the place did not say where the folders of its file lead"
    forms = lambda n: {PurePosixPath(written[n]), PurePosixPath(known["real"][n + 1])}  # noqa: E731
    over = lambda inner, outer: any(i.is_relative_to(o) for i in inner for o in outer)  # noqa: E731
    homes, own = {PurePosixPath(known["home"]), PurePosixPath(known["real"][0])}, forms(0)
    held = {home / path[2:] for home in homes for path in (*closed.KEYS, *closed.KEY_FILES, "~/.config/pulsar", "~/.local/share/pulsar")}
    held |= {PurePosixPath(p) for at in (common.STATE, common.SECRETS) for p in (at, at.resolve())} if place.kind == "here" else set()
    if over(homes, own):
        return "`private.folder` holds the home folder: name a folder for pulsar alone"
    for n, path in enumerate(opened(place)[1:], 1):
        if over(homes, forms(n)) or over(forms(n), held) or over(held, forms(n)):
            return f"`{path}` opens a home folder or a login to a job. Name the folder with the data or the programs alone"
        if over(forms(n), own) or over(own, forms(n)):
            return f"`{path}` opens the folder of the jobs to a job. Name another folder"
    return ""


def barred(job, place):
    """Why this job may not run at a place as its file is now; "" when it may. Asked again just before the start: the
    person can have changed the file since."""
    known = facts(place)
    if unfit(place, known):
        return "is not ready: `pulsar place test` tells the person why"
    if (job["test"] or known.get("tested")) != place.digest():
        return "was not tested since its file changed: the person runs `pulsar place test`"
    return "" if job["test"] or place.serves(job["project"]) else "is not for this project any more"


def folder_of(job, place):
    return f"{places.at_home(place.private.get('folder') or str(store.folder('here')), facts(place)['home'])}/{job['id']}"


def allowed_seconds(job, place):
    """Half as much again as the agent's estimate, and never more than the person's limit."""
    return max(1, int(3600 * min(1.5 * job["hours"], place.limit("hours") or float("inf"))))  # `timeout 0` would be no limit


def send(job, place):
    with open(store.folder(job["id"]) / "code.tar", "rb") as code:
        ask(place, "take", job["folder"], job["results"], box.HOME, data=code, seconds=MOVE)


def start(job, place):
    """Start it. Asked again, the place starts nothing twice."""
    folder, seconds, cluster = job["folder"], allowed_seconds(job, place), []
    job = {**job, **{key: job[key] or place.limit(key) for key in ("cpus", "memory_gb")}}  # the agent named none: the person's limit holds
    text = box.launcher(job, place, folder, facts(place), seconds)
    if place.kind == "slurm":
        given = {"account": place.private.get("account"), "partition": place.private.get("partition"), "qos": place.private.get("qos"), "gres": job["gpus"] and f"gpu:{job['gpus']}",
                 "cpus-per-task": job["cpus"] and f"{max(1, int(job['cpus']))}", "mem": job["memory_gb"] and f"{max(1, int(job['memory_gb'] * 1000))}M"}
        cluster = ["--parsable", f"--job-name=pulsar-{job['id']}", "--nodes=1", "--ntasks=1", f"--time={seconds // 60 + 2}", "--no-requeue", "--export=NONE",
                   f"--chdir={folder}", "--output=/dev/null", "--error=/dev/null", *(f"--{key}={value}" for key, value in given.items() if value)]
    how = {"here": "own", "ssh": "apart", "slurm": "cluster"}[place.kind]
    if ask(place, "start", folder, how, text, *cluster, seconds=LOOK).strip() == b"new" and how == "own":
        # As a unit of its own: what a timer's program starts ends with that program.
        connectors.timer().start_detached(f"job-{job['id']}", ["/bin/sh", f"{folder}/run"], {"PATH": routines.unit_path()})


def queue_of(place, jobs):
    """{job id: the cluster's word} for all jobs of a cluster, with one question. A job that it does not know has none."""
    numbers = {job["number"]: job["id"] for job in jobs if job.get("number")}
    if place.kind != "slurm" or not numbers:
        return {}
    said = [li.split("|") for li in ask(place, "queue", ",".join(numbers), seconds=LOOK).decode(errors="replace").splitlines()]
    known = {}
    for kind in ("past", "queue"):  # what runs or waits now is newer than the records
        known.update({numbers[one[1]]: re.sub(r"[^A-Z_].*", "", one[2]) for one in said if len(one) == 3 and one[0] == kind and one[1] in numbers})
    return known


def state(job, place, word="", whole=False):
    """What the job does: {"is": "none", "waits", "runs", "ended" or "gone", "code", "why", "log", "silent", "kb", "full"}."""
    measure = "measure" if place.limit("disk_gb") else ""
    most = LOG_WHOLE if whole else LOG_BYTES
    said = ask(place, "state", job["folder"], measure, most, most=most + 300_000, seconds=LOOK)
    head, _, tail = said.partition(b"\ntail\n")
    one = dict(lines_of(head))
    number = lambda key: int(one[key]) if re.fullmatch(r"\d{1,15}", one.get(key, "")) else None  # noqa: E731
    now, code, size = one.get("state"), number("code"), number("log") or 0
    found = {"is": {"none": "none", "alive": "runs", "ended": "ended"}.get(now, "gone"), "code": code, "why": "", "silent": number("silent"), "kb": number("kb") or 0,
             "number": sent[1] if (sent := re.fullmatch(r"(\d{1,12})(;[\w.-]{1,64})?", one.get("number", ""), re.A)) else ""}  # `sbatch` can add its cluster
    if place.kind == "slurm" and found["is"] == "gone" and word:
        found["is"] = "waits" if word in WAITS else "runs" if word in RUNS else "gone" if word == "COMPLETED" else "ended"
        found["why"] = ENDS.get(word, "") if found["is"] == "ended" else ""
    found["log"] = names_at(place, one.get("where", "")).of_log(tail, size <= most, found["is"] not in ("runs", "waits"))
    return found


def stop(job, place):
    ask(place, "stop", job["folder"], seconds=LOOK)


def fetch(job, place, file):
    """The results as a tar, into the open `file`."""
    most = place.result_bytes()
    ask(place, "out", job["folder"], most // 1000, into=file, most=most + 50_000_000, seconds=MOVE)


def remove(job, place):
    ask(place, "remove", job["folder"], seconds=600)
