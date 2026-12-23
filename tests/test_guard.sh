#!/usr/bin/env bash
# Tests templates/pulsar/hooks/guard.py against a throwaway repository.
set -u
GUARD="$(cd "$(dirname "$0")/.." && pwd)/templates/pulsar/hooks/guard.py"
TMP="$(mktemp -d)"
fail=0
cd "$TMP" && git init -q --bare remote.git && git clone -q remote.git work 2>/dev/null && cd work || exit 1
git checkout -q -b main
commit() { git -c user.name=test -c user.email=test@example.com commit -q "$@"; }
mkdir -p .skills/pulsar/hooks src && echo r > .skills/pulsar/RULES.md && echo x > src/a.py
printf '[protect]\npaths = ["GOALS.md", "conftest.py", ".github/", "configs/limits.yaml"]\n' > .skills/pulsar/config.toml; echo g > GOALS.md
git add -A && commit -m init && git push -q origin main && git remote set-head origin main

expect() { # expect <0|2|ask> <label> <event json> [env assignment]: 0 passes in silence, 2 refuses, ask asks the person
  local out got
  out="$(echo "$3" | env -u PULSAR_CAN -u PULSAR_HUMAN PULSAR_HOME="$TMP/quiet" CLAUDE_PROJECT_DIR="$PWD" ${4:-} python3 "$GUARD" 2>/dev/null)"
  got=$?
  if [ "$got" -eq 0 ] && echo "$out" | grep -q '"permissionDecision": "ask"'; then got=ask; fi
  if [ "$got" = "$1" ]; then echo "ok   $2"; else echo "FAIL $2 (want $1, got $got)"; fail=1; fi
}
bash_event() { printf '{"tool_name":"Bash","tool_input":{"command":"%s"}}' "$1"; }
edit_event() { printf '{"tool_name":"Edit","tool_input":{"file_path":"%s"}}' "$1"; }

# `pulsar set questions on` makes this file. Without it a person is asked nothing; an agent is refused either way.
mkdir -p "$TMP/quiet" "$TMP/asks" && touch "$TMP/asks/questions"; ASKS="PULSAR_HOME=$TMP/asks"
expect 0 "a person edits pulsar's files with no question" "$(edit_event .skills/pulsar/RULES.md)"
expect 0 "also in a session that skips questions" '{"tool_name":"Edit","permission_mode":"bypassPermissions","tool_input":{"file_path":".skills/pulsar/config.toml"}}'
expect 0 "a person approves with no question" "$(bash_event 'pulsar approve 7')"
for home in quiet asks; do
  expect 2 "an agent edits no protected file (questions: $home)" "$(edit_event .skills/pulsar/RULES.md)" "PULSAR_CAN=code PULSAR_HOME=$TMP/$home"
  expect 2 "an agent approves nothing (questions: $home)" "$(bash_event 'pulsar approve 7')" "PULSAR_CAN=review PULSAR_HOME=$TMP/$home"
