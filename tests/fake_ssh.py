#!/usr/bin/env python3
"""Stand-ins for `ssh` and for Slurm's programs, by the name they are called with. The other computer is the folder
$FAR: its home, and `log`, each command that arrived. A file in it makes it misbehave: `down` (what ssh then says),
`cut` (the connection ends after the program ran), `slow` (jobs of the cluster wait), `lost` (sbatch says nothing)."""
import json
import os
import signal
import subprocess
import sys
from pathlib import Path

FAR, me, args = Path(os.environ["FAR"]), Path(sys.argv[0]).name, sys.argv[1:]
with open(FAR / "log", "a") as log:
    log.write(json.dumps([me, *args]) + "\n")
JOBS = FAR / "slurm.json"


def jobs():
    return json.loads(JOBS.read_text()) if JOBS.exists() else {}


def alive(job):
    return job["pid"] and subprocess.run(["pgrep", "-g", str(job["pid"])], capture_output=True).returncode == 0


if me == "ssh":
    if "-G" in args:
        print("user zofia\nhostname login7.example-centre.org\nport 22")
    elif (FAR / "down").exists():
        print((FAR / "down").read_text(), file=sys.stderr)
        sys.exit(255)
    elif "-O" in args or "-N" in args:
        sys.exit("-O" in args)
    else:
        print("Welcome to login7.example-centre.org, zofia!\nState running", flush=True)
        env = {**os.environ, "HOME": str(FAR / "home/zofia"), "SSH_CONNECTION": "192.0.2.7 5 192.0.2.9 22"}
        code = subprocess.run(["sh", "-c", args[-1]], env=env).returncode
        sys.exit(255 if (FAR / "cut").exists() else code)
elif me == "sbatch":
    known, number = jobs(), str(100 + len(jobs()))
    name = next(a.split("=")[1] for a in args if a.startswith("--job-name="))
    known[number] = {"name": name, "pid": 0, "script": args[-1], "state": "PENDING"}
    JOBS.write_text(json.dumps(known))
    if (FAR / "lost").exists():
        sys.exit("sbatch: error: Batch job submission failed: Invalid account ABC_123 for zofia")
    print(f"{number};centre-1")
elif me == "squeue":
    known = jobs()
    for number, job in known.items():
        if job["state"] == "PENDING" and not (FAR / "slow").exists():
            job.update(state="RUNNING", pid=subprocess.Popen(["sh", job["script"]], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True,
                                                             env={**os.environ, "SLURM_JOB_ACCOUNT": "ABC_123"}).pid)
        elif job["state"] == "RUNNING" and not alive(job):
            job["state"] = "COMPLETED"
        if job["state"] in ("PENDING", "RUNNING"):
            print(f"queue|{number}|{job['state']}")
    JOBS.write_text(json.dumps(known))
elif me == "sacct":
    for number, job in jobs().items():
        print(f"{number}|{job['state']}")
elif me == "scancel":
    known = jobs()
    for job in known.values():
        if job["name"] == args[-1]:
            if alive(job):
                os.killpg(job["pid"], signal.SIGKILL)
            job["state"] = "CANCELLED by 1000"
    JOBS.write_text(json.dumps(known))
