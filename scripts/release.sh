#!/bin/sh
# Builds the file of a release for the processor of this computer, and writes its digest:
#   sh scripts/release.sh <folder>
# leaves <folder>/pulsar-<processor>-linux, and beside it the line of `.claude-plugin/release` in <file>.sha256.
# The file is static. PULSAR_CLIENT names the file of the client that it has inside, and without it there is none.
# PULSAR_BUILD_TARGET names another target of Rust than the musl one of this processor.
set -eu
[ $# -eq 1 ] || { echo "usage: sh scripts/release.sh <folder for the files>" >&2; exit 2; }
mkdir -p "$1"
out="$(cd "$1" && pwd)"
cd "$(dirname "$0")/.."
cpu="$(uname -m)"
target="${PULSAR_BUILD_TARGET:-$cpu-unknown-linux-musl}"
file="pulsar-$cpu-linux"
RUSTFLAGS="-C target-feature=+crt-static -C strip=symbols" cargo build --release --locked -p pulsar --target "$target"
cp "${CARGO_TARGET_DIR:-target}/$target/release/pulsar" "$out/$file"
(cd "$out" && sha256sum "$file" >"$file.sha256")
cat "$out/$file.sha256"