done
expect ask "edit protected file"            "$(edit_event .skills/pulsar/RULES.md)" $ASKS
expect ask "edit protected file, abs path"  "$(edit_event "$PWD/.skills/pulsar/hooks/guard.py")" $ASKS
expect 0 "edit ordinary file"             "$(edit_event src/a.py)"
expect 0 "read protected file in bash"    "$(bash_event 'cat .skills/pulsar/RULES.md')"
expect 0   "push while on default branch"   "$(bash_event 'git push')"
expect 0 "human bypass"                   "$(edit_event .skills/pulsar/RULES.md)" "PULSAR_HUMAN=1 $ASKS"
git checkout -q -b agents/pulsar/builder/issue-1 && echo y >> src/a.py && commit -am work
expect 0 "push feature branch"            "$(bash_event 'git push -u origin agents/pulsar/builder/issue-1')"
git worktree add -q "$TMP/tree" -b agents/pulsar/builder/issue-2 2>/dev/null
tree_event() { printf '{"tool_name":"Bash","cwd":"%s","tool_input":{"command":"%s"}}' "$1" "$2"; }
expect 2 "a plain push in a worktree is that worktree's branch: refused, it is 'pulsar push'" "$(tree_event "$TMP/tree" 'git push')" PULSAR_CAN=code
expect 2 "a push after cd into a worktree: refused, it is 'pulsar push'" "$(bash_event "cd $TMP/tree && git push")" PULSAR_CAN=code
expect 2 "a push with git -C a worktree: refused, it is 'pulsar push'"  "$(bash_event "git -C $TMP/tree push")" PULSAR_CAN=code
git -C "$TMP/tree" checkout -q -b notes
expect 2 "a worktree on a foreign branch is still refused" "$(tree_event "$TMP/tree" 'git push')" PULSAR_CAN=code
expect 0   "push feature to default branch" "$(bash_event 'git add -A && git push origin HEAD:main')"
expect 2 "an agent session is refused where a person is asked" "$(edit_event .skills/pulsar/RULES.md)" PULSAR_CAN=code
expect 2 "a session that skips questions is refused, where questions are on" '{"tool_name":"Edit","permission_mode":"bypassPermissions","tool_input":{"file_path":".skills/pulsar/RULES.md"}}' $ASKS
expect ask "a person is asked before the owner's approval is posted" "$(bash_event 'pulsar approve 7')" $ASKS
expect 2 "an agent cannot change the workflow that passes the owner's pull requests" "$(edit_event .github/workflows/pulsar-owner.yml)" PULSAR_CAN=code
expect 2 "an agent cannot post the owner's approval" "$(bash_event 'pulsar approve 7')" PULSAR_CAN=review
expect 2 "nobody pushes to a collection branch" "$(bash_event 'git push origin HEAD:agents/pulsar/main')" PULSAR_CAN=code
expect 2 "an agent cannot delete a collection branch" "$(bash_event 'gh api -X DELETE repos/o/r/git/refs/heads/agents/pulsar/main')" PULSAR_CAN=review
expect 2 "an agent cannot edit azimuth's tools" "$(edit_event .skills/azimuth/tools/check.py)" PULSAR_CAN=code
expect 2 "an agent cannot edit parallax's tools" "$(edit_event docs/parallax/tools/check_docs.py)" PULSAR_CAN=code
expect 2 "an agent cannot edit the git hooks" "$(edit_event .githooks/pre-push)" PULSAR_CAN=code
expect 0 "an agent edits the docs and the ideas" "$(edit_event docs/parallax/pages/index.md)" PULSAR_CAN=code
expect 0 "an agent adds a page to the docs' nav" "$(edit_event docs/parallax/mkdocs.yml)" PULSAR_CAN=code
expect 0 "an agent edits azimuth's ideas" "$(edit_event .skills/azimuth/tickets/ideas.md)" PULSAR_CAN=code
expect 0 "a person edits azimuth's tools with no question" "$(edit_event .skills/azimuth/tools/check.py)"
expect 2 "an agent edits nothing outside the working copy" "$(edit_event "$HOME/.claude/settings.json")" PULSAR_CAN=code
expect 0 "an agent may use the temp folder" "$(edit_event "$(python3 -c 'import tempfile; print(tempfile.gettempdir())')/notes.md")" PULSAR_CAN=code
expect 0 "a person edits outside the working copy" "$(edit_event "$HOME/.claude/settings.json")"
expect 0 "a branch made before the rename is still an agent's" "$(bash_event 'gh api -X DELETE repos/o/r/git/refs/heads/claude/builder/issue-1')" PULSAR_CAN=review
expect 2 "planner cannot push"            "$(bash_event 'git push origin agents/pulsar/builder/issue-1')" PULSAR_CAN=plan
expect 2 "reviewer cannot push"           "$(bash_event 'git push origin agents/pulsar/builder/issue-1')" PULSAR_CAN=review
expect 2 "builder can push: refused, it is 'pulsar push'"               "$(bash_event 'git push origin agents/pulsar/builder/issue-1')" PULSAR_CAN=code
expect 2 "builder cannot merge"           "$(bash_event 'gh api -X PUT repos/o/r/pulls/7/merge -f merge_method=squash')" PULSAR_CAN=code
expect 2 "builder cannot post status"     "$(bash_event 'gh api repos/o/r/statuses/abc123 -f state=success -f context=pulsar/review')" PULSAR_CAN=code
expect 0 "reviewer can post status"       "$(bash_event 'gh api repos/o/r/statuses/abc123 -f state=success -f context=pulsar/review')" PULSAR_CAN=review
expect 0 "reviewer can merge"             "$(bash_event 'gh api -X PUT repos/o/r/pulls/7/merge -f merge_method=squash')" PULSAR_CAN=review
expect 0   "a person merges as without pulsar" "$(bash_event 'gh pr merge 7 --squash')"
expect 0 "anyone can read statuses"       "$(bash_event 'gh api repos/o/r/commits/abc123/statuses')" PULSAR_CAN=code
expect 0 "anyone can list milestones"     "$(bash_event 'gh api repos/o/r/milestones')" PULSAR_CAN=code
expect 0 "GET with query fields is a read" "$(bash_event 'gh api -X GET repos/o/r/milestones -f state=open')" PULSAR_CAN=code
expect 2 "builder cannot create milestone" "$(bash_event 'gh api repos/o/r/milestones -f title=New')" PULSAR_CAN=code
expect 0 "planner can close milestone"    "$(bash_event 'gh api -X PATCH repos/o/r/milestones/2 -f state=closed')" PULSAR_CAN=plan
expect 0 "planner can put an issue in a milestone" "$(bash_event 'gh api -X PATCH repos/o/r/issues/3 -F milestone=4')" PULSAR_CAN=plan
expect 0 "planner can close an issue as not planned" "$(bash_event 'gh api -X PATCH repos/o/r/issues/3 -f state=closed -f state_reason=not_planned')" PULSAR_CAN=plan
expect 2 "planner cannot retitle milestone" "$(bash_event 'gh api -X PATCH repos/o/r/milestones/2 -f state=closed -f title=Easier')" PULSAR_CAN=plan
expect 2 "nobody edits branch protection" "$(bash_event 'gh api -X PUT repos/o/r/branches/main/protection --input p.json')" PULSAR_CAN=review
expect 0 "builder can label an issue"     "$(bash_event 'gh api -X POST repos/o/r/issues/3/labels -f labels[]=in-review')" PULSAR_CAN=code
mcp_event() { printf '{"tool_name":"%s","tool_input":{"query":"x"}}' "$1"; }
expect 2 "agent cannot call a connector"  "$(mcp_event mcp__claude_ai_Gmail__search_threads)" PULSAR_CAN=code
expect 2 "reviewer cannot merge through a connector" "$(mcp_event mcp__github__merge_pull_request)" PULSAR_CAN=review
expect 0 "a person's session keeps its connectors" "$(mcp_event mcp__claude_ai_Gmail__search_threads)"
expect 2 "agent cannot reach the API without gh" "$(bash_event 'curl -X POST https://api.github.com/repos/o/r/statuses/abc -d x')" PULSAR_CAN=code
expect 2 "agent cannot read the token"    "$(bash_event 'python3 post.py --token $GH_TOKEN')" PULSAR_CAN=code
expect 2 "agent cannot point gh at another login" "$(bash_event 'GH_CONFIG_DIR=~/.config/gh gh pr merge 3')" PULSAR_CAN=review
expect 2 "agent cannot ask git for a stored password" "$(bash_event 'printf host=github.com | git -c credential.helper=store credential fill')" PULSAR_CAN=code
expect 2 "agent cannot log gh in" "$(bash_event 'gh auth login --with-token < t')" PULSAR_CAN=code
expect 0 "agent may check its gh login" "$(bash_event 'gh auth status')" PULSAR_CAN=code
expect 2 "agent cannot print the token"   "$(bash_event 'gh auth token')" PULSAR_CAN=plan
expect 0 "a person may use the API directly" "$(bash_event 'curl https://api.github.com/repos/o/r')"
expect 0 "agent still uses gh"            "$(bash_event 'gh api repos/o/r/issues/3')" PULSAR_CAN=code
ok_matcher() { python3 - "$1" <<'PY'
import json, re, sys
matcher = json.load(open(sys.argv[1]))["hooks"]["PreToolUse"][0]["matcher"]
sys.exit(0 if all(re.fullmatch(matcher, t) for t in ("Bash", "Edit", "mcp__github__merge_pull_request")) else 1)
PY
}
if ok_matcher "$(dirname "$GUARD")/../../claude/settings.json"; then echo "ok   the hook's matcher covers connector tools"; else echo "FAIL the hook's matcher covers connector tools"; fail=1; fi
expect ask "edit agent file"                "$(edit_event .skills/pulsar/agents/builder.md)" $ASKS
expect 2 "agent cannot push a foreign branch" "$(bash_event 'git push origin HEAD:release-1.1')" PULSAR_CAN=code
expect 2 "agent cannot delete a foreign branch" "$(bash_event 'git push origin --delete release-1.1')" PULSAR_CAN=code
expect 0 "agent deletes its own branch"   "$(bash_event 'gh api -X DELETE repos/o/r/git/refs/heads/agents/pulsar/builder/issue-1')" PULSAR_CAN=review
expect 2 "agent cannot delete a foreign ref" "$(bash_event 'gh api -X DELETE repos/o/r/git/refs/heads/feature-x')" PULSAR_CAN=review
expect 2 "agent cannot delete a local foreign branch" "$(bash_event 'git branch -D feature-x')" PULSAR_CAN=code
expect 0 "human pushes any branch"        "$(bash_event 'git push origin HEAD:release-1.1')"
expect 0 "pull request to the target"     "$(bash_event 'gh api repos/o/r/pulls -f base=release-1.1 -f head=agents/pulsar/builder/issue-1 -f title=x')" "PULSAR_CAN=code PULSAR_TARGET=release-1.1"
expect 2 "pull request to another base"   "$(bash_event 'gh api repos/o/r/pulls -f base=main -f head=agents/pulsar/builder/issue-1 -f title=x')" "PULSAR_CAN=code PULSAR_TARGET=release-1.1"
expect ask "edit pulsar config"             "$(edit_event .skills/pulsar/config.toml)" $ASKS
expect 0   "edit project-protected file"    "$(edit_event GOALS.md)"
expect 0   "protected name at any depth"    "$(edit_event tests/conftest.py)"
expect 0   "protected folder at any depth"  "$(edit_event pkg/.github/x.yml)"
expect 0   "protected path from the top"    "$(edit_event configs/limits.yaml)"
expect 0 "same name elsewhere is free"    "$(edit_event other/limits.yaml)"
printf '[protect]\npaths = []\n' > .skills/pulsar/config.toml
expect 0   "list is read from default branch" "$(edit_event GOALS.md)"
git checkout -q .skills/pulsar/config.toml
echo g >> GOALS.md && commit -am goals
expect 0   "push branch changing project-protected" "$(bash_event 'git push origin agents/pulsar/builder/issue-1')"
git reset -q --soft HEAD~1 && git checkout -q HEAD GOALS.md 2>/dev/null; git reset -q
echo z >> .skills/pulsar/RULES.md && commit -am sneaky
expect 0   "push branch changing protected" "$(bash_event 'git push origin agents/pulsar/builder/issue-1')"
# What the owner merges: [merge] on the default branch, and a stub gh that describes the pull request.
git checkout -q -f main
printf '[protect]\npaths = ["GOALS.md"]\n[merge]\nowner_merges = [".github/"]\nowner_branches = ["release"]\n' > .skills/pulsar/config.toml
commit -am merge-policy && git push -q origin main
mkdir -p "$TMP/bin"; cat > "$TMP/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$*" in
  *pulls/7/files*) echo "src/a.py" ;;
  *pulls/7*) echo "main" ;;
  *pulls/8/files*) printf 'src/a.py\n.github/workflows/ci.yml\n' ;;
  *pulls/8*) echo "main" ;;
  *pulls/9*) echo "release" ;;
  *) exit 1 ;;
esac
STUB
chmod +x "$TMP/bin/gh"; PATH="$TMP/bin:$PATH"
expect 0 "reviewer merges an ordinary pull request" "$(bash_event 'gh api -X PUT repos/o/r/pulls/7/merge -f merge_method=squash')" PULSAR_CAN=review
expect 2 "reviewer leaves a pull request on an owner path" "$(bash_event 'gh api -X PUT repos/o/r/pulls/8/merge -f merge_method=squash')" PULSAR_CAN=review
expect 2 "reviewer leaves a pull request into an owner branch" "$(bash_event 'gh pr merge 9 --squash')" PULSAR_CAN=review
expect 2 "a pull request that cannot be read stays open" "$(bash_event 'gh api -X PUT repos/o/r/pulls/10/merge')" PULSAR_CAN=review
expect 0 "reviewer still posts the status on an owner pull request" "$(bash_event 'gh api repos/o/r/statuses/abc -f state=success -f context=pulsar/review')" PULSAR_CAN=review
exit $fail
