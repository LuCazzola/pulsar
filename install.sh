#!/bin/sh
# Installs pulsar on this computer, and sets up the repository of this folder. No coding agent takes part.
#   curl -fsSL https://raw.githubusercontent.com/LuCazzola/skills/main/skills/engineering/pulsar/install.sh | sh
# It writes the runner in ~/.local/share/pulsar and the link ~/.local/bin/pulsar. Everything else is in the
# plan that `pulsar setup` shows, before one yes.
set -eu
main() {
    say() { printf 'pulsar: %s\n' "$*" >&2; }
    python3 -c 'import sys, tomllib' 2>/dev/null || { say "Python 3.11 or later is missing. Install it, then run this again"; exit 1; }
    from="${PULSAR_SOURCE:-https://codeload.github.com/LuCazzola/skills/tar.gz/refs/heads/main}"
    new="$(mktemp -d)"
    trap 'rm -rf "$new"' EXIT
    if [ -d "$from" ]; then
        root="$from"
    else
        curl -fsSL "$from" -o "$new/pulsar.tgz" || { say "GitHub did not give the files. Is there a connection?"; exit 1; }
        tar -xzf "$new/pulsar.tgz" -C "$new" --strip-components=1
        root="$new/skills/engineering/pulsar"
    fi
    python3 "$root/bin/pulsar" install
    runner="${PULSAR_HOME:-$HOME/.local/share/pulsar}/bin/pulsar"
    if ! git rev-parse --show-toplevel >/dev/null 2>&1; then
        say "installed. Go to the folder of your repository and run: $runner setup"
    elif [ -e /dev/tty ] && (: </dev/tty) 2>/dev/null; then
        "$runner" setup </dev/tty
    else
        say "installed. In your own terminal, in this folder, run: $runner setup"
    fi
}
main "$@"  # last: half a download runs nothing
