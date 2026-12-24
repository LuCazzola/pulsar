"""The disk: when no session starts, how large one run may get, and what goes after it."""
import shutil
import subprocess
import threading
from pathlib import Path

from . import common, repositories

BIG_FOLDER_MB = 200  # a git-ignored folder of a finished run larger than this goes at once


def limits_of(config):
    """`[limits]`: free_gb, the room on the disk below which no session starts; run_gb, the most
    that one run's folder may hold, 0 for no limit."""
    given = config.get("limits", {})

    def number(key, default):
        try:
            return max(0.0, float(given.get(key, default)))
        except (TypeError, ValueError):
            return default
    return {"free_gb": number("free_gb", 5.0), "run_gb": number("run_gb", 0.0)}


def disk_problem(config):
    """Why no session may start for the disk, or "". The setups' package caches go first: they are made again."""
    folder, floor = common.STATE if common.STATE.is_dir() else common.STATE.parent, limits_of(config)["free_gb"]
    room = lambda: shutil.disk_usage(folder if folder.is_dir() else Path.home()).free / 1e9  # noqa: E731
    if room() < floor:
        shutil.rmtree(common.STATE / "caches", ignore_errors=True)
    free = room()
    return "" if free >= floor else (f"the disk has {free:.1f} GB free, and `[limits] free_gb` is {floor:g}: make room, "
                                     f"such as old working copies in {common.STATE / 'runs'}")


def folder_kb(folder):
    done = subprocess.run(["du", "-sk", str(folder)], capture_output=True, text=True)  # a file that goes meanwhile is no fault
    return int(done.stdout.split()[0]) if done.stdout.strip() else 0


def watch_size(folder, limit):
    """Measure a run's folder while its session runs, for the session guard. Returns the end."""
    stop = threading.Event()
    if not limit:
        return stop.set

    def measure():
        while not stop.is_set():
            (folder / "size").write_text(f"{folder_kb(folder) / 1e6:.2f}")
            stop.wait(common.SIZE_SECONDS)
    threading.Thread(target=measure, daemon=True).start()
    return stop.set


def all_pushed(folder):
    """Whether every git repository in `folder` has nothing uncommitted, stashed or unpushed."""
    found = subprocess.run(["find", str(folder), "-name", ".git", "-prune", "-print"], capture_output=True, text=True)
    if found.returncode != 0:
        return False
    for name in found.stdout.splitlines():
        repo = Path(name).parent
        for question in (("status", "--porcelain"), ("stash", "list"), ("log", "-1", "--format=%h", "HEAD", "--branches", "--not", "--remotes")):
            answer = repositories.session_git(repo, *question)
            if answer.returncode != 0 or answer.stdout.strip():
                return False
    return True


def drop_big_folders(work):
    """Delete the large folders that git ignores (an environment, a second working tree) from a
    finished run. Tracked and new files stay, and so does a folder that holds a repository with
    work that is not pushed. Returns the names."""
    gone = []
    listed = repositories.session_git(work, "status", "--porcelain", "-z", "--ignored")
    for entry in listed.stdout.split("\0") if listed.returncode == 0 else []:
        folder = Path(work) / entry[3:]
        if not entry.startswith("!! ") or not entry.endswith("/") or folder.is_symlink():
            continue
        parts = [folder] if folder.name != common.SCRATCH else [p for p in folder.iterdir() if p.is_dir() and not p.is_symlink()]
        for part in parts:
            if folder_kb(part) > BIG_FOLDER_MB * 1000 and all_pushed(part):
                shutil.rmtree(part, ignore_errors=True)
                gone.append(str(part.relative_to(work)))
    return gone
