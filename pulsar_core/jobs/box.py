"""The closed box of a job, as the text of its launcher. What an agent chose is only the command inside the box and names
from the person's lists; every flag is fixed here. The box sees the job's code and results, the data (read-only), the
GPUs that it got, and nothing else of the computer. Without its program the launcher starts nothing."""
import shlex

from . import place as places

WORK, HOME = "/work", ".pulsar-home"  # the job's own home lies in its folder, so that programs can write there; `far.py` makes it
LOG_BLOCKS = 100_000  # of 512 bytes, or of 1024 in some shells: 50 to 100 MB of a log are kept, and its end
PIDS, SHARED_MEMORY = 4096, "8g"
GRACE = 30  # seconds between "stop" and the end by force, to write a last checkpoint
# What programs need of /etc. None of these names the computer or a person, nor where it stands, as `localtime` does.
ETC = ("ld.so.cache", "ld.so.conf", "ld.so.conf.d", "alternatives", "ssl", "ca-certificates", "pki", "OpenCL", "vulkan")
ETC_NETWORK = ("resolv.conf", "hosts", "nsswitch.conf")
NVIDIA = ("/dev/nvidiactl", "/dev/nvidia-uvm", "/dev/nvidia-uvm-tools")
INSIDE = {"PATH": "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin", "HOME": f"{WORK}/{HOME}", "USER": "job", "LANG": "C.UTF-8"}


def environment(job):
    return {**INSIDE, "PULSAR_JOB": job["id"], "PULSAR_OUT": f"{WORK}/{job['results']}"}


def bwrap(job, place, folder, home):
    """`env -i` around it: the first process in the box is bwrap's own, and its environment can be read there."""
    line = ["--unshare-all", "--die-with-parent", "--new-session", "--hostname", "pulsar-job", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]
    line += ["--share-net"] if place.box.get("network") else []
    for path in ("/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", *(f"/etc/{name}" for name in (*ETC, *(ETC_NETWORK if place.box.get("network") else ())))):
        line += ["--ro-bind-try", path, path]
    for path in place.box.get("programs", []):
        line += ["--ro-bind", places.at_home(path, home), places.at_home(path, home)]
    for name in job["data"]:
        line += ["--ro-bind", places.at_home(place.data[name], home), f"/data/{name}"]
    line += ["--bind", f"{folder}/work", WORK, "--bind", f"{folder}/out", f"{WORK}/{job['results']}", "--chdir", WORK]
    inside = [f"{key}={value}" for key, value in environment(job).items()]
    return f"env -i {shlex.join(inside)} ${{1:+\"CUDA_VISIBLE_DEVICES=$visible\"}} bwrap {shlex.join(line)} \"$@\" -- {shlex.join(job['run'])}"


def engine(job, place, folder, home, facts):
    """Docker or Podman."""
    line = [place.box["kind"], "run", "--rm", "--name", f"pulsar-{job['id']}", "--hostname", "pulsar-job", "--network", "bridge" if place.box.get("network") else "none",
            "--pull", "never", "--log-driver", "none", "--read-only", "--tmpfs", "/tmp:rw,exec,mode=1777", "--ipc", "private", "--shm-size", SHARED_MEMORY,
            "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--pids-limit", str(PIDS), "--user", f"{facts['uid']}:{facts['gid']}",
            "--workdir", WORK, "--entrypoint", ""]
    line += ["--init", *(["--userns", "keep-id"] if place.box["kind"] == "podman" else [])]
    line += [f"--cpus={job['cpus']:g}"] if job["cpus"] else []
    line += [f"--memory={job['memory_gb']:g}g"] if job["memory_gb"] else []
    mounts = [(f"{folder}/work", WORK, ""), (f"{folder}/out", f"{WORK}/{job['results']}", ""),
              *((places.at_home(place.data[name], home), f"/data/{name}", ",readonly") for name in job["data"])]
    line += [part for source, to, mode in mounts for part in ("--mount", f"type=bind,source={source},target={to}{mode}")]
    line += [part for key, value in environment(job).items() for part in ("--env", f"{key}={value}")]
    if job["gpu"]:
        line += ["--gpus", f"\"device={','.join(g['uuid'] for g in job['gpu'])}\""] if place.box["kind"] == "docker" else \
            [part for g in job["gpu"] for part in ("--device", f"nvidia.com/gpu={g['index']}")]
    return shlex.join([*line, place.box["images"][job["image"]], *job["run"]])


