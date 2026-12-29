#!/bin/sh
# The check of a pull request that brings a seal, from the top of the repository: the seal is of a key in release/keys, it
# names the version that is here, its digests are those of the files of that release, and install.sh is release/installer.sh.
set -eu
stop() { printf 'check-seal: %s\n' "$*" >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
file=.claude-plugin/release
{ grep -v -e '^#' -e '^[[:space:]]*$' release/keys || true; } | sed 's/^/pulsar-release namespaces="pulsar-release" /' >"$work/signers"
ssh-keygen -Y verify -f "$work/signers" -I pulsar-release -n pulsar-release -s "$file.sig" <"$file" >/dev/null 2>&1 ||
    stop "$file has no seal of a key in release/keys"
version="$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"$/\1/p' Cargo.toml)"
gh release download "v$version" --repo LuCazzola/pulsar --pattern 'pulsar-*-linux' --dir "$work" || stop "the files of v$version did not come"
{ printf 'version %s\n' "$version" && (cd "$work" && sha256sum pulsar-aarch64-linux pulsar-x86_64-linux); } | cmp -s - "$file" ||
    stop "$file does not name the version $version with the digests of its files"
cmp -s release/installer.sh install.sh || stop "install.sh is not release/installer.sh"
