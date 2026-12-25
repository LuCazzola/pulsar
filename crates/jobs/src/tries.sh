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
