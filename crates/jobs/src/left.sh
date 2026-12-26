mark=$1 kind=$2 id=$4
LC_ALL=C; export LC_ALL
say() { printf '\n%s\n' "$mark"; }
if [ "$kind" = slurm ]; then
  if ! command -v squeue >/dev/null 2>&1 && [ -r /etc/profile ]; then . /etc/profile </dev/null >/dev/null 2>&1; fi
  found=$(squeue -h -n "pulsar-$id" -o %i) || { echo "pulsar: the scheduler did not answer" >&2; exit 7; }
  say; printf '%s' "$found" | grep -c .
else
  say; grep -l "pulsar-l[e]ft-$id" /proc/[0-9]*/cmdline 2>/dev/null | wc -l
fi
:
