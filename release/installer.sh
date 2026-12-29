#!/bin/sh
# Installs pulsar on this computer, and sets up the repository of this folder. No coding agent takes part.
#   curl -fsSL https://raw.githubusercontent.com/LuCazzola/pulsar/main/install.sh | sh
# It reads which release there is, and the digest of its program, from .claude-plugin/release on `main`. That file counts
# only with the owner's seal beside it, release.sig. Then it takes that program from the release page. Nothing of it runs
# before the seal and its digest were checked. PULSAR_DIGESTS and PULSAR_SITE name other addresses, for a test. Neither
# names another key.
set -eu
# Whether the version $1 comes before the version $2, in the order of `pulsar update`: that of Semantic Versioning.
older() {
    left="${1%%-*}." right="${2%%-*}."
    while [ -n "$left" ]; do
        [ "${left%%.*}" -ge "${right%%.*}" ] || return 0
        [ "${left%%.*}" -le "${right%%.*}" ] || return 1
        left="${left#*.}" right="${right#*.}"
    done
    case "$1" in *-*) left="${1#*-}." ;; *) return 1 ;; esac
    case "$2" in *-*) right="${2#*-}." ;; *) return 0 ;; esac
    while [ -n "$left" ] && [ -n "$right" ]; do
        x="${left%%.*}" y="${right%%.*}"
        left="${left#*.}" right="${right#*.}"
        [ "$x" != "$y" ] || continue
        case "$x" in
            *[!0-9]*) case "$y" in *[!0-9]*) LC_ALL=C; [ "$x" \< "$y" ]; return ;; *) return 1 ;; esac ;;
            *) case "$y" in *[!0-9]*) return 0 ;; *) [ "$x" -lt "$y" ]; return ;; esac ;;
        esac
    done
    [ -z "$left" ] && [ -n "$right" ]
}
main() {
    say() { printf 'pulsar: %s\n' "$*" >&2; }
    stop() { say "$*. Nothing was installed"; exit 1; }
    case "$(uname -s) $(uname -m)" in
        "Linux x86_64" | "Linux amd64") cpu=x86_64 ;;
        "Linux aarch64" | "Linux arm64") cpu=aarch64 ;;
        *) stop "pulsar has no program for $(uname -s) on the processor $(uname -m): it runs on Linux, on x86_64 and aarch64" ;;
    esac
    for program in curl sha256sum git tr wc; do
        command -v "$program" >/dev/null 2>&1 || stop "$program is missing: install it, then run this again"
    done
    command -v ssh-keygen >/dev/null 2>&1 || stop "ssh-keygen is missing: install it (the package openssh-client), then run this again"
    # The owner's public keys, one a line, as release/keys has them.
    keys="ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMejuBTRUCha8mdn2cHNm2P/98/DSyihNwbX4dFxACY3 pulsar seal 1
ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA58MLixgT6yEM9JuZTNetf1cysEi9WRjXdT/WU7zImt pulsar seal 2"
    site="${PULSAR_SITE:-https://github.com/LuCazzola/pulsar}"
    digests="${PULSAR_DIGESTS:-https://raw.githubusercontent.com/LuCazzola/pulsar/main/.claude-plugin/release}"
    # From an HTTPS address no redirect leads to a line that others can change. No file of a release is near the limit.
    get() {
        case "$1" in https://*) only="--proto =https" ;; *) only="" ;; esac
        # shellcheck disable=SC2086 # the two words of `only`, or none
        curl $only -fsSL --max-filesize 200000000 --max-time 600 "$1" -o "$2"
    }
    new="$(mktemp -d)"
    trap 'rm -rf "$new"' EXIT
    get "$digests" "$new/release" || stop "the digests at $digests did not come. Is there a connection?"
    printf '%s\n' "$keys" | while IFS= read -r key; do
        case "$key" in "" | "#"*) ;; *) printf 'pulsar-release namespaces="pulsar-release" %s\n' "$key" ;; esac
    done >"$new/signers"
    [ -s "$new/signers" ] || stop "this installer has no key for the owner's seal, so it takes no release"
    get "$digests.sig" "$new/release.sig" || stop "$digests has no seal of the owner beside it"
    ssh-keygen -Y verify -f "$new/signers" -I pulsar-release -n pulsar-release -s "$new/release.sig" <"$new/release" >/dev/null 2>&1 ||
        stop "$digests has a seal that is not the owner's over this file, so it is refused"
    # The same rules as `pulsar update`: a line in another form, a second version or a second digest is a fault, because
    # a file that is read in part could name an old program.
    version="" sum="" first=""
    spaces="$(printf ' \t\r')"
    bad() { stop "$digests has a line that is no version and no digest, or one twice"; }
    # `pulsar update` also splits at a form feed or a no-break space, and a shell's `read` can drop a NUL. No release has
    # such a byte, so a file with one that is no printable ASCII, tab or line end is refused whole.
    [ "$(LC_ALL=C tr -d '\t\r\n -~' <"$new/release" | wc -c)" -eq 0 ] || bad
    # `\r` is no white space for `IFS` in every shell, so a line can have words and no first one. No such line passes, also
    # not the last one without a line end.
    while IFS="$spaces" read -r first second rest || [ -n "$first$second$rest" ]; do
        case "$first" in
            "") [ -z "$second$rest" ] || bad ;;
            "#"*) ;;
            version)
                [ -z "$version" ] && [ -n "$second" ] && [ -z "$rest" ] || bad
                version="$second" ;;
            *)
                case "$first" in *[!0-9a-f]*) bad ;; esac
                [ "${#first}" -eq 64 ] && [ -n "$second" ] && [ -z "$rest" ] || bad
                if [ "$second" = "pulsar-$cpu-linux" ]; then
                    [ -z "$sum" ] || bad
                    sum="$first"
                fi ;;
        esac
        first="" second="" rest=""
    done <"$new/release"
    # Three numbers, and after a `-` what it is before its release.
    case "$version" in "" | *[!0-9A-Za-z.-]*) stop "$digests names no version" ;; esac
    case "${version%%-*}" in
        *[!0-9.]* | .* | *. | *..* | *.*.*.*) stop "$digests names no version" ;;
        *.*.*) ;;
        *) stop "$digests names no version" ;;
    esac
    case "$version" in *-*) case "${version#*-}" in "" | .* | *. | *..*) stop "$digests names no version" ;; esac ;; esac
    [ -n "$sum" ] || stop "$digests has no digest for pulsar-$cpu-linux"
    # An older release, also with a good seal, never takes the place of a newer program.
    runner="${PULSAR_HOME:-$HOME/.local/share/pulsar}/bin/pulsar"
    here="$("$runner" --version 2>/dev/null </dev/null)" || here=""
    here="${here#pulsar }"
    case "$here" in
        [0-9]*.[0-9]*.[0-9]*) ! older "$version" "$here" || stop "the release $version is older than the program here, $here" ;;
    esac
    address="$site/releases/download/v$version/pulsar-$cpu-linux"
    get "$address" "$new/pulsar" || stop "$address did not come whole"
    printf '%s  %s\n' "$sum" "$new/pulsar" | sha256sum -c >/dev/null 2>&1 || stop "$address is not the program of the release $version"
    chmod 755 "$new/pulsar"
    "$new/pulsar" install
    if ! git rev-parse --show-toplevel >/dev/null 2>&1; then
        say "installed. Go to the folder of your repository and run: $runner setup"
    elif [ -e /dev/tty ] && (: </dev/tty) 2>/dev/null; then
        "$runner" setup </dev/tty
    else
        say "installed. In your own terminal, in this folder, run: $runner setup"
    fi
}
main "$@" # last: half a download runs nothing
