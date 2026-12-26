#!/bin/sh
# The owner's one command for a release, in the owner's own terminal:
#   sh scripts/publish.sh <version> <file of the sealing key>
# It asks `main` to be green, sets the version there, tags it, waits for the build of the release workflow, takes only files
# that GitHub attests as built from the tagged commit, seals them and names the release on `main` and in the marketplace.
# It works in fresh copies and reads on GitHub what is done already, so after a cut the same command goes on.
# A computer takes a release only through the last two steps, and each of them is one push.
# For a test: PUBLISH_GIT names another place of the two repositories, PUBLISH_PAUSE and PUBLISH_TRIES shorten the waits.
set -eu
repo=LuCazzola/pulsar skills=LuCazzola/skills
say() { printf 'publish: %s\n' "$*" >&2; }
stop() { say "$*. Run the same command again to go on"; exit 1; }

# Whether all runs of the workflow $1 for the commit $2 passed. It waits for one that runs, and stops at one that failed.
passed() {
    tries=0
    while :; do
        runs="$(gh run list --repo "$repo" --commit "$2" --workflow "$1" --json status,conclusion)" || stop "GitHub did not list the runs of $1"
        # The newest run counts.
        case "$(printf '%s' "$runs" | jq -r '.[0] | if . == null then "none" elif .status != "completed" then "running" else .conclusion end')" in
            success) return 0 ;;
            none | running) ;;
            *) stop "$1 is not green for $2" ;;
        esac
        tries=$((tries + 1))
        [ "$tries" -lt "${PUBLISH_TRIES:-120}" ] || stop "$1 has no result for $2 yet"
        sleep "${PUBLISH_PAUSE:-30}"
    done
}

