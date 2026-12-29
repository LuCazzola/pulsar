#!/bin/sh
# The owner's one command for a release, in the owner's own terminal:
#   sh scripts/publish.sh <version> <file of the sealing key>
# It asks that the tests of `main` did not fail, sets the version there, tags it, waits for the build of the release workflow, takes only files
# that GitHub attests as built from the tagged commit, seals them and names the release on `main` and in the marketplace.
# `main` takes no push, so the version and the seal each get a pull request, which the command merges once its checks passed.
# The full tests pass once for exactly the files of the release.
# It works in fresh copies and reads on GitHub what is done already, so after a cut the same command goes on.
# A computer takes a release only through the last two steps: the merge of the seal, then one push to the marketplace.
# For a test: PUBLISH_GIT names another place of the two repositories, PUBLISH_PAUSE and PUBLISH_TRIES shorten the waits.
set -eu
repo=LuCazzola/pulsar skills=LuCazzola/skills
say() { printf 'publish: %s\n' "$*" >&2; }
stop() { say "$*. Run the same command again to go on"; exit 1; }

# What the newest run of the workflow $1 says of the commit $2: success, none, running, or how it ended.
verdict() {
    runs="$(gh run list --repo "$repo" --commit "$2" --workflow "$1" --json status,conclusion)" || stop "GitHub did not list the runs of $1"
    printf '%s' "$runs" | jq -r '.[0] | if . == null then "none" elif .status != "completed" then "running" else .conclusion end'
}

# The commit that was tested with exactly the files of $1, or nothing. That is the head of the pull request which $1 merged,
# when that head had all of `main` in it. The pull request of a seal does not count: it had only a short check.
twin() {
    git rev-parse -q --verify "$1^2" >/dev/null && ! git rev-parse -q --verify "$1^3" >/dev/null || return 0
    git merge-base --is-ancestor "$1^1" "$1^2" || return 0
    [ "$(git rev-parse "$1^{tree}")" = "$(git rev-parse "$1^2^{tree}")" ] || return 0
    ! git diff --quiet "$1^1" "$1^2" -- . ':!.claude-plugin/release' ':!.claude-plugin/release.sig' ':!install.sh' || return 0
    git rev-parse "$1^2"
}

# Whether the tests of the workflow $1 passed for the files of the commit $2. It waits for a run, and stops at one that failed.
passed() {
    same="$(twin "$2")"
    tries=0
    while :; do
        said="$(verdict "$1" "$2")" || exit 1
        case "$said" in
            success) return 0 ;;
            none | running) ;;
            *) stop "$1 is not green for $2" ;;
        esac
        if [ -n "$same" ]; then
            said="$(verdict "$1" "$same")" || exit 1
            [ "$said" != success ] || return 0
        fi
        pause "$1 has no result for $2 yet"
    done
}

# One wait for GitHub, after $tries others. It stops with $1 when there were too many.
pause() {
    tries=$((tries + 1))
    [ "$tries" -lt "${PUBLISH_TRIES:-120}" ] || stop "$1"
    sleep "${PUBLISH_PAUSE:-30}"
}

