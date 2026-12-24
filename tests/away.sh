# Sourced first by each shell suite, and read by away.py, which says why. It moves the tests away from this computer.
if [ -z "${PULSAR_TESTS_AT:-}" ]; then
  PULSAR_TESTS_AT="$(mktemp -d)" || exit 1
  trap 'rm -rf "$PULSAR_TESTS_AT"' EXIT
fi
for name in $(compgen -e); do  # what the person, or a session of pulsar, has set
  case $name in
    PULSAR_TESTS_AT) ;;
    PULSAR_* | CLAUDE* | ANTHROPIC_* | XDG_* | GH_* | GITHUB_* | GIT_* | DBUS_* | DISPLAY | WAYLAND_DISPLAY | SSH_AUTH_SOCK) unset "$name" ;;
  esac
done
export PULSAR_TESTS_AT
export HOME="$PULSAR_TESTS_AT/home"
export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share" XDG_STATE_HOME="$HOME/.local/state" \
  XDG_CACHE_HOME="$HOME/.cache" XDG_RUNTIME_DIR="$PULSAR_TESTS_AT/run"  # `systemctl --user` finds systemd through the last
export PULSAR_HOME="$PULSAR_TESTS_AT/state" PULSAR_CONFIG="$PULSAR_TESTS_AT/config" PULSAR_LINK_DIR="$PULSAR_TESTS_AT/links" \
  PULSAR_UNIT_DIR="$PULSAR_TESTS_AT/units" PULSAR_NO_SYSTEMCTL=1 PULSAR_NO_PAGE_CHECK=1 PULSAR_GITHUB_API="http://127.0.0.1:9"
export PATH="$PULSAR_TESTS_AT/bin:$PATH"
mkdir -p "$HOME" "$PULSAR_TESTS_AT/bin" && mkdir -p -m 700 "$XDG_RUNTIME_DIR"
for name in systemctl systemd-run loginctl gh xdg-open ssh sbatch squeue sacct scancel; do  # a test that wants one puts its own before it on the PATH
  printf '#!/bin/sh\necho "tests/away.sh: this test has no stand-in for %s" >&2\nexit 97\n' "$name" > "$PULSAR_TESTS_AT/bin/$name"
  chmod 755 "$PULSAR_TESTS_AT/bin/$name"
done
unset name
