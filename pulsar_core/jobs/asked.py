"""The runner's side of a session's requests about jobs (`desk.py` calls it). A request is data: each value is checked, the
code comes from the runner's own clone, and what the session gets back lies where it can read and not write."""
import json
import math
import os
import re
import shutil
from pathlib import Path

from .. import common, github_app, remote, repositories
from . import box, choose, issue, store, view

QUEUED_MOST = 20  # of one repository
WAIT_HOURS = 0.5
NAME = r"[^`<>@]{1,80}"
HOURS_LEAST = 0.01


def number(given, key, most, whole=False):
    value = given.get(key) or 0
    if type(value) not in (int, float) or not math.isfinite(value) or not 0 <= value <= most or whole and value != int(value):
        raise remote.No(f"`--{key.replace('_', '-')}` is a number from 0 to {most}")
    return int(value) if whole else value


def checked(given):
    """The agent's choices, or a refusal that says how to do it right."""
    one = {key: number(given, key, most, whole) for key, most, whole in
           (("gpus", 64, True), ("gpu_gb", 1000, False), ("cpus", 1024, False), ("memory_gb", 10_000, False), ("hours", 1000, False), ("issue", 10**9, True))}
    if one["hours"] < HOURS_LEAST:
        raise remote.No(f"give `--hours`, {HOURS_LEAST} or more, your estimate: measure one step in a short run with `--wait` first")
    if not isinstance(given.get("name"), str) or not given["name"].isprintable() or not re.fullmatch(NAME, given["name"]):
        raise remote.No("give `--name`, a few plain words, 80 signs at most")
    run = given.get("run")
    if not isinstance(run, list) or not run or not all(isinstance(w, str) and "\0" not in w for w in run) or sum(map(len, run)) > 20_000:
        raise remote.No("write the command after `--`: `pulsar job start ... -- python train.py`")
    out = given.get("results") or "out"
    if not isinstance(out, str) or not re.fullmatch(r"[\w.-]+(/[\w.-]+)*/?", out, re.A) or {".", "..", ".git", box.HOME} & set(out.split("/")):
        raise remote.No("`--results` is a folder inside the code, such as `out/`")
    form = given.get("progress") or ""
    if not isinstance(form, str) or form and not re.fullmatch(r"[^{}\n]{0,60}\{n\}[^{}\n\d]{1,20}\{of\}[^{}\n]{0,60}", form):
        raise remote.No("`--progress` is the form of a line of the log, such as `step {n}/{of}`")
    words = {key: given.get(key) or default for key, default in (("image", ""), ("wanted", "any"))}
    data = given.get("data") or []
    if not isinstance(data, list) or not all(isinstance(w, str) and re.fullmatch(r"[\w-]{0,40}", w) for w in (*words.values(), *data)):
        raise remote.No("`--image`, `--data` and `--place` are names that `pulsar places` lists")
    waited = given.get("short") is True
    if waited and one["hours"] > WAIT_HOURS:
        raise remote.No(f"a session waits for a job of {WAIT_HOURS:g} hours at most: start this one without `--wait`")
    if not waited and not one["issue"]:
        raise remote.No("give `--issue <n>`: the issue waits for the job, and gets its result")
    return {**one, **words, "name": given["name"], "run": run, "results": out.rstrip("/"), "form": form, "data": sorted(set(data)), "waited_for": waited}


def code_of(base, sha, branches, results):
    """A function that writes the files of a commit of the session's own pushed work: what git tracks, and no more."""
    if not re.fullmatch(r"[0-9a-f]{40}", sha) or not any(remote.git(base, "merge-base", "--is-ancestor", sha, tip, check=False).returncode == 0 for tip in branches):
        raise remote.No("a job runs a commit of your own work branch that is on GitHub. Commit, `pulsar push`, then start it")
    parts = results.split("/")
    for n in range(1, len(parts) + 1):
        there = remote.git(base, "ls-tree", sha, "--", "/".join(parts[:n]))
        if there and not there.startswith("040000 "):
            raise remote.No(f"`{'/'.join(parts[:n])}` is a file or a link in this commit. Name another folder with `--results`")

    def write(path):  # with no configuration of the person: a filter of theirs would run here
        if repositories.session_git(base, "archive", "--format=tar", f"--output={path}", sha).returncode != 0:
            raise remote.No("git could not pack this commit")
    return write


