"""The jobs of this computer: one folder for each in the runner's state, with `job.json`, written whole. After its
creation only the watcher writes that file, under one lock; who wants a job stopped leaves the file `stop` beside it."""
import copy
import datetime as dt
import json
import re
import shutil
import uuid

from .. import common, connectors, files, routines

ACTIVE = ("queued", "sending", "running")
KEEP_DAYS = 30
TIMER = "jobs"


# What a job starts with. `begun`: the place was asked to start it. `was`: the state that its issue goes back to.
# `test`: the digest of the place that this job tests.
BLANK = {"repo": "", "url": "", "project": "", "issue": 0, "agent": "", "sha": "", "labels": {}, "was": "", "test": "", "waited_for": False,
         "wanted": "any", "gpus": 0, "gpu_gb": 0, "cpus": 0, "memory_gb": 0, "image": "", "data": [], "form": "",
         "state": "queued", "note": "waits to be sent", "place": "", "folder": "", "number": "", "gpu": [], "begun": False, "stop_sent": False, "stuck": False,
         "gone": 0, "unseen": "", "started": "", "ended": "", "ran": 0.0, "tail": "", "progress": None, "files": 0, "missing": [], "told": True, "tries": 0}


def folder(job_id=""):
    return common.STATE / "jobs" / job_id


def load(job_id):
    """The job, or None: also for a name that is none, and for a record that is not whole."""
    found = files.load(folder(job_id) / "job.json", {}) if re.fullmatch(r"j[0-9a-f]{8}", str(job_id)) else {}
    return {**copy.deepcopy(BLANK), **found} if {"id", "asked", "name", "run", "hours", "results"} <= found.keys() else None


def every(repo=None):
    """The jobs, the oldest first."""
    found = filter(None, (load(p.name) for p in folder().glob("j*")))
    return sorted((j for j in found if repo is None or j["repo"] == repo), key=lambda j: j["asked"])


def active(repo=None):
    return [j for j in every(repo) if j["state"] in ACTIVE]


def save(job):
    files.write_whole(folder(job["id"]) / "job.json", json.dumps(job))


def new(code, **given):
    """A new job, not in the queue yet. `code(path)` writes its files as a tar."""
    job = {"id": f"j{uuid.uuid4().hex[:8]}", "asked": now(), **copy.deepcopy(BLANK), **given}
    folder(job["id"]).mkdir(mode=0o700, parents=True)
    code(folder(job["id"]) / "code.tar")
    return job


def queue(job):
    """From here on the watcher has it."""
    save(job)
    keep_timer()


def drop(job):
    shutil.rmtree(folder(job["id"]), ignore_errors=True)


def stop(job, why):
    files.write_whole(folder(job["id"]) / "stop", why)


def stopping(job):
    """Why somebody wants the job to end, "" when nobody does."""
    try:
        return (folder(job["id"]) / "stop").read_text()
    except OSError:
        return ""


def now():
    return dt.datetime.now(dt.timezone.utc).isoformat(timespec="microseconds")


def hours_since(moment):
    return (dt.datetime.now(dt.timezone.utc) - dt.datetime.fromisoformat(moment)).total_seconds() / 3600


def ran_hours(job):
    """How long the job runs or ran."""
    return max(0.0, hours_since(job["started"]) - (hours_since(job["ended"]) if job["ended"] else 0)) if job["started"] else 0.0


def keep_timer():
    """The watcher's timer is there while a job needs it. A job is written before this looks, so none is missed."""
    lock, timer = common.lock_of("jobs-timer.lock", wait=True), connectors.timer()
    try:
        needed = any(j["state"] in ACTIVE or not j["told"] for j in every())
        if needed and not timer.has(TIMER):
            timer.install(TIMER, [common.INSTALLED, "job-look"], {"PATH": routines.unit_path()}, "*-*-* *:*:00", exact=True, hours=12)
        elif not needed and timer.has(TIMER):
            timer.remove(TIMER)
    finally:
        lock.close()


def look_now():
    """A pass of the watcher at once, beside this process."""
    routines.start_apart(f"jobs-{uuid.uuid4().hex[:6]}", "job-look")


def tidy():
    """The folders of jobs that ended long ago."""
    for job in every():
        if job["state"] not in ACTIVE and job["told"] and hours_since(job["ended"]) > KEEP_DAYS * 24:
            drop(job)
