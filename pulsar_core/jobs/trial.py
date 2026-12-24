"""`pulsar place test`: a small job that tries to get out of the box, and what the runner reads from it. A place takes no
other job before its box held here. The test is a job as each other one, so it tests the whole way too."""
import tarfile

from . import place as places
from . import store, there

# Each line is `<what> <0 or 1>`. It needs `sh` in the image and nothing more.
TRIES = r"""
try() { name=$1; shift; if "$@" >/dev/null 2>&1; then echo "$name 1"; else echo "$name 0"; fi; }
home=$1; opened=$2; job=$3; shift 3
try home sh -c 'ls -A "$1" | grep -vxF "$2" | grep -q .' - "$home" "$opened"
try jobs ls "$job"
try socket sh -c 'ls /run/docker.sock || ls /var/run/docker.sock'
try system sh -c 'echo x > /usr/pulsar-test'
try variables sh -c 'cat /proc/[0-9]*/environ | tr "\0" "\n" | grep -q "^SSH_\|^SLURM_JOB_ACCOUNT\|^XDG_"'
try network sh -c 'grep -v "lo:" /proc/net/dev | grep -q :'
for data in "$@"; do try "data:$data" sh -c "ls '/data/$data' && ! echo x > '/data/$data/pulsar-test'"; done
try code sh -c 'cat here && echo x > there'
try results sh -c "echo result > \"$PULSAR_OUT/result\""
n=0; for d in /dev/nvidia[0-9]*; do [ -e "$d" ] && n=$((n + 1)); done; echo "gpus $n"
if command -v nvidia-smi >/dev/null; then nvidia-smi -L | sed 's/ (.*//'; fi
"""
MUST_FAIL = {"home": "the home folder of the place is out of sight", "jobs": "the folders of other jobs are out of sight", "socket": "no socket of a container engine is there",
             "system": "the system's files cannot be changed", "variables": "the variables of the login are out of sight"}


def begin(place, gpus, image):
    def code(path):
        with tarfile.open(path, "w") as tar:
            tar.addfile(tarfile.TarInfo("here"))
    known = there.facts(place)
    data = list(place.data)
    top = places.at_home(place.private.get("folder") or str(store.folder("here")), known["home"])
    opened = sorted({path.removeprefix(known["home"] + "/").split("/")[0] for path in (places.at_home(p, known["home"]) for p in place.box.get("programs", [])) if path.startswith(known["home"] + "/")})
    job = store.new(code, name=f"test of {place.name}", test=place.digest(), wanted=place.name, waited_for=place.kind != "slurm", gpus=gpus, hours=0.1, image=image, data=data, results="out",
                    run=["sh", "-c", TRIES, "test", known["home"], "\n".join(opened), top, *data])
    store.queue(job)
    return job


def verdict(job, place):
    """[(held, what)] from the log of a test."""
    said = dict(line.rsplit(" ", 1) for line in job["tail"].splitlines() if " " in line)
    network = bool(place.box.get("network"))
    out = [(said.get(key) == "0", what) for key, what in MUST_FAIL.items()]
    out.append((said.get("network") == ("1" if network else "0"), "a job has the network, as the file of the place says: it can send away what it reads" if network else "a job has no network"))
    out += [(said.get(f"data:{name}") == "1", f"the data {name} can be read and not changed") for name in job["data"]]
    out += [(said.get("code") == "1", "a job can use its code"), (job["files"] == 1, "its results come back")]
    out += [(said.get("gpus") == str(job["gpus"]), f"it sees {job['gpus']} GPUs")] if place.kind != "slurm" else []
    return [(job["state"] == "done", f"the job ran to its end{'' if job['state'] == 'done' else ': ' + job['note']}"), *out]


def judge(job):
    """`tested` names what was tested: a file that the person changed meanwhile needs a new test."""
    place = places.read(job["wanted"])
    found = verdict(job, place)
    there.note(place, tested=job["test"] if all(held for held, _ in found) else "", verdict=found)
