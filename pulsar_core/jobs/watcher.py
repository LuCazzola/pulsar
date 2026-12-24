"""One pass over all jobs: send what waits, look at what runs, bring back what ended, and say so on the issue. The timer
starts it each minute, under one lock. It costs no tokens. Each step can be done again after a crash: the job's folder at
the place says what was done."""
import concurrent.futures
import contextlib
import re
import shutil
import sys
import tarfile
import tempfile
import time

from .. import common, files, github_app, pause, remote
from ..bridge import trouble
from . import choose, issue, place as places, reach, results, store, there, trial

FAULT = "this computer had a fault with it. The person finds the words in the system's log of the timer `pulsar-jobs`"
LATE_SECONDS = 300  # after its time, the watcher ends a job that its place did not end
LOST_HOURS = 72  # without a sign of a place, or of a job at a place that answers
SILENT_HOURS = 1  # without a new line in the log: a sign that it may be stuck
GONE_HOURS = 0.1  # a job that its place does not know for so long: a start or an end can take a moment
QUEUE_DAYS = 7
TRIES = 60
TAIL_SIGNS = 8000  # of the log, in the job's record
ROOM_BYTES = 5_000_000_000
QUICK_SECONDS = 3  # between two looks while a session waits for a short job
EXITS = {124: "out of time: it reached 1.5 times its estimate, or the limit of the place. Save checkpoints, and estimate from a measured step", 125: "the box did not start",
         126: "the box or the command cannot be run", 127: "the box or the command was not found", 137: "it was killed: most often it used too much memory", 143: "it was ended from outside"}


def cmd_look(_args):
    lock = common.lock_of("jobs.lock", wait=False)
    if lock is None:  # another pass runs, and the timer comes back
        return
    began, last = common.INSTALLED.resolve(), 0.0
    try:
        while True:
            if whole := time.monotonic() - last > 55 or not last:  # a cluster is asked at most once a minute
                last = time.monotonic()
            look(whole)
            if common.INSTALLED.resolve() != began or not any(job["waited_for"] for job in store.active()):
                return
            time.sleep(QUICK_SECONDS)
    finally:
        lock.close()


@contextlib.contextmanager
def alone(job):
    """What goes wrong with one job holds up no other, and the person hears of it."""
    try:
        yield
    except Exception as error:  # noqa: BLE001 - whatever it is, the other jobs go on
        fault(job, error)
        with contextlib.suppress(Exception):
            trouble.note(job["repo"], f"job-{job['id']}", f"The job {job['id']}: {FAULT}", days=1)


def fault(job, error):
    """The words of an error can hold paths and names of this computer, so only the person's own log has them."""
    print(f"{job['id']}: {type(error).__name__}: {common.plain_line(common.first_line(error))[:300]}", file=sys.stderr)
    return FAULT


def save(job):
    """The one way of a job's texts out of the watcher: agents, issues and the page read this record."""
    with contextlib.suppress(places.Bad):  # without its file nothing new comes from a place, only sentences of ours
        clean = there.names_at(places.read(job["place"])).clean
        job.update(note=clean(job["note"]), missing=[clean(why) for why in job["missing"]])
    store.save(job)


def look(whole=True):
    """`whole`: all jobs, and not only the short ones that a session waits for."""
    jobs = [job for job in store.active() if whole or job["waited_for"]]
    for job in jobs:
        if not job["place"]:
            with alone(job):
                find_place(job)
    there_now = {}
    for job in jobs:
        if job["place"] and job["state"] in store.ACTIVE:
            there_now.setdefault(job["place"], []).append(job)
    with concurrent.futures.ThreadPoolExecutor(8) as pool:  # one slow place does not hold up the others
        list(pool.map(lambda one: at_place(*one), there_now.items()))
    for job in store.every():
        if not job["told"]:
            with alone(job):
                tell(job)
    store.tidy()
    store.keep_timer()


def end(job, state, note):
    """`note`: a sentence of ours, or words that the place's names were taken out of."""
    job.update(state=state, note=note, ended=store.now(), told=not job["issue"] or job["waited_for"], tries=0)
    job["ran"] = store.ran_hours(job)
    (store.folder(job["id"]) / "code.tar").unlink(missing_ok=True)
    save(job)
    if job["test"]:
        with contextlib.suppress(places.Bad):  # its file is gone or has a fault, and takes no job
            trial.judge(job)


