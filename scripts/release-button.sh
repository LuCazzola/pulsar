#!/bin/sh
# The owner's window for a release: sh scripts/release-button.sh
# It shows what is out and what is new, asks for the next version, and starts scripts/publish.sh of `main` as a service of
# this person. So the window can be closed, and shows the true state when it opens again. No rule stands here alone.
# `ssh-keygen` asks for the passphrase through a window of the system. Nothing here reads it or keeps it.
# PUBLISH_KEY names another file of the sealing key than ~/pulsar-seal-1.
set -eu
title="Pulsar release" unit=pulsar-release
[ -z "${PULSAR_CAN:-}${PULSAR_SESSION:-}${CLAUDECODE:-}" ] || { echo "a release is the owner's: an agent's session does not make one" >&2; exit 1; }
here="$(cd "$(dirname "$0")/.." && pwd)"
me="$here/scripts/release-button.sh"
note() { notify-send --app-name=Pulsar "$title" "$1" || true; }
# The last words of the present or the last release on this computer.
last() { journalctl --user -u "$unit" -n 40 -o cat --no-pager 2>/dev/null | sed -n 's/^publish: //p' | tail -n 1; }
tell() { zenity --info --title "$title" --width 420 --no-markup --text "$1" || true; }

# What the service runs: the command, and a word to the owner at its end.
if [ "${1:-}" = --run ]; then
    script="$(mktemp)"
    trap 'rm -f "$script"' EXIT
    git show origin/main:scripts/publish.sh >"$script"
    if sh "$script" "$2" "$3"; then note "Pulsar $2 is out."; else note "The release of $2 stopped. Open the window again to see why."; exit 1; fi
    exit 0
fi
# `ssh-keygen` starts this file with its question. The answer goes to it alone.
if [ -n "${PULSAR_SEALS:-}" ]; then
    note "Pulsar $PULSAR_SEALS waits for your passphrase."
    exec zenity --password --title "Seal Pulsar $PULSAR_SEALS"
fi

for program in zenity notify-send systemd-run git gh; do
    command -v "$program" >/dev/null 2>&1 || { echo "$program is missing: install it" >&2; exit 1; }
done
if systemctl --user --quiet is-active "$unit"; then
    tell "A release is on its way. You can close this window.

Now: $(last)"
    exit 0
fi
key="${PUBLISH_KEY:-$HOME/pulsar-seal-1}"
[ -f "$key" ] || { tell "There is no sealing key at $key."; exit 1; }
cd "$here"
git fetch -q --tags origin main || { tell "GitHub gave no answer. Try again."; exit 1; }
out="$(git show origin/main:.claude-plugin/release | sed -n 's/^version //p')"
next="$(git show origin/main:Cargo.toml | sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"$/\1/p')"
IFS=. read -r major minor patch <<END
$out
END
if [ "$next" != "$out" ]; then
    # A release that stopped half way: only that one can go on.
    set -- TRUE "$next" "Go on with this release. Last time: $(last)"
else
    set -- TRUE "$major.$minor.$((patch + 1))" "Repairs and small things" FALSE "$major.$((minor + 1)).0" "New features"
fi
new="$(git log --first-parent --merges -n 12 --format='%b' "v$out..origin/main" | sed -n '/./s/^/• /p' | cut -c1-90)"
version="$(zenity --list --radiolist --title "$title" --width 560 --height 480 --ok-label Release --cancel-label Close \
    --text "Pulsar $out is out. New since then:

$(printf '%s' "${new:-Nothing}" | sed 's/&/\&amp;/g; s/</\&lt;/g; s/>/\&gt;/g')

It takes about 25 minutes. This computer must stay on. You get a message when your passphrase is needed." \
    --column "" --column Version --column "What it is" "$@")" || exit 0
[ -n "$version" ] || exit 0
# A newer `gh` beside the one of the system counts first: the release needs 2.49.
systemd-run --user --quiet --collect --unit "$unit" --working-directory "$here" \
    --setenv PATH="$HOME/.local/share/gh-new/bin:$PATH" --setenv DISPLAY="${DISPLAY:-}" --setenv WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" \
    --setenv XAUTHORITY="${XAUTHORITY:-}" --setenv SSH_ASKPASS="$me" --setenv SSH_ASKPASS_REQUIRE=force --setenv PULSAR_SEALS="$version" \
    sh "$me" --run "$version" "$key"
note "The release of Pulsar $version started. You can go on with your work."
