# The job of one run of `pulsar loop`: the command of the plan, with all that it prints in the file `number` of the results.
# $1 is the command, and the rest is `Measured by`. A run that changes what measures it has measured nothing, so it gets no
# number. The command runs in a shell of its own: nothing that it sets reaches the check.
command=$1
shift
no() {
    echo "pulsar: $1, so this job gives no number" >&2
    rm -f "$PULSAR_OUT/number"
    exit 1
}
# One line for each content, for whether each file runs, and for each link. Then one for the inode and the change time of
# each file and link: the system moves that time at each write, rename and new time, so a file that was changed and put back
# shows. A folder gets none, since a cache moves its time. The tools come from the system, never from the code.
measured() (
    PATH=/usr/bin:/bin
    find -L "$@" -type f -exec sha256sum {} + &&
        find -L "$@" -type f -perm -u+x -exec printf 'runs %s\n' {} + &&
        find -L "$@" -type f ! -perm -u+x -exec printf 'plain %s\n' {} + &&
        find "$@" -type l -exec sh -c 'for l; do printf "%s -> %s\n" "$l" "$(readlink "$l")"; done' sh {} + &&
        find -L "$@" -type f -exec stat -L -c 'stamp %i %z %n' {} + &&
        find "$@" -type l -exec stat -c 'stamp %i %z %n' {} +
)
# The lines of $1 that $2 lacks: a file that the run made, such as a cache, changes nothing.
lacks() (
    PATH=/usr/bin:/bin
    once() { printf '%s\n' "$1" | sort -u; }
    { once "$1" && once "$2" && once "$2"; } | sort | uniq -u
)
for tool in find sha256sum readlink sort uniq stat sleep; do
    (PATH=/usr/bin:/bin command -v "$tool") >/dev/null || no "this box has no $tool to check what measures"
done
before=$(measured "$@") || no "what measures could not be read"
# Some boxes give a change time in whole seconds: a change of the run gets a later one.
(PATH=/usr/bin:/bin sleep 1)
sh -c "$command" >"$PULSAR_OUT/number"
status=$?
after=$(measured "$@")
lost=$(lacks "$before" "$after") || no "what measures could not be compared"
[ -z "$lost" ] || no "the run changed what measures it"
exit "$status"