def find_place(job):
    if why := store.stopping(job):
        return end(job, "stopped", why)
    if store.hours_since(job["asked"]) > QUEUE_DAYS * 24:
        return end(job, "failed", f"no place had room for it in {QUEUE_DAYS} days: {job['note']}")
    if job["repo"] and pause.on(job["repo"]):
        return waits(job, "pulsar is paused here")
    said = []
    for place in choose.candidates(job):
        try:
            known = there.look(place)
            why, gpus = choose.too_small(job, place, known), []
            if not why:
                why, gpus = choose.full(job, place, known, [j for j in store.active() if j["place"] == place.name])
        except (reach.Away, reach.Refused) as error:
            why = f"cannot be used now: {error}"
        if not why:
            job.update(state="sending", place=place.name, gpu=gpus, folder=there.folder_of(job, place), note="the code goes there")
            return save(job)
        said.append(f"{place.name} {why}")
    return waits(job, "; ".join(said) or "no place is there for it now")


def waits(job, note):
    if job["note"] != note:
        job["note"] = note
        save(job)


def at_place(name, jobs):
    """Everything about the jobs of one place. What goes wrong with one of them holds up no other."""
    try:
        place = places.read(name)
        words = there.queue_of(place, jobs)
    except Exception as error:  # noqa: BLE001 - noted for each of its jobs
        for job in jobs:
            with alone(job):
                unseen(job, error)
        return
    for job in jobs:
        with alone(job):
            at_work(job, place, words)


def at_work(job, place, words):
    """One step of one job, and what is noted when it fails."""
    try:
        step(job, place, words.get(job["id"], ""))
        if job["unseen"]:
            job["unseen"] = ""
            heard(job)
    except reach.Away as error:
        if job["state"] == "sending" and not job["begun"]:  # nothing was started there, so another place can have it
            back(job, f"{place.name} cannot be used now: {error}")
        else:
            unseen(job, error)
    except reach.Refused as error:
        end(job, "failed", str(error))
        with contextlib.suppress(reach.Away, reach.Refused):
            there.remove(job, place)
    except Exception as error:  # noqa: BLE001 - noted, and tried again at the next pass
        if job["state"] == "sending" and not job["begun"]:
            end(job, "failed", fault(job, error))
        else:
            unseen(job, error)
    save(job)


def back(job, note):
    """Nothing was started there, so another place can have it."""
    job.update(state="queued", place="", gpu=[], folder="", note=note)


def unseen(job, why):
    """No word of the job. It may well go on, so it is not started again, and it is lost only after a long time. A
    login that ended says nothing about the job."""
    job["unseen"] = job["unseen"] or store.now()
    login = isinstance(why, reach.Away) and why.login
    if store.hours_since(job["unseen"]) > LOST_HOURS and not login:
        return end(job, "lost", f"no sign of it in {LOST_HOURS} hours")
    known = str(why) if isinstance(why, (reach.Away, reach.Refused)) else "its file has a fault: the person runs `pulsar place list`" if isinstance(why, places.Bad) else fault(job, why)
    job["note"] = f"not seen since {job['unseen'][:16]}: {known}"
    save(job)
    if job["repo"]:
        trouble.note(job["repo"], f"place-{job['place']}", f"No word from the place {job['place']}. {job['note'][:1].upper()}{job['note'][1:]}. " + (
            f"Run `pulsar place login {job['place']}`" if login else "Its jobs may still run"), days=1)


def heard(job):
    if job["repo"]:
        trouble.note(job["repo"], f"place-{job['place']}")