def apptainer(job, place, folder, home):
    line = ["exec", "--containall", "--no-home", "--no-mount", "hostfs,cwd,bind-paths", "--uts", "--hostname", "pulsar-job", "--pwd", WORK]
    line += [] if place.box.get("network") else ["--net", "--network", "none"]
    line += ["--nv"] if job["gpus"] else []
    for source, to in ((f"{folder}/work", WORK), (f"{folder}/out", f"{WORK}/{job['results']}"), *((places.at_home(place.data[n], home), f"/data/{n}:ro") for n in job["data"])):
        line += ["--bind", f"{source}:{to}"]
    line += [part for key, value in environment(job).items() if key != "HOME" for part in ("--env", f"{key}={value}")]
    image = places.at_home(place.box["images"][job["image"]].partition("@")[0], home)
    run = ["env", f"HOME={INSIDE['HOME']}", *job["run"]]  # it takes no HOME as an option
    # The person's variables, such as APPTAINER_BIND, would add folders to the box.
    return (f"env -i PATH=\"$PATH\" HOME=\"$HOME\" $(command -v apptainer || command -v singularity || echo apptainer) {shlex.join(line)} "
            f"${{1:+--env \"CUDA_VISIBLE_DEVICES=$visible\"}} {shlex.quote(image)} {shlex.join(run)}")


def launcher(job, place, folder, facts, seconds):
    """The text of `run`. `seconds`: after them the place itself ends the job, also when this computer is off."""
    home, kind, cluster = facts["home"], place.box["kind"], place.kind == "slurm"
    devices = [] if not job["gpus"] else [*NVIDIA, *(["/dev/nvidia[0-9]*"] if cluster else [f"/dev/nvidia{g['minor']}" for g in job["gpu"]])]
    steps = ["set --"]
    if kind == "bwrap" and devices:
        steps.append(f'for d in {" ".join(devices)}; do [ -e "$d" ] && set -- "$@" --dev-bind "$d" "$d"; done')
    elif kind == "apptainer" and devices:
        steps.append("set -- gpu")
    # A cluster says which GPUs are the job's. Elsewhere the box has only those, so all that it sees are its own.
    steps.append('visible=${CUDA_VISIBLE_DEVICES:-$SLURM_JOB_GPUS}' if cluster else f"visible={','.join(str(n) for n in range(job['gpus']))}")
    command = {"bwrap": lambda: bwrap(job, place, folder, home), "apptainer": lambda: apptainer(job, place, folder, home)}.get(kind, lambda: engine(job, place, folder, home, facts))()
    start = [f"timeout -k {GRACE} {int(seconds)} {command} 9>&- &", "echo $! >pid", "wait $!", "echo $? >code.part"]
    if kind in ("docker", "podman"):  # the client can end before the container does
        start.append(f"{kind} kill pulsar-{job['id']} >/dev/null 2>&1")
    if kind == "apptainer":
        path, _, pin = place.box["images"][job["image"]].partition("@sha256:")
        same = f"printf '%s  %s\\n' {pin} {shlex.quote(places.at_home(path, home))} | sha256sum -c >/dev/null 2>&1"
        start = [f"if {same}; then", *start, "else echo 'pulsar: the image at this place is not the pinned one, so nothing started'; echo 125 >code.part; fi"]
    return "\n".join(["#!/bin/sh", "umask 077", f"cd {shlex.quote(folder)} || exit 1", *([] if cluster else ["exec 9>alive", "flock -n 9 || exit 1"]),
                      "hostname >where", *steps, "{", *start, "} 2>&1 | {",
                      f"  (ulimit -c 0; ulimit -f {LOG_BLOCKS}; exec cat >log) 2>/dev/null", "  tail -c 200000 >log.end", "}", "mv code.part code", ""])
