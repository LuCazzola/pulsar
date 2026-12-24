"""`pulsar place`: what the person does once for each place, in a terminal. No agent session gets past `mine`."""
import json
import re
import time

from .. import common, files, paint, terminal
from . import names, place as places, reach, store, there, trial, view, watcher

EXPLAINED = """# A place where agents may run jobs. Agents read `about` and the names of images, data and limits, and nothing of [private].
# After a change of [private], [box] or [data], run `pulsar place test {name}` again: no job goes there before.
"""


def mine():
    if not terminal.at_terminal():
        common.die("this is for a person at a terminal: it opens a way to another computer")


def read(name):
    try:
        return places.read(name)
    except places.Bad as why:
        common.die(why)


def toml(table):
    """The settings as the text of a TOML file. JSON writes a text and a list of texts as TOML does."""
    plain = [f"{key} = {json.dumps(value, ensure_ascii=False)}" for key, value in table.items() if not isinstance(value, dict)]
    return "\n".join([*plain, *(f"\n[{key}]\n" + "\n".join(f"{k} = {json.dumps(v, ensure_ascii=False)}" for k, v in value.items() if not isinstance(v, dict))
                                + "".join(f"\n[{key}.{k}]\n" + "\n".join(f"{n} = {json.dumps(p)}" for n, p in v.items()) for k, v in value.items() if isinstance(v, dict))
                                for key, value in table.items() if isinstance(value, dict)), ""])


def pairs(given, what):
    if wrong := [one for one in given if not re.fullmatch(rf"{places.NICKNAME}=.+", one)]:
        common.die(f"`{what} {wrong[0]}`: write {what} <short name>=<value>")
    return dict(one.split("=", 1) for one in given)


def cmd_add(args):
    """Write the file, sign in, look, and test the box."""
    mine()
    if places.file_of(args.name).exists():
        common.die(f"{places.file_of(args.name)} is there already: change it, then run `pulsar place test {args.name}`")
    private = {key: getattr(args, key) for key in ("ssh", "folder", "account", "partition", "qos", "hide") if getattr(args, key)}
    kind = "slurm" if args.slurm else "ssh" if args.ssh else "here"
    box = {"kind": args.box or ("apptainer" if args.slurm else "docker" if args.image else "bwrap"), "network": args.network, **({"programs": args.programs} if args.programs else {}),
           **({"images": pairs(args.image, "--image")} if args.image else {})}
    given = {"kind": kind, "projects": args.project, "about": args.about, "private": private, "box": box, "data": pairs(args.data, "--data"), "limits": {"jobs": args.jobs, "hours": args.hours, "result_gb": 2}}
    places.folder().mkdir(mode=0o700, parents=True, exist_ok=True)
    files.write_whole(places.file_of(args.name), EXPLAINED.format(name=args.name) + toml(given), mode=0o600)
    try:
        places.read(args.name)
    except places.Bad as why:
        places.file_of(args.name).unlink()
        common.die(why)
    print(f"written: {places.file_of(args.name)}")
    cmd_test(args)


def cmd_login(args):
    mine()
    place = read(args.name)
    if place.kind == "here":
        common.die(f"{place.name} is this computer: it needs no login")
    if not reach.sign_in(place):
        common.die(f"ssh did not sign in. When the place gives short-lived logins, get one the way its owner says, then run `pulsar place login {place.name}` again")
    look(place)
    print(f"{place.name} answers. Pulsar uses this login until it ends")


def look(place):
    try:
        return there.look(place)
    except reach.Away as why:
        common.die(f"{place.name}: {why}" + (f". Run `pulsar place login {place.name}`" if why.login else "") + "".join(f"\n{common.plain_line(line)}" for line in why.said.strip().splitlines()))
    except reach.Refused as why:
        common.die(f"{place.name}: {why}")


def cmd_test(args):
    """Run the test job, and say what the box holds back."""
    mine()
    place = read(args.name)
    if place.kind != "here" and not reach.sign_in(place):
        common.die(f"ssh did not sign in to {place.name}. The file stays: run `pulsar place login {place.name}`, then `pulsar place test {place.name}`")
    known = look(place)
    if why := there.unfit(place, known):
        common.die(f"{place.name}: {why}")
    if shown := names.open_words(names.words_of(place, known)):
        print(f"these private words are too short or too usual to hide: {', '.join(sorted(shown))}")
    images = list(place.box.get("images", {}))
    if args.image_name and args.image_name not in images:
        common.die(f"no image `{args.image_name}` in the file: {', '.join(images) or 'none'}")
    job = trial.begin(place, args.gpus, args.image_name or (images or [""])[0])
    print(f"the test {job['id']} is on its way" + (". It waits in the queue of the cluster: Ctrl-C leaves it to the timer, and `pulsar place list` shows the result" if place.kind == "slurm" else ""))
    while (now := store.load(job["id"]))["state"] in store.ACTIVE:
        if now["note"] != job["note"]:
            print(f"  {now['state']}: {now['note']}")
        job = now
        watcher.cmd_look(None)
        time.sleep(2 if place.kind != "slurm" else 60)
    for held, what in there.facts(place)["verdict"]:
        print(paint.text(f"{'pass' if held else 'FAIL'}  {what}"))
    if not there.facts(place).get("tested"):
        common.die(f"{place.name} takes no job. The log: `pulsar job log {job['id']}`")
    print(f"{place.name} is ready")


def cmd_list(_args):
    good, bad = places.every()
    for place in good:
        one = view.known_of(place)
        state = "needs a login" if one["needs_login"] else f"no answer since {one['away'][:16]}" if one["away"] else "ready" if one["ready"] else "not tested"
        print(f"{place.name:<16} {place.kind:<6} {place.box['kind']:<10} {state:<14} {one['jobs']} jobs  for {', '.join(place.projects) or 'no project yet'}")
        if state == "not tested":
            print("".join(f"  FAIL  {what}\n" for held, what in there.facts(place).get("verdict", []) if not held) + f"  run `pulsar place test {place.name}`")
    for name, why in bad.items():
        print(f"{name:<16} NOT USED: {why}")
    if not good and not bad:
        print("no place yet: `pulsar place add <nickname>`")


def cmd_remove(args):
    mine()
    if busy := [j["id"] for j in store.active() if j["place"] == args.name]:
        common.die(f"jobs are there: {', '.join(busy)}. Stop them first with `pulsar job stop <id>`")
    if args.name not in places.names():
        common.die(f"no place `{args.name}` here")
    try:
        reach.sign_out(places.read(args.name))
    except (places.Bad, OSError):  # a file with a fault goes too
        pass
    places.file_of(args.name).unlink()
    there.forget(args.name)
    print(f"{args.name} is removed. Files that jobs left there stay")