def step(job, place, word):
    if job["state"] == "sending":
        why, bar = store.stopping(job), there.barred(job, place)
        if not job["begun"] and why:
            return end(job, "stopped", why)
        if not job["begun"] and bar:
            return back(job, f"{place.name} {bar}")
        if why or bar:  # it may run there or not: the place ends it, or notes that it never starts
            store.stop(job, why or f"{place.name} {bar}")
            there.stop(job, place)
            job.update(state="running", note="is being stopped")
            return None
        if not job["begun"]:
            there.send(job, place)
            job["begun"] = True  # noted first: from here on the job can run, whatever we hear
            save(job)
        there.start(job, place)
        job.update(state="queued" if place.kind == "slurm" else "running", note="")
        return None
    found = there.state(job, place, word)
    job["number"] = found["number"] or job["number"]
    if found["is"] in ("none", "gone"):
        job["gone"] = job["gone"] or store.now()
        if why := store.stopping(job):
            there.stop(job, place)
        if store.hours_since(job["gone"]) < GONE_HOURS:
            return None
        return end(job, "stopped", why) if why else end(job, "lost", "its place does not know it any more, such as after a new start of the computer")
    if found["is"] == "ended":
        return bring_back(job, place, found)
    if store.ran_hours(job) * 3600 > there.allowed_seconds(job, place) + LATE_SECONDS and not store.stopping(job):
        store.stop(job, EXITS[124])  # its place did not end it at its time
    if why := store.stopping(job):  # at each look: the first one can come before the job has begun to run
        there.stop(job, place)
    limit = place.limit("disk_gb")
    if limit and found["kb"] > limit * 1e6 and not why:
        store.stop(job, f"it used more than {limit:g} GB of the disk")
    job.update(gone="", tail=found["log"][-TAIL_SIGNS:], progress=progress(job, found["log"]) or job["progress"])
    if found["is"] == "waits":
        job.update(state="queued", note="waits in the queue of the place")
        return None
    job.update(state="running", started=job["started"] or store.now(), note="is being stopped" if why else "")
    job["ran"] = store.ran_hours(job)
    if (found["silent"] or 0) > SILENT_HOURS * 3600:
        job["note"] = f"no new line in its log for {found['silent'] // 3600} hours"
        if not job["stuck"] and job["issue"]:
            job.update(stuck=True, told=False, tries=0)
    return None


def progress(job, log):
    """[done, of] of the last line that has the form that the agent named, such as `step {n}/{of}`. A form and no
    pattern: the runner reads it with no work that an agent could make endless."""
    if not job["form"]:
        return None
    form = re.escape(job["form"]).replace(r"\{n\}", r"(\d{1,12})").replace(r"\{of\}", r"(\d{1,12})")
    found = re.findall(form, log)
    return [int(n) for n in found[-1]] if found else None


def bring_back(job, place, found):
    """The log and the results come here, then the job's folder at the place goes."""
    log = there.state(job, place, whole=True)["log"]
    files.write_whole(store.folder(job["id"]) / "log", log)
    job.update(tail=log[-TAIL_SIGNS:], progress=progress(job, log) or job["progress"])
    if not (missing := results_of(job, place)):
        there.remove(job, place)
    job["missing"] += missing
    job["started"] = job["started"] or store.now()
    if found["code"] == 0:
        end(job, "done", "")
    elif why := store.stopping(job):
        end(job, "stopped", why)
    else:
        end(job, "failed", found["why"] or EXITS.get(found["code"], "it ended with no exit code" if found["code"] is None else f"exit code {found['code']}"))


def results_of(job, place):
    """Take the results. Returns why they were not taken: then they stay at the place."""
    folder = store.folder(job["id"])
    if shutil.disk_usage(folder).free < 2 * place.result_bytes() + ROOM_BYTES:
        return ["this computer has too little room on its disk for the results. They stay at the place"]
    try:
        with tempfile.TemporaryFile(dir=folder) as archive:
            there.fetch(job, place, archive)
            archive.seek(0)
            got = results.unpack(archive, folder / "results", there.names_at(place), place.result_bytes())
    except reach.Away:
        raise
    except Exception as error:  # noqa: BLE001 - whatever an archive of an enemy does: nothing of it is kept
        shutil.rmtree(folder / "results", ignore_errors=True)
        why = str(error) if isinstance(error, (reach.Refused, results.Unsafe)) else "they are no whole archive" if isinstance(error, tarfile.TarError) else fault(job, error)
        return [f"the results were not taken: {why}. They stay at the place"]
    job["files"] = got["files"]
    job["missing"] = [f"{len(got['left'])} entries that are no plain file with a plain name, such as {got['left'][0]}"] if got["left"] else []
    job["missing"] += [f"{name} holds a private name of the place, so the person has it" for name in got["held"][:10]]
    return []


def tell(job):
    if pause.on(job["repo"]):  # then nothing goes to GitHub
        return
    try:
        with remote.Hands(job) as hands:
            issue.tell(hands, job)
        job["told"] = True
    except (remote.No, github_app.AppError, *remote.FAULTS) as error:
        job["tries"] += 1
        print(f"{job['id']}: GitHub was not told: {common.first_line(error)[:200]}", file=sys.stderr)
        if job["tries"] >= TRIES:
            job["told"] = True
            trouble.note(job["repo"], f"job-{job['id']}", f"The issue #{job['issue']} was not told that its job {job['id']} ended", days=3)
    save(job)
