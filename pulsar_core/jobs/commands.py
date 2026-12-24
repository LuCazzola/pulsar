"""`pulsar places` and `pulsar job`: in a session each asks the runner; in the person's terminal it answers itself."""
import json
import os
import time

from .. import asking, common
from . import asked, store, view

WAIT_MINUTES = 9  # one command of a session may run 10


def in_session():
    return bool(os.environ.get("PULSAR_SESSION"))


def cmd_places(_args):
    if in_session():
        return print(asking.send("jobs", act="places"))
    common.die("this is for an agent session. `pulsar place list` shows a person their places")


def cmd_start(args):
    asking.session_folder("job start")
    run = args.run[1:] if args.run[:1] == ["--"] else args.run
    given = {key: getattr(args, key) for key in ("issue", "name", "gpus", "gpu_gb", "cpus", "memory_gb", "hours", "image", "data", "results", "progress")}
    said = json.loads(asking.send("job", sha=asking.own_git("rev-parse", "HEAD").stdout.strip(), wanted=args.place, run=run, short=args.wait, **given))
    print(said["text"], flush=True)
    if not args.wait:
        return
    end = time.monotonic() + WAIT_MINUTES * 60
    while (state := asking.send("jobs", act="state", id=said["id"])) in store.ACTIVE:
        if time.monotonic() > end:
            common.die(f"{said['id']} is still {state} after {WAIT_MINUTES} minutes, and goes on: `pulsar job show {said['id']}`")
        time.sleep(2)
    print(asking.send("jobs", act="show", id=said["id"]))
    if state != "done":
        raise SystemExit(1)


def cmd_job(args):
    if in_session():
        return print(asking.send("jobs", act=args.action, **({"id": args.id} if args.action != "list" else {})))
    if args.action == "list":
        return print("\n".join(map(view.line, store.every())) or "no job yet")
    if args.action == "stop" and args.all:
        for job in store.active():
            print(asked.stop(job, "the person stopped all jobs"))
        return None
    job = store.load(args.id) or common.die(f"no job `{args.id}` here: `pulsar job list` shows them")
    if args.action == "result":
        return print(f"{store.folder(job['id']) / 'results'}\nwith a private name in them, not shown to agents: {store.folder(job['id']) / 'held'}")
    print({"show": view.whole, "log": asked.log, "stop": lambda j: asked.stop(j, "the person stopped it")}[args.action](job))


def going_on(repo):
    """What `pulsar pause` says of the jobs, which no pause ends. "" without one."""
    there = [j for j in store.active(repo) if j["place"]]
    return f"{len(there)} jobs go on: `pulsar job list`. `pulsar job stop --all` ends them" if there else ""