# Brings the commit at HEAD to `main` through a pull request of the branch $1 with the title $2. A branch or a pull request
# of a start before is used again. GitHub refuses the merge until each check that `main` asks for passed.
land() {
    head="$(git rev-parse HEAD)"
    git push -qf origin "HEAD:refs/heads/$1" || stop "$repo did not take the branch $1"
    # A fork can have a branch of the same name: its pull request is not this one.
    open="$(gh pr list --repo "$repo" --head "$1" --state open --json number,isCrossRepository \
        --jq 'map(select(.isCrossRepository | not)) | .[0].number // ""')" ||
        stop "GitHub did not list the pull requests of $1"
    [ -n "$open" ] || gh pr create --repo "$repo" --base main --head "$1" --title "$2" --body "Made by scripts/publish.sh." >&2 ||
        stop "GitHub did not open the pull request of $1"
    passed tests.yml "$head"
    tries=0
    until git fetch -q origin main && git merge-base --is-ancestor "$head" origin/main; do
        gh pr merge "$1" --repo "$repo" --merge --delete-branch --match-head-commit "$head" >&2 ||
            pause "the pull request of $1 is not merged yet"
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
    # An older `gh` has the command and not each option of the check before the seal, which would stop a release half way.
    help="$(gh attestation verify --help 2>/dev/null)" || stop "this gh has no \`gh attestation\`: install a newer gh"
    for option in --signer-workflow --source-digest --source-ref --deny-self-hosted-runners; do
        # Its help writes a flag as `--name[=true|false]`, and an option with a value as `--name string`.
        case "$help" in *"$option "* | *"$option["*) ;; *) stop "this gh has no \`$option\` for \`gh attestation verify\`: install a newer gh" ;; esac
    done
    key="$(realpath -- "$2")" && [ -f "$key" ] || stop "there is no sealing key at $2"
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    # The address of the checkout where this starts: the copies below would take the computer's.
    mail="$(git config user.email)" || stop "git has no address here: git config user.email <the address of your GitHub account>"
    export GIT_AUTHOR_EMAIL="$mail" GIT_COMMITTER_EMAIL="$mail"
    from="${PUBLISH_GIT:-https://github.com}"
    git clone -q "$from/$repo" "$work/pulsar" || stop "$repo did not come"
    cd "$work/pulsar"
    # `main` takes a commit without a review only when GitHub knows its address as the owner's. A commit that is there shows it.
    mine="$(git log --format='%H %ae' | awk -v mail="$mail" '$2 == mail { print $1; exit }')"
    me="$(gh api user --jq .login)" && [ -n "$me" ] || stop "GitHub did not say who is logged in"
    [ -n "$mine" ] && [ "$(gh api "repos/$repo/commits/$mine" --jq '.author.login // ""')" = "$me" ] ||
        stop "GitHub does not know the address that git has here as one of $me, so the release would wait at main. Set it with: git config user.email"
    grep -qv -e '^#' -e '^[[:space:]]*$' release/keys || stop "release/keys has no key, so no computer would take a release"
    ! grep -q '^ *keys=""$' release/installer.sh || stop "release/installer.sh has no key, so no first install would take a release"

    tag="v$version"
    if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
        commit="$(git rev-parse "$tag^{commit}")"
        # Anybody who can push can set a tag. It counts only on a commit that `main` itself was at, and that is green.
        git rev-list --first-parent origin/main | grep -qxF "$commit" || stop "the tag $tag is on a commit that main never had"
        git checkout -q "$commit"
        [ "$(version_here)" = "$version" ] || stop "the tag $tag is on a commit of the version $(version_here)"
        passed tests.yml "$commit"
    else
        # The pull request of the version tests all that is on `main` now, so only a fault that is known stops here.
        said="$(verdict tests.yml "$(git rev-parse HEAD)")" || exit 1
        case "$said" in success | none | running) ;; *) stop "tests.yml is not green for main" ;; esac
        old="$(version_here)"
        [ -n "$old" ] || stop "Cargo.toml names no version"
        if [ "$old" != "$version" ]; then
            [ "$(printf '%s\n%s\n' "${old%%-*}" "$version" | sort -V | tail -n 1)" = "$version" ] || stop "$version is older than $old"
            set_version "$old"
            git commit -qam "release: $tag"
            # The branch of a start before is this commit again, with its checks: only its time differs.
            if git fetch -q origin "release/$tag" 2>/dev/null &&
                [ "$(git rev-parse 'FETCH_HEAD^' 'FETCH_HEAD^{tree}')" = "$(git rev-parse 'HEAD^' 'HEAD^{tree}')" ]; then
                git checkout -q --detach FETCH_HEAD
            fi
            say "GitHub tests $version: about 20 minutes"
            land "release/$tag" "release: $tag"
            git checkout -q --detach origin/main
            [ "$(version_here)" = "$version" ] || stop "main has the version $(version_here) after the merge"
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
        pause "the files of $tag are not there yet"
    done

    # Only what a machine of GitHub built from the tagged commit gets the seal. A machine that somebody added to the
    # repository could build other bytes from the same commit.
    for file in "$work"/built/pulsar-*-linux; do
        gh attestation verify "$file" --repo "$repo" --signer-workflow "$repo/.github/workflows/release.yml" \
            --source-digest "$commit" --source-ref "refs/tags/$tag" --deny-self-hosted-runners >/dev/null ||
            stop "GitHub does not attest ${file##*/} as built from $commit, so nothing is sealed"
    done
    { printf 'version %s\n' "$version" && (cd "$work/built" && sha256sum pulsar-aarch64-linux pulsar-x86_64-linux); } >"$work/release"
    grep -v -e '^#' -e '^[[:space:]]*$' release/keys | sed 's/^/pulsar-release namespaces="pulsar-release" /' >"$work/signers" || true
    [ -s "$work/signers" ] || stop "release/keys of $tag has no key, so no computer would take this release"

    git fetch -q origin main && git checkout -q --detach origin/main
    # The installer that checks the seal goes to its public address together with the seal, never before it.
    if ! { cmp -s "$work/release" .claude-plugin/release && check .claude-plugin/release.sig && cmp -s release/installer.sh install.sh; }; then
        now="$(sed -n 's/^version //p' .claude-plugin/release 2>/dev/null || true)"
        [ -z "$now" ] || [ "$(printf '%s\n%s\n' "$now" "$version" | sort -V | tail -n 1)" = "$version" ] ||
            stop "main names the release $now already, which is newer"
        # The branch of a start before counts when it is these files on this `main`, with the owner's seal.
        if git fetch -q origin "release/$tag-sealed" 2>/dev/null &&
            [ "$(git rev-parse 'FETCH_HEAD^')" = "$(git rev-parse origin/main)" ] &&
            git diff --quiet origin/main FETCH_HEAD -- . ':!.claude-plugin/release' ':!.claude-plugin/release.sig' ':!install.sh' &&
            git show FETCH_HEAD:install.sh 2>/dev/null | cmp -s - release/installer.sh &&
            git show FETCH_HEAD:.claude-plugin/release 2>/dev/null | cmp -s - "$work/release" &&
            git show FETCH_HEAD:.claude-plugin/release.sig >"$work/left.sig" 2>/dev/null && check "$work/left.sig"; then
            git checkout -q --detach FETCH_HEAD
        else
            say "the seal of $version: ssh-keygen asks for the passphrase of the key"
            ssh-keygen -Y sign -q -f "$key" -n pulsar-release "$work/release" || stop "there is no seal"
            check "$work/release.sig" || stop "that key is not one of release/keys, so no computer would take its seal"
            cp "$work/release" "$work/release.sig" .claude-plugin/
            cp release/installer.sh install.sh
            git add .claude-plugin/release .claude-plugin/release.sig install.sh
            git commit -qm "release: $tag, sealed"
        fi
        say "sealed. GitHub checks the seal: about 2 minutes"
        land "release/$tag-sealed" "release: $tag, sealed"
        say "main has the sealed release $version"
    fi
    # The state of `main` that brought the seal in: the merge of its pull request.
    sealed="$(git log -1 --first-parent --format=%H origin/main -- .claude-plugin/release .claude-plugin/release.sig)"

    # The page that all people share comes out before any computer gets the version: an older page opens no sign-in of a newer
    # program. The program itself brings it, the one that GitHub attests.
    case "$(uname -m)" in aarch64 | arm64) own=aarch64 ;; *) own=x86_64 ;; esac
    chmod +x "$work/built/pulsar-$own-linux"
    say "the control page: up to 12 minutes, until GitHub shows it"
    "$work/built/pulsar-$own-linux" page --bring-out lucazzola-pulsar >&2 || stop "the control page did not come out"

    git clone -q "$from/$skills" "$work/skills" || stop "$skills did not come"
    cd "$work/skills"
    market=.claude-plugin/marketplace.json
    jq -e '[.plugins[] | select(.name == "pulsar") | .source.sha] | length == 1 and .[0] != null' "$market" >/dev/null ||
        stop "$market of $skills has no entry of pulsar with a source.sha: name main and $sealed there by hand"
    # `ref` is `main`: the sealed commit comes after the tag.
    jq --arg sha "$sealed" '(.plugins[] | select(.name == "pulsar") | .source) |= (.ref = "main" | .sha = $sha)' \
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
