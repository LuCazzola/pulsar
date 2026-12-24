"""The one program that runs at a place, for `sh`. It is the same on each kind of place, and it gets its values as
quoted words before it on its input (`reach.py`), so nothing of an agent is a part of a command line. It answers after a
mark, because a login shell may say more. A folder of a job holds:

  work/     the code, the only thing beside `out/` that the box can change
  out/      the results, seen in the box at the place that the agent named
  run       the launcher (`box.py`); `started` says that it was started, so that no job starts twice
  alive     locked by the launcher while it lives (a cluster tells that itself); `pid` is what to stop
  log       what the job said, up to a limit; `log.end` the end of what came after it
  code      the exit code, written last; `where` the computer; `number` the cluster's number of the job"""

PROGRAM = r"""
mark=$1 kind=$2 act=$3; shift 3
umask 077; LC_ALL=C; export LC_ALL
no() { echo "pulsar: $*" >&2; exit 7; }
say() { printf '\n%s\n' "$mark"; }
has() { command -v "$1" >/dev/null 2>&1; }
if [ "$kind" = slurm ] && ! has sbatch && [ -r /etc/profile ]; then . /etc/profile </dev/null >/dev/null 2>&1; fi
case $act in
look)
  at() { case $1 in "~/"*) echo "$HOME/${1#??}" ;; *) echo "$1" ;; esac; }
  folder=$(at "$1") real=$(for p in "$HOME" "$@"; do echo "real $(readlink -m "$(at "$p")")"; done)
  while [ ! -d "$folder" ]; do folder=${folder%/*}; [ -n "$folder" ] || folder=/; done
  say
  echo "home $HOME"; echo "$real"; echo "user $(id -un)"; echo "uid $(id -u)"; echo "gid $(id -g)"
  echo "host $(hostname 2>/dev/null)"; echo "host $(hostname -f 2>/dev/null)"
  set -- ${SSH_CONNECTION:-}; echo "host ${1:-}"; echo "host ${3:-}"
  for p in bwrap docker podman apptainer singularity sbatch squeue sacct scancel flock setsid timeout tar du sha256sum; do has $p && echo "has $p"; done
  df -Pk "$folder" | awk 'NR == 2 {print "free_kb " $4}'
  for f in /proc/driver/nvidia/gpus/*/information; do
    [ -r "$f" ] && awk '/^GPU UUID/ {u = $3} /^Device Minor/ {print "minor " u " " $3}' "$f"
  done
  has nvidia-smi && nvidia-smi --query-gpu=index,uuid,memory.total,memory.used,name --format=csv,noheader,nounits | sed 's/^/gpu /'
  : ;;
take)
  dir=$1 top=${1%/*}
  mkdir -p "$top" && [ -O "$top" ] && [ ! -L "$top" ] && chmod 700 "$top" || no "the folder for jobs cannot be made, or it is not this user's own"
  if [ -d "$dir/work" ]; then cat >/dev/null; else
    rm -rf "$dir/part"
    mkdir -p "$dir/part" "$dir/out" && tar -xf - -C "$dir/part" && mkdir -p "$dir/part/$2" "$dir/part/$3" && mv "$dir/part" "$dir/work" || no "the code could not be put there"
  fi
  say ;;
start)
  dir=$1 how=$2 text=$3; shift 3
  [ -d "$dir/work" ] || no "the code is not there"
  if mkdir "$dir/started" 2>/dev/null; then
    printf '%s' "$text" >"$dir/run" || no "the disk is full"
    case $how in
    cluster) sbatch "$@" "$dir/run" >"$dir/number" 2>"$dir/said" || {
      scancel -n "pulsar-${dir##*/}" 2>/dev/null
      no "the cluster did not take the job: $(tail -n 1 "$dir/said")"
    } ;;
    apart) setsid sh "$dir/run" </dev/null >/dev/null 2>&1 & ;;
    esac
    say; echo new
  else say; echo old; fi ;;
state)
  dir=$1
  say
  if [ -d "$dir/started" ]; then
    now=gone
    [ -e "$dir/alive" ] && ! flock -n "$dir/alive" true && now=alive
    [ "$now" = gone ] && [ -f "$dir/code" ] && now=ended
    echo "state $now"
  else echo "state none"; fi
  for f in code where number; do [ -f "$dir/$f" ] && echo "$f $(head -c 200 "$dir/$f" | head -n 1)"; done
  if [ -f "$dir/log" ]; then echo "log $(wc -c <"$dir/log")"; echo "silent $(($(date +%s) - $(stat -c %Y "$dir/log")))"; fi
  [ "$2" = measure ] && echo "kb $(du -sk "$dir" | cut -f 1)"
  echo tail
  [ -f "$dir/log" ] && tail -c "$3" "$dir/log"
  [ -s "$dir/log.end" ] && cat "$dir/log.end"
  : ;;
queue)
  running=$(squeue -h -u "$(id -un)" -o 'queue|%i|%T') || no "the scheduler did not answer"
  say; echo "$running"
  sacct -n -P -X -o JobID,State -j "$1" | sed 's/^/past|/' ;;
stop)
  dir=$1
  [ "$kind" = slurm ] && scancel -n "pulsar-${dir##*/}"
  if mkdir "$dir/started" 2>/dev/null; then echo 143 >"$dir/code"; fi
  if [ -e "$dir/alive" ] && ! flock -n "$dir/alive" true; then kill -TERM "$(cat "$dir/pid")"; fi
  say ;;
out)
  dir=$1
  chmod -R u+rwX "$dir/out"
  [ "$(du -sk "$dir/out" | cut -f 1)" -le "$2" ] || no "the results are larger than the limit of this place"
  say; tar -C "$dir/out" -cf - . ;;
remove)
  chmod -R u+rwX "$1" 2>/dev/null; rm -rf "$1"
  say ;;
*) no "unknown request" ;;
esac
"""