def start(desk, given, base, hands, mine):
    """Take a job into the queue. `mine`: how the names of the session's own branches begin."""
    routine, one = desk.routine, checked(given)
    repo, project = routine["repo"], "/".join(common.github_name(routine["url"]))
    if len([j for j in store.active(repo) if not j["place"]]) >= QUEUED_MOST:
        raise remote.No(f"{QUEUED_MOST} jobs of this project wait already: let some end first")
    tips = remote.git(base, "for-each-ref", "--format=%(objectname)", f"refs/remotes/origin/{mine}").split()
    sha = str(given.get("sha"))
    code = code_of(base, sha, tips, one["results"])
    whys = choose.reasons({**store.BLANK, **one, "project": project})
    if not whys or all(whys.values()):
        raise remote.No("no place takes this job. " + (". ".join(f"{name} {why}" for name, why in whys.items()) or view.places_text(project).splitlines()[0]))
    with desk.guard() as guard:
        labels = guard.session.get("labels", {})
    if one["issue"]:
        desk.claim(one["issue"], base, hands, "starting a job")
    job = store.new(code, **one, repo=repo, url=routine["url"], project=project, agent=desk.agent, sha=sha, labels=labels)
    try:
        if not one["waited_for"]:
            issue.wait_for(hands, job)
        store.queue(job)
    except BaseException:
        store.drop(job)
        raise
    store.look_now()
    return json.dumps({"id": job["id"], "text": f"{job['id']} is in the queue" + ("" if one["waited_for"] else f", and #{job['issue']} waits for it. Your work on that issue ends here: record it")})


def look(desk, given):
    """What asks nothing of GitHub, and works in a pause too: the places, and the jobs of this repository."""
    act, repo = given.get("act"), desk.routine["repo"]
    if act == "places":
        return view.places_text("/".join(common.github_name(desk.routine["url"])))
    if act == "list":
        return "\n".join(view.line(j) for j in store.every(repo)[-30:]) or "no job yet"
    job = store.load(given.get("id"))
    if not job or job["repo"] != repo:
        raise remote.No("this project has no such job: `pulsar job list` shows them")
    if act == "stop":
        desk.role(*github_app.WRITERS)
        return stop(job, f"the {desk.agent} stopped it")
    if act == "result":
        return hand_over(job, desk.answers)
    return {"show": view.whole, "state": lambda j: j["state"], "log": log}[act](job)


def stop(job, why):
    if job["state"] not in store.ACTIVE:
        return f"{job['id']} ended already: {job['state']}"
    store.stop(job, why)
    store.look_now()
    return f"{job['id']} is being stopped"


def log(job):
    file = store.folder(job["id"]) / "log"
    text = (file.read_text() if file.is_file() else job["tail"])[-100_000:]
    return "\n".join(map(common.plain_line, text.splitlines())) or "its log is empty"


def hand_over(job, answers):
    """The results, beside the working copy: the session reads them there, and no link of the session is in the way."""
    source, to = store.folder(job["id"]) / "results", Path(answers) / f"job-{job['id']}"
    if not source.is_dir() or not job["files"]:
        raise remote.No(f"{job['id']} has no results here" + (": it still runs" if job["state"] in store.ACTIVE else "") + "".join(f". Not brought: {why}" for why in job["missing"]))
    if not to.is_dir():
        shutil.copytree(source, to, copy_function=os.link)  # no second copy on the disk
    return "\n".join([f"{job['files']} files are in {to}. You can read them there: copy what you need.", *(f"not brought: {why}" for why in job["missing"])])


def put_away(answers):
    """At the end of a session: else the results would stay on the disk with its record."""
    for folder in Path(answers).glob("job-*"):
        shutil.rmtree(folder, ignore_errors=True)
