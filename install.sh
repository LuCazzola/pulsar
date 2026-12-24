#!/bin/sh
# Installs pulsar on this computer, and sets up the repository of this folder. No coding agent takes part.
#   curl -fsSL https://raw.githubusercontent.com/LuCazzola/skills/main/skills/engineering/pulsar/install.sh | sh
# It takes the newest release: the newest tag `pulsar-v<version>`. A release with the files pulsar.tgz and
# pulsar.tgz.sha256 is checked against its digest. PULSAR_SOURCE names another folder or archive.
# It writes the runner in ~/.local/share/pulsar and the link ~/.local/bin/pulsar. Everything else is in the
# plan that `pulsar setup` shows, before one yes.
set -eu
main() {
    say() { printf 'pulsar: %s\n' "$*" >&2; }
    # -I: no module of the folder that this runs in is loaded
    python3 -I -c 'import sys, tomllib' 2>/dev/null || { say "Python 3.11 or later is missing. Install it, then run this again"; exit 1; }
    site="${PULSAR_SITE:-https://github.com/LuCazzola/skills}"  # another one in the tests
    archives="${PULSAR_ARCHIVES:-https://codeload.github.com/LuCazzola/skills/tar.gz}"
    from="${PULSAR_SOURCE:-}"
    new="$(mktemp -d)"
    trap 'rm -rf "$new"' EXIT
    if [ -z "$from" ]; then
        # No answer is no reason to take something else: only a list without a release leads to `main`.
        git ls-remote --tags --refs "$site" 'refs/tags/pulsar-v*' >"$new/tags" 2>/dev/null || { say "GitHub did not give the list of releases. Is there a connection, and is git here?"; exit 1; }
        tag="$(sed -n 's|^.*refs/tags/\(pulsar-v[0-9][0-9.]*\)$|\1|p' "$new/tags" | sort -V | tail -n 1)"
        if [ -z "$tag" ]; then
            from="$archives/refs/heads/main"
        else
            code="$(curl -sSL -o "$new/digest" -w '%{http_code}' "$site/releases/download/$tag/pulsar.tgz.sha256")" || code=none
            case "$code" in
                200) from="$site/releases/download/$tag/pulsar.tgz";;
                404) from="$archives/refs/tags/$tag"; say "the release $tag has no digest file, so its files are not checked against one";;
                *) say "GitHub did not say whether $tag has a digest file. Run this again"; exit 1;;
            esac
        fi
    fi
    if [ -d "$from" ]; then
        root="$from"
    else
        curl -fsSL "$from" -o "$new/pulsar.tgz" || { say "GitHub did not give the files. Is there a connection?"; exit 1; }
        if [ -e "$new/digest" ] && [ "${code:-}" = 200 ]; then
            python3 -I -c 'import hashlib, sys
want = open(sys.argv[1]).read().split()[:1]
sys.exit(want != [hashlib.sha256(open(sys.argv[2], "rb").read()).hexdigest()])' "$new/digest" "$new/pulsar.tgz" || { say "the files are not those of the release $tag. Nothing was installed"; exit 1; }
        fi
        mkdir "$new/files"
        tar -xzf "$new/pulsar.tgz" -C "$new/files" --strip-components=1
        root="$new/files/skills/engineering/pulsar"
    fi
    python3 -I "$root/bin/pulsar" install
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