# The version in the Cargo.toml at the top.
version_here() { sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"$/\1/p' Cargo.toml; }

set_version() {
    old="$(printf '%s' "$1" | sed 's/\./\\./g')"
    sed -i "s/^version = \"$old\"/version = \"$version\"/; s/\(path = \"[^\"]*\", version = \)\"$old\"/\1\"$version\"/" Cargo.toml crates/*/Cargo.toml
    sed -i "s/\(\"version\": \)\"$old\"/\1\"$version\"/" .claude-plugin/plugin.json
    sed -i "s/^version = \"$old\"/version = \"$version\"/" templates/pulsar/config.toml
    # In the lock file, only the crates of this repository: a crate from outside names its source.
    awk -v old="version = \"$1\"" -v new="version = \"$version\"" '
        function flush(   i, outside) {
            for (i = 1; i <= n; i++) if (block[i] ~ /^source = /) outside = 1
            for (i = 1; i <= n; i++) print (!outside && block[i] == old) ? new : block[i]
            n = 0
        }
        /^$/ { flush(); print; next }
        { block[++n] = $0 }
        END { flush() }' Cargo.lock >Cargo.lock.new
    mv Cargo.lock.new Cargo.lock
}

main() {
    [ $# -eq 2 ] || { say "usage: sh scripts/publish.sh <version> <file of the sealing key>"; exit 2; }
    version="$1"
    [ -z "${PULSAR_CAN:-}${PULSAR_SESSION:-}${CLAUDECODE:-}" ] || { say "a release is the owner's: an agent's session does not make one"; exit 1; }
    printf '%s' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' || { say "$version is no version such as 0.5.0"; exit 2; }
    for program in git gh jq ssh-keygen awk sha256sum; do
        command -v "$program" >/dev/null 2>&1 || stop "$program is missing: install it"
    done
    gh attestation verify --help >/dev/null 2>&1 || stop "this gh has no \`gh attestation\`: install gh 2.49 or newer"
    key="$(realpath -- "$2")" && [ -f "$key" ] || stop "there is no sealing key at $2"
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    from="${PUBLISH_GIT:-https://github.com}"
    git clone -q "$from/$repo" "$work/pulsar" || stop "$repo did not come"
    cd "$work/pulsar"
    grep -qv -e '^#' -e '^[[:space:]]*$' release/keys || stop "release/keys has no key, so no computer would take a release"

    tag="v$version"
    if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
        commit="$(git rev-parse "$tag^{commit}")"
        git checkout -q "$commit"
        [ "$(version_here)" = "$version" ] || stop "the tag $tag is on a commit of the version $(version_here)"
    else
        passed tests.yml "$(git rev-parse HEAD)"
        old="$(version_here)"
        [ -n "$old" ] || stop "Cargo.toml names no version"
        if [ "$old" != "$version" ]; then
            [ "$(printf '%s\n%s\n' "${old%%-*}" "$version" | sort -V | tail -n 1)" = "$version" ] || stop "$version is older than $old"
            set_version "$old"
            git commit -qam "release: $tag"
            git push -q origin HEAD:main || stop "$repo did not take the commit of the version"
            say "main has the version $version"
        fi
        commit="$(git rev-parse HEAD)"
        passed tests.yml "$commit"
        git tag "$tag" "$commit"
        git push -q origin "refs/tags/$tag" || stop "$repo did not take the tag $tag"
        say "tagged $tag: the release workflow builds it"
    fi

    tries=0
    until mkdir -p "$work/built" && gh release download "$tag" --repo "$repo" --pattern 'pulsar-*-linux' --dir "$work/built" --clobber &&
        [ -s "$work/built/pulsar-x86_64-linux" ] && [ -s "$work/built/pulsar-aarch64-linux" ]; do
        failed="$(gh run list --repo "$repo" --commit "$commit" --workflow release.yml --json conclusion | jq -r '.[0].conclusion // ""')" || failed=""
        [ "$failed" != failure ] || stop "the release workflow failed for $tag"
        tries=$((tries + 1))
        [ "$tries" -lt "${PUBLISH_TRIES:-120}" ] || stop "the files of $tag are not there yet"
        sleep "${PUBLISH_PAUSE:-30}"
    done

    # Only what GitHub built from the tagged commit gets the seal.
    for file in "$work"/built/pulsar-*-linux; do
        gh attestation verify "$file" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" \
            --source-digest "$commit" --source-ref "refs/tags/$tag" >/dev/null ||
            stop "GitHub does not attest ${file##*/} as built from $commit, so nothing is sealed"
    done
    { printf 'version %s\n' "$version" && (cd "$work/built" && sha256sum pulsar-aarch64-linux pulsar-x86_64-linux); } >"$work/release"
    grep -v -e '^#' -e '^[[:space:]]*$' release/keys | sed 's/^/pulsar-release namespaces="pulsar-release" /' >"$work/signers" || true
    [ -s "$work/signers" ] || stop "release/keys of $tag has no key, so no computer would take this release"

    git fetch -q origin main && git checkout -q --detach origin/main
    if ! { cmp -s "$work/release" .claude-plugin/release && check .claude-plugin/release.sig; }; then
        now="$(sed -n 's/^version //p' .claude-plugin/release 2>/dev/null || true)"
        [ -z "$now" ] || [ "$(printf '%s\n%s\n' "$now" "$version" | sort -V | tail -n 1)" = "$version" ] ||
            stop "main names the release $now already, which is newer"
        say "the seal of $version: ssh-keygen asks for the passphrase of the key"
        ssh-keygen -Y sign -q -f "$key" -n pulsar-release "$work/release" || stop "there is no seal"
        check "$work/release.sig" || stop "that key is not one of release/keys, so no computer would take its seal"
        cp "$work/release" "$work/release.sig" .claude-plugin/
        git add .claude-plugin/release .claude-plugin/release.sig
        git commit -qm "release: $tag, sealed"
        git push -q origin HEAD:main || stop "$repo did not take the sealed release"
        say "main has the sealed release $version"
    fi
    sealed="$(git log -1 --format=%H -- .claude-plugin/release .claude-plugin/release.sig)"

    git clone -q "$from/$skills" "$work/skills" || stop "$skills did not come"
    cd "$work/skills"
    market=.claude-plugin/marketplace.json
    jq -e '[.plugins[] | select(.name == "pulsar") | .source.sha] | length == 1 and .[0] != null' "$market" >/dev/null ||
        stop "$market of $skills has no entry of pulsar with a source.sha: name $tag and $sealed there by hand"
    jq --arg ref "$tag" --arg sha "$sealed" '(.plugins[] | select(.name == "pulsar") | .source) |= (.ref = $ref | .sha = $sha)' \
        "$market" >"$work/marketplace.json"
    cp "$work/marketplace.json" "$market"
    if ! git diff --quiet; then
        git commit -qam "pulsar $tag"
        git push -q origin HEAD || stop "$skills did not take the release"
    fi
    say "released $version: \`pulsar update\` finds it"
}

# Whether $1 is the seal of one of the owner's keys over the release file that was just written.
check() { ssh-keygen -Y verify -f "$work/signers" -I pulsar-release -n pulsar-release -s "$1" <"$work/release" >/dev/null 2>&1; }

main "$@"
