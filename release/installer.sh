#!/bin/sh
# Installs pulsar on this computer, and sets up the repository of this folder. No coding agent takes part.
#   curl -fsSL https://raw.githubusercontent.com/LuCazzola/pulsar/main/install.sh | sh
# It reads which release there is, and the digest of its program, from .claude-plugin/release on `main`. Then it takes
# that program from the release page. Nothing of it runs before its digest was checked. PULSAR_DIGESTS and PULSAR_SITE
# name other addresses, for a test.
set -eu
main() {
    say() { printf 'pulsar: %s\n' "$*" >&2; }
    stop() { say "$*. Nothing was installed"; exit 1; }
    case "$(uname -s) $(uname -m)" in
        "Linux x86_64" | "Linux amd64") cpu=x86_64 ;;
        "Linux aarch64" | "Linux arm64") cpu=aarch64 ;;
        *) stop "pulsar has no program for $(uname -s) on the processor $(uname -m): it runs on Linux, on x86_64 and aarch64" ;;
    esac
    for program in curl sha256sum git; do
        command -v "$program" >/dev/null 2>&1 || stop "$program is missing: install it, then run this again"
    done
    site="${PULSAR_SITE:-https://github.com/LuCazzola/pulsar}"
    digests="${PULSAR_DIGESTS:-https://raw.githubusercontent.com/LuCazzola/pulsar/main/.claude-plugin/release}"
    new="$(mktemp -d)"
    trap 'rm -rf "$new"' EXIT
    curl -fsSL "$digests" -o "$new/release" || stop "the digests at $digests did not come. Is there a connection?"
    version="" sum="" first=""
    while read -r first second rest || [ -n "$first" ]; do
        if [ "$first" = version ]; then
            version="$second"
        elif [ "$second" = "pulsar-$cpu-linux" ]; then
            sum="$first"
        fi
        first=""
    done <"$new/release"
    case "$version" in "" | *[!0-9A-Za-z.-]*) stop "$digests names no version" ;; esac
    case "$sum" in *[!0-9a-f]*) sum="" ;; esac
    [ "${#sum}" -eq 64 ] || stop "$digests has no digest for pulsar-$cpu-linux"
    address="$site/releases/download/v$version/pulsar-$cpu-linux"
    curl -fsSL "$address" -o "$new/pulsar" || stop "$address did not come whole"
    printf '%s  %s\n' "$sum" "$new/pulsar" | sha256sum -c >/dev/null 2>&1 || stop "$address is not the program of the release $version"
    chmod 755 "$new/pulsar"
    "$new/pulsar" install
    runner="${PULSAR_HOME:-$HOME/.local/share/pulsar}/bin/pulsar"
    if ! git rev-parse --show-toplevel >/dev/null 2>&1; then
        say "installed. Go to the folder of your repository and run: $runner setup"
    elif [ -e /dev/tty ] && (: </dev/tty) 2>/dev/null; then
        "$runner" setup </dev/tty
    else
        say "installed. In your own terminal, in this folder, run: $runner setup"
    fi
}
main "$@" # last: half a download runs nothing
