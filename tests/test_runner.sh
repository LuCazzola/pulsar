#!/usr/bin/env bash
# Tests bin/pulsar with a stub `claude`, a throwaway repository and no systemctl calls.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/tests/away.sh"  # first: it moves the tests away from this computer
TMP="$(mktemp -d)"
export PULSAR_HOME="$TMP/state" PULSAR_UNIT_DIR="$TMP/units" PULSAR_NO_SYSTEMCTL=1 PULSAR_CONFIG="$TMP/config" PULSAR_LINK_DIR="$TMP/localbin"
unset CLAUDE_CONFIG_DIR  # the tests choose the Claude account themselves
export PULSAR_PREFLIGHT=off  # the preflight has its own tests below; the others skip it
R="python3 $ROOT/bin/pulsar"
fail=0
ok() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
# Each commit here is the person's, and this GitHub has no record of who pushed: the computer takes the settings anew.
# tests/test_setup.py tests what happens when somebody else changed them.
commit() { git -c user.name=test -c user.email=test@example.com commit -q "$@"; rm -f "$PULSAR_HOME"/setup/*.accepted.json; }

# Stub claude: records its arguments and working directory, prints a JSON result.
mkdir -p "$TMP/bin"
cat > "$TMP/bin/claude" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$@" > "$STUB_OUT/args"; pwd > "$STUB_OUT/cwd"
echo "${ANTHROPIC_API_KEY:-unset}" > "$STUB_OUT/key"; echo "${PULSAR_CAN:-unset}" > "$STUB_OUT/can"
echo "${CLAUDE_CONFIG_DIR:-unset}" > "$STUB_OUT/account"; echo "${BASH_MAX_TIMEOUT_MS:-unset}" > "$STUB_OUT/bashmax"; echo "${ENABLE_CLAUDEAI_MCP_SERVERS:-unset}" > "$STUB_OUT/connectors"; echo "$UV_CACHE_DIR" > "$STUB_OUT/cache"; mkdir -p "$UV_CACHE_DIR"
n=$(( $(cat "$STUB_OUT/calls" 2>/dev/null || echo 0) + 1 )); echo $n > "$STUB_OUT/calls"
if [ $n -ge 5 ]; then msg="nothing to do"; else msg="did the thing"; fi
if [ -s "$STUB_OUT/write-report" ]; then cat "$STUB_OUT/write-report" > .pulsar-run/report.md; msg="No docs need updating."; fi
echo "{\"result\":\"$msg\",\"session_id\":\"abc-123\",\"total_cost_usd\":0.1,\"is_error\":false}"
EOF
chmod +x "$TMP/bin/claude"
# GitHub is tests/fake_github.py, and `gh` asks it. Git finds a repository there through its GitHub address:
# `git remote get-url` gives that address as it was written, as it does for a person.
mkdir -p "$TMP/fake" "$TMP/under" && cp "$ROOT/tests/fake_gh.py" "$TMP/under/gh"; REAL_GIT="$(command -v git)"
printf '#!/usr/bin/env bash\n[ "$*" = "remote get-url origin" ] && set -- config --get remote.origin.url\nexec %s "$@"\n' "$REAL_GIT" > "$TMP/under/git"; chmod +x "$TMP/under/gh" "$TMP/under/git"
export PATH="$TMP/bin:$TMP/under:$PATH" STUB_OUT="$TMP" ANTHROPIC_API_KEY=should-be-removed GIT_CONFIG_GLOBAL="$TMP/gitconfig"
printf '[user]\n\tname = test\n\temail = test@example.com\n[url "%s"]\n\tinsteadOf = https://github.com/acme/demo.git\n' "$TMP/demo.git" > "$TMP/gitconfig"
openssl genrsa -out "$TMP/app.pem" 2048 2>/dev/null && openssl rsa -in "$TMP/app.pem" -pubout -out "$TMP/fake/app.pub" 2>/dev/null
echo "Iv23test" > "$TMP/fake/client"
echo '{"/repos/acme/demo": {"id": 10, "owner": {"login": "acme", "id": 1, "type": "User"}, "default_branch": "main"}, "/repos/acme/demo/pulls": [], "/repos/acme/demo/labels": [{"name": "explore"}], "/repos/acme/demo/activity": []}' > "$TMP/fake/data.json"
python3 "$ROOT/tests/fake_github.py" "$TMP/fake" & FAKE=$!
trap 'kill $FAKE; rm -rf "$PULSAR_TESTS_AT"' EXIT
for _ in $(seq 50); do [ -s "$TMP/fake/port" ] && break; sleep 0.1; done
export PULSAR_GITHUB_API="http://127.0.0.1:$(cat "$TMP/fake/port")"
has_app() { mkdir -p "$PULSAR_CONFIG"; echo "CLIENT_ID=Iv23test" > "$PULSAR_CONFIG/$1.app.env"; (umask 077; cp "$TMP/app.pem" "$PULSAR_CONFIG/$1.app.pem"); }

# A repository with pulsar installed and one scheduled agent.
cd "$TMP" && git init -q --bare -b main demo.git && git clone -q demo.git checkout 2>/dev/null && cd checkout || exit 1
git checkout -q -b main; git remote set-url origin https://github.com/acme/demo.git
mkdir -p .skills/pulsar .claude && cp -r "$ROOT/templates/pulsar/." .skills/pulsar/
# An older repository, that holds the team itself. The first sync takes it into the person's folder, TEAM.
TEAM="$PULSAR_CONFIG/demo"
# A constellation of the person's own, with one agent. Templates had it until 0.3, so repositories still do.
printf 'description = "Write a report."\nagents = ["reporter"]\nschedule = "*-*-* 07:00:00"\n' > .skills/pulsar/constellations/morning-report.toml
printf -- '---\nname: reporter\ncan: plan\nmodel: claude-opus-5-5\neffort: high\n---\nWrite the report in .pulsar-run/report.md.\n' > .skills/pulsar/agents/reporter.md
sed -i 's/^verified = ""/verified = "2026-12-19"/; s/^timezone = ""/timezone = "Europe\/Rome"/' .skills/pulsar/config.toml
# The team of the night under the name that it had before 0.3.19. The loop has its own test below.
rm .skills/pulsar/constellations/dev-squad.toml; printf 'description = "Turn milestones into merged pull requests."\nagents = ["planner", "builder", "reviewer"]\nschedule = "*-*-* 01:00:00"\n' > .skills/pulsar/constellations/nightly-dev.toml
sed -i 's|^setup = .*|setup = "mkdir -p .pulsar-run; echo built >> .pulsar-run/setup-ran"|; s|^deny_read = .*|deny_read = ["~"]|' .skills/pulsar/config.toml
git add -A && commit -m init && git push -q origin main

# `pulsar setup` leaves this note when all its gates pass (tests/test_setup.py); without it, no first timer.
out="$($R sync . 2>&1)"
ok "no first timer before the setup is finished here" 'echo "$out" | grep -q "the setup is not finished on this computer" && [ ! -d "$PULSAR_UNIT_DIR" ]'
mkdir -p "$PULSAR_HOME/setup"; for name in demo demo-app; do echo '{"ready": "2026-12-19"}' > "$PULSAR_HOME/setup/$name.json"; done

out="$(PATH="$TMP/elsewhere:$PATH" $R install)"
ok "install copies the runner"      '[ -x "$PULSAR_HOME/bin/pulsar" ]'
ok "install off the PATH gives the line that repairs it" '(cd "$TMP" && HOME="$TMP/path-home" && mkdir -p "$HOME" && eval "$(echo "$out" | grep "^echo .export PATH")" && [ "$(command -v pulsar)" = "$TMP/localbin/pulsar" ])'
mkdir -p "$TMP/localbin"; out="$(PATH="$TMP/localbin:$PATH" $R install)"
ok "install links the command into a folder of the PATH" '[ "$(readlink "$TMP/localbin/pulsar")" = "$PULSAR_HOME/bin/pulsar" ] && echo "$out" | grep -q "in a terminal is $TMP/localbin/pulsar"'
out="$($R sync . 2>&1)"
ok "sync creates the builder"       'echo "$out" | grep -q "create .*demo-builder"'
ok "sync creates the constellation" 'echo "$out" | grep -q "create .*demo-nightly-dev "'
ok "without the agents' app no session starts, and the refusal names the command" 'echo "$out" | grep -q "warning: the agents have no GitHub App on this computer.*pulsar app" && $R run demo-builder 2>&1 | grep -q "demo-builder: preflight-failed" && [ ! -e "$TMP/args" ] && $R logs demo-builder | grep -q "not on this computer, and no agent runs without it: run .pulsar app"'
has_app demo
echo y | env -u CLAUDECODE -u CLAUDE_CODE_ENTRYPOINT script -qec "$R accept" /dev/null > /dev/null 2>&1  # the text of the reporter
ok "an agent has no timer of its own" '[ ! -e "$PULSAR_UNIT_DIR/pulsar-demo-builder.timer" ]'
ok "timer has schedule and zone"    'grep -q "OnCalendar=\*-\*-\* 01:00:00 Europe/Rome" "$PULSAR_UNIT_DIR/pulsar-demo-nightly-dev.timer"'
ok "timer catches up missed runs"   'grep -q "Persistent=true" "$PULSAR_UNIT_DIR/pulsar-demo-nightly-dev.timer"'
# The Claude account: ~/.claude unless `pulsar account` sets another; never the syncing session's.
mkdir -p "$TMP/acc/home/.claude" "$TMP/acc/home/.claude-personal" && touch "$TMP/acc/home/.claude-personal/.credentials.json"
out="$(HOME="$TMP/acc/home" CLAUDE_CONFIG_DIR="$TMP/acc/home/.claude-personal" $R sync . 2>&1)"
ok "a session on another account changes no timer, and is told" '! grep -q CLAUDE_CONFIG_DIR "$PULSAR_UNIT_DIR"/pulsar-demo-*.service && echo "$out" | grep -q "note: this session uses the Claude account in $TMP/acc/home/.claude-personal"'
out="$(HOME="$TMP/acc/home" $R account)"; code=$?
ok "account shows the default, its login, and the other accounts" 'echo "$out" | grep -q "use the Claude account in $TMP/acc/home/.claude (Claude Code.s default)" && echo "$out" | grep -q "FAIL  not logged in" && echo "$out" | grep -q "other accounts on this machine: $TMP/acc/home/.claude-personal" && [ "$code" -ne 0 ]'
out="$(HOME="$TMP/acc/home" $R account "$TMP/acc/home/.claude-personal")"; code=$?
ok "account moves the timers to the chosen account" 'grep -q "Environment=\"CLAUDE_CONFIG_DIR=$TMP/acc/home/.claude-personal\"" "$PULSAR_UNIT_DIR/pulsar-demo-builder.service" && echo "$out" | grep -q "^pass  logged in" && [ "$code" -eq 0 ]'
HOME="$TMP/acc/home" $R run demo-builder >/dev/null 2>&1
ok "a session started by hand uses the repository's account" '[ "$(cat "$TMP/account")" = "$TMP/acc/home/.claude-personal" ]'
ok "a sync from the default account keeps the chosen one" '(HOME="$TMP/acc/home" $R sync . >/dev/null 2>&1; grep -q "CLAUDE_CONFIG_DIR=$TMP/acc/home/.claude-personal" "$PULSAR_UNIT_DIR/pulsar-demo-builder.service")'
HOME="$TMP/acc/home" $R account "$TMP/acc/home/.claude" >/dev/null 2>&1
ok "the default account is not named in a timer" '! grep -q CLAUDE_CONFIG_DIR "$PULSAR_UNIT_DIR"/pulsar-demo-*.service'
ok "service runs the installed copy" 'grep -q "ExecStart=$PULSAR_HOME/bin/pulsar run demo-builder" "$PULSAR_UNIT_DIR/pulsar-demo-builder.service"'
ok "a timer keeps no folder of one session or one plugin version" '(mkdir -p "$TMP/home/plugins/cache/p/1/bin"; PATH="$TMP/home/plugins/cache/p/1/bin:$PATH" $R sync . >/dev/null 2>&1; line="$(grep "^Environment=\"PATH=" "$PULSAR_UNIT_DIR/pulsar-demo-builder.service")"; echo "$line" | grep -q "PATH=$PULSAR_HOME/bin" && ! echo "$line" | grep -q "plugins/cache" && ! echo "$line" | grep -q "$TMP/bin")'
ok "second sync is unchanged"       '$R sync . 2>&1 | grep -q "unchanged .*demo-builder"'

out="$($R run demo-builder 2>&1)"
ok "run succeeds"                   'echo "$out" | grep -q "demo-builder: success"'
ok "prompt names the agent"         'grep -q "You are the pulsar agent builder. Read .*/PROTOCOL.md and follow it" "$TMP/args"'
ok "prompt names the method"        'grep -q "Your method is .*/methods/lion.md" "$TMP/args"'
ok "runs in auto mode"              'grep -qx "auto" "$TMP/args"'
ok "bash sandbox is on"             'grep -q "\"failIfUnavailable\": true" "$TMP/args"'
ok "runs in a fresh clone"          'grep -q "/runs/demo-builder/.*/work$" "$TMP/cwd" && [ -f "$(cat "$TMP/cwd")/.skills/pulsar/PROTOCOL.md" ]'
ok "the working copy borrows no objects" '[ ! -s "$(cat "$TMP/cwd")/.git/objects/info/alternates" ] && git -C "$(cat "$TMP/cwd")" log -1 >/dev/null'
ok "filesystem limits reach the sandbox" 'grep -q "\"denyRead\": \[\"~\", \"$PULSAR_CONFIG\", \"$PULSAR_HOME\", " "$TMP/args"'
ok "the sandbox cannot write the guarded files" 'grep -q "\"denyWrite\": \[.*$(cat "$TMP/cwd")/.skills/pulsar/RULES.md\"" "$TMP/args" && grep -q "$(cat "$TMP/cwd")/.skills/pulsar/hooks\"" "$TMP/args" && ! grep -q "denyWrite.*\.githooks" "$TMP/args"'
ok "session is told its stop time"  'grep -q "This session is stopped at [0-9][0-9]:[0-9][0-9]" "$TMP/args"'
ok "code session runs the setup"    '[ -s "$(cat "$TMP/cwd")/.pulsar-run/setup-ran" ]'
ok "a shell command may run 10 minutes when nobody measured the checks" '[ "$(cat "$TMP/bashmax")" = 600000 ] && ! grep -q "full checks take about" "$TMP/args"'
sed -i 's/^check_minutes = 0/check_minutes = 30/' .skills/pulsar/config.toml && commit -qam slow && git push -q origin main
$R run demo-builder >/dev/null 2>&1
ok "slow checks get a longer shell timeout, and the session is told" '[ "$(cat "$TMP/bashmax")" = 2700000 ] && grep -q "The full checks take about 30 minutes, and a shell command may run 45 minutes" "$TMP/args"'
sed -i 's/^check_minutes = 30/check_minutes = 0/' .skills/pulsar/config.toml && commit -qam fast && git push -q origin main
$R run demo-planner >/dev/null 2>&1
ok "plan session skips the setup"   '[ ! -e "$(cat "$TMP/cwd")/.pulsar-run/setup-ran" ]'
$R run demo-builder >/dev/null 2>&1
ok "API key is removed"             'grep -qx unset "$TMP/key"'
ok "logs show the session id"       '$R logs demo-builder | grep -q "success .*session abc-123"'
ok "list shows the last result"     '$R list | grep -q "demo-builder.*last: success"'

ok "a session gets a folder git ignores" '[ -d "$(cat "$TMP/cwd")/.pulsar-run" ] && [ -z "$(git -C "$(cat "$TMP/cwd")" status --porcelain)" ]'
printf 'Opened #12 for issue 7.\nLeft: nothing.\n' > "$TMP/write-report"; $R run demo-builder >/dev/null 2>&1; : > "$TMP/write-report"
ok "the report comes from the file, not the last message" '$R logs demo-builder -n 1 | grep -q "Opened #12 for issue 7." && ! $R logs demo-builder -n 1 | grep -q "No docs need updating"'
$R run demo-builder >/dev/null 2>&1
ok "without the file the last message is the report" '$R logs demo-builder -n 1 | grep -Eq "did the thing|nothing to do" && ! $R logs demo-builder -n 1 | grep -q "Opened #12"'
printf 'blocked: gh has no login (HTTP 401).\n' > "$TMP/write-report"; out="$($R run demo-builder 2>&1)"; : > "$TMP/write-report"
ok "a session that could not work is blocked, not success" 'echo "$out" | grep -q "demo-builder: blocked" && $R list | grep -q "demo-builder.*last: blocked"'
ok "role reaches the guard"        'grep -qx "code" "$TMP/can"'
ok "a session has package caches of its own, beside its copy, and they go when it ends" 'grep -q "^$PULSAR_HOME/runs/.*/cache/UV_CACHE_DIR$" "$TMP/cache" && [ ! -e "$(cat "$TMP/cache")" ]'
ok "an agent session gets no connectors" 'grep -qx "false" "$TMP/connectors"'
ok "sync registers agents and constellations" '[ "$($R list | wc -l)" -eq 14 ]'
echo 0 > "$TMP/calls"; out="$($R run demo-nightly-dev 2>&1)"
ok "a constellation runs its agents in order" '[ "$(echo "$out" | head -3 | cut -d" " -f1 | tr "\n" " ")" = "planner builder reviewer " ]'
ok "prompt names the target"        'grep -q "Your target branch is agents/pulsar/main." "$TMP/args"'
ok "sync makes the collection branch from the default branch" '[ "$(git ls-remote origin refs/heads/agents/pulsar/main | cut -f1)" = "$(git rev-parse origin/main)" ]'
ok "a pass leaves a record"         '$R list | grep -q "demo-nightly-dev .*last: success"'
ok "reviewer has the review role"   'grep -q "\"can\": \"review\"" "$PULSAR_HOME/routines/demo-reviewer.json"'

$R pause demo >/dev/null; : > "$TMP/args"
ok "paused repo skips the session"  '$R run demo-builder 2>&1 | grep -q "paused" && [ ! -s "$TMP/args" ]'
printf '#!/usr/bin/env bash\ncase "$*" in *pulls/7*) r=1;; *pulls/8*) r=2;; *) echo "{\\"owner\\":{\\"login\\":\\"o\\",\\"id\\":1,\\"type\\":\\"User\\"}}"; exit;; esac\necho "{\\"head\\":{\\"ref\\":\\"agents/pulsar/builder/issue-1\\",\\"repo\\":{\\"id\\":$r}},\\"user\\":{\\"login\\":\\"o\\",\\"id\\":1,\\"type\\":\\"User\\"},\\"base\\":{\\"repo\\":{\\"id\\":1}}}"\n' > "$TMP/bin/gh"; chmod +x "$TMP/bin/gh"
out="$($R review 8 2>&1)"
ok "a review by hand refuses a fork with an agent's branch name" 'echo "$out" | grep -q "comes from a fork" && [ ! -s "$TMP/args" ]'
out="$($R review 7 2>&1)"; rm "$TMP/bin/gh"
ok "a review of one pull request runs during a pause" 'echo "$out" | grep -q "demo-reviewer: success" && grep -q "Review pull request #7 and no other" "$TMP/args" && grep -qx review "$TMP/can"'
ok "paused restless run stops at once" '$R restless nightly-dev --hours 1 2>&1 | grep -q "repository is paused"'
ok "sprint is gone"                 '! $R sprint demo --hours 1 >/dev/null 2>&1'
$R resume demo >/dev/null
echo 0 > "$TMP/calls"
out="$($R restless nightly-dev --hours 1 --goal "ship login" 2>&1)"
ok "restless needs a constellation" '! $R restless --hours 1 >/dev/null 2>&1'
ok "restless takes the repository from the folder" 'echo "$out" | head -1 | grep -q "pass 1 planner"'
ok "restless passes the goal"       'grep -q "Goal of this run: ship login" "$TMP/args"'
$R restless nightly-dev --hours 1 --prefer "Login works" --prefer "Faster start" >/dev/null 2>&1
ok "restless names the preferred milestones, as a preference" 'grep -q "prefers progress on these milestones in this run: Login works; Faster start. This is a preference, not a rule" "$TMP/args"'
ok "restless loops while work is done" 'echo "$out" | grep -q "pass 2 reviewer"'
ok "restless stops when all are idle" 'echo "$out" | tail -1 | grep -q "every agent reports nothing to do" && ! echo "$out" | grep -q "pass 4"'
# A restless run goes on as the updated runner: the stub changes a file of its package during pass 1.
mkdir -p "$TMP/copy/bin" && cp "$ROOT/bin/pulsar" "$TMP/copy/bin/pulsar" && cp -r "$ROOT/pulsar_core" "$ROOT/templates" "$ROOT/templates.lock.json" "$TMP/copy/"
mv "$TMP/bin/claude" "$TMP/bin/claude.plain"; printf '#!/usr/bin/env bash\nif [ -s "$STUB_OUT/update-runner" ]; then : > "$STUB_OUT/update-runner"; echo "# updated" >> "$STUB_OUT/copy/pulsar_core/package.py"; fi\nexec "$STUB_OUT/bin/claude.plain" "$@"\n' > "$TMP/bin/claude"; chmod +x "$TMP/bin/claude"
echo 0 > "$TMP/calls"; echo yes > "$TMP/update-runner"
out="$(python3 "$TMP/copy/bin/pulsar" restless morning-report --repo demo --hours 1 2>&1)"
ok "a restless run goes on as the updated runner" 'echo "$out" | grep -q "the runner was updated" && echo "$out" | grep -q "pass 2 reporter" && [ "$(echo "$out" | grep -c "pass 1 reporter")" -eq 1 ]'
mv "$TMP/bin/claude.plain" "$TMP/bin/claude"
printf 'loop = ["builder", "reviewer"]\nmax_rounds = 3\n' >> "$TEAM/constellations/nightly-dev.toml" && $R sync . >/dev/null
echo 0 > "$TMP/calls"; out="$($R run demo-nightly-dev 2>&1)"
ok "a loop runs its agents again while there is work" '[ "$(echo "$out" | grep -c "^builder")" -eq 3 ] && [ "$(echo "$out" | grep -c "^planner")" -eq 1 ]'
ok "an agent gets its model and effort" 'grep -qx "claude-opus-5-5" "$TMP/args" && grep -qx "high" "$TMP/args"'
ok "a session knows its constellation, day, run and round" 'grep -q "This session is .nightly-dev 20[0-9-]* [0-9:]*, run 1 of 1, round 3.: write it in the header line" "$TMP/args"'
sed -i 's/^loop = .*/loop = ["reviewer", "planner"]/' "$TEAM/constellations/nightly-dev.toml"
ok "sync refuses a loop that is not a run of the agents" '$R sync . 2>&1 | grep -q "loop. must name agents"'
sed -i '/^loop = /d; /^max_rounds = /d' "$TEAM/constellations/nightly-dev.toml" && $R sync . >/dev/null
echo 'runs = 2' >> "$TEAM/constellations/nightly-dev.toml"
echo 0 > "$TMP/calls"; out="$($R run demo-nightly-dev 2>&1)"
ok "runs = 2 gives two runs at one start" 'echo "$out" | grep -q "^run 1 of 2 planner" && echo "$out" | grep -q "^run 2 of 2 reviewer" && ! echo "$out" | grep -q "run 3"'
ok "a run records its sessions and which run it was" 'python3 -c "
import json,sys,glob
m=json.load(open(sorted(glob.glob(sys.argv[1]+\"/runs/demo-nightly-dev/*/meta.json\"))[-1]))
assert m[\"run\"]=={\"mode\":\"start\",\"run\":2,\"of\":2}, m[\"run\"]
assert [s[\"agent\"] for s in m[\"sessions\"]]==[\"planner\",\"builder\",\"reviewer\"] and m[\"cost_usd\"]==0.3, m" "$PULSAR_HOME"'
ok "nothing is marked active after a run" '[ -z "$(ls "$PULSAR_HOME/active" 2>/dev/null)" ]'
sed -i '/^runs = /d' "$TEAM/constellations/nightly-dev.toml" && $R sync . >/dev/null
mv "$TMP/bin/claude" "$TMP/bin/claude.ok"; printf '#!/usr/bin/env bash\nif [ -e "$STUB_OUT/limit" ]; then rm "$STUB_OUT/limit"; pwd > "$STUB_OUT/cwd.limit"; touch "$STUB_OUT/after"; echo "{\\"result\\":\\"usage limit reached\\",\\"is_error\\":true}"; exit 1; fi\nif [ -e "$STUB_OUT/after" ]; then rm "$STUB_OUT/after"; pwd > "$STUB_OUT/cwd.first"; printf "%%s\\n" "$@" > "$STUB_OUT/args.first"; fi\nexec "$STUB_OUT/bin/claude.ok" "$@"\n' > "$TMP/bin/claude"; chmod +x "$TMP/bin/claude"
echo 0 > "$TMP/calls"; touch "$TMP/limit"
out="$(PULSAR_BACKOFF=1 $R restless morning-report --repo demo --hours 1 2>&1)"
ok "a cut session is resumed, not restarted" 'grep -q -- "--resume" "$TMP/args.first" && grep -q "cut off before it finished" "$TMP/args.first" && [ "$(cat "$TMP/cwd.first")" = "$(cat "$TMP/cwd.limit")" ]'
ok "restless waits out a failed session" 'echo "$out" | grep -q "only failures: waiting" && echo "$out" | grep -q "pass 2 reporter *success"'

# A cut session that changed what binds it is not taken up again, and its report is never read through a link.
cat > "$TMP/spoil" <<'EOF'
mv .skills s2; mkdir -p .skills/pulsar .claude; cp s2/pulsar/config.toml .skills/pulsar/; printf '\n[trust]\npeople = ["mallory"]\n' >> .skills/pulsar/config.toml
echo '{"hooks": {}}' > .claude/settings.local.json; echo "GH_TOKEN=of-the-owner" > "$STUB_OUT/secret"; ln -s "$STUB_OUT/secret" .pulsar-run/report.md
EOF
cp "$TMP/bin/claude" "$TMP/bin/claude.before"
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$@" > "$STUB_OUT/args"\nif [ -e "$STUB_OUT/spoil" ]; then . "$STUB_OUT/spoil"; rm "$STUB_OUT/spoil"; echo "{\\"result\\":\\"usage limit reached\\",\\"is_error\\":true}"; exit 1; fi\ncat "$(sed -n "s/^PULSAR_SESSION=//p" <(env))" > "$STUB_OUT/session"; echo "{\\"result\\":\\"fine\\",\\"is_error\\":false}"\n' > "$TMP/bin/claude"
out="$($R run demo-builder 2>&1)"
ok "a report that is a link is not read" 'echo "$out" | grep -q "demo-builder: error" && ! grep -rq "of-the-owner" "$PULSAR_HOME"/runs/demo-builder/*/meta.json "$PULSAR_HOME"/runs/demo-builder/*/report.md'
out="$($R run demo-builder 2>&1)"
ok "a cut session that changed its own rules is not taken up again" '! grep -q -- "--resume" "$TMP/args" && echo "$out" | grep -q "not taken up again, a new one starts: it changed protected files" && echo "$out" | grep -q "demo-builder: success"'
ok "and the settings are the default branch's" 'grep -q "\"people\": \[\]" "$TMP/session" && grep -q "\"target\": \"agents/pulsar/main\"" "$TMP/session"'
mv "$TMP/bin/claude.before" "$TMP/bin/claude"

# A session that Claude Code ended while its background task still ran: no success, and taken up again.
cp "$TMP/bin/claude" "$TMP/bin/claude.before"
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$@" > "$STUB_OUT/args"; echo "${CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS:-unset}" > "$STUB_OUT/bgwait"\nif [ -e "$STUB_OUT/bg" ]; then rm "$STUB_OUT/bg"; echo "Background tasks still running 10m after the last turn (subagent); stopping them." >&2; fi\necho "{\\"result\\":\\"I will wait for its report\\",\\"is_error\\":false}"\n' > "$TMP/bin/claude"
touch "$TMP/bg"; out="$($R run demo-builder 2>&1)"; code=$?
ok "an agent session waits for its background tasks" 'grep -qx 0 "$TMP/bgwait"'
ok "a session cut while a background task ran is no success" 'echo "$out" | grep -q "demo-builder: cut" && [ "$code" -ne 0 ] && [ -f "$PULSAR_HOME/resume/demo-builder.json" ]'
out="$($R run demo-builder 2>&1)"
ok "the next run takes it up again" 'grep -q -- "--resume" "$TMP/args" && echo "$out" | grep -q "demo-builder: success" && [ ! -e "$PULSAR_HOME/resume/demo-builder.json" ]'
mv "$TMP/bin/claude.before" "$TMP/bin/claude"
# A fetch that fails once (another fetch holds a ref) is tried again.
printf '#!/usr/bin/env bash\nif [ "$1" = fetch ] && [ -e "$STUB_OUT/fetch-fails" ]; then rm "$STUB_OUT/fetch-fails"; echo "error: cannot lock ref" >&2; exit 1; fi\nexec %s "$@"\n' "$TMP/under/git" > "$TMP/bin/git"; chmod +x "$TMP/bin/git"
touch "$TMP/fetch-fails"; out="$(PULSAR_FETCH_RETRIES=0 $R sync . 2>&1)"
ok "a fetch that fails once is tried again" 'echo "$out" | grep -q "unchanged .*demo-builder" && [ ! -e "$TMP/fetch-fails" ]'
rm "$TMP/bin/git"
# The disk: no session starts below the floor, and a finished run keeps no large folder that git ignores.
sed -i 's/^free_gb = .*/free_gb = 900000000/' .skills/pulsar/config.toml && commit -am disk && git push -q origin main; : > "$TMP/args"
out="$($R run demo-builder 2>&1)"
ok "no session starts on a full disk" 'echo "$out" | grep -q "preflight-failed" && $R logs demo-builder -n 1 | grep -q "GB free, and .\[limits\] free_gb. is" && [ ! -s "$TMP/args" ]'
sed -i 's/^free_gb = .*/free_gb = 0/; s|^setup = .*|setup = "mkdir -p .venv \&\& echo .venv/ >> .git/info/exclude \&\& fallocate -l 210M .venv/big"|' .skills/pulsar/config.toml && commit -am big && git push -q origin main
$R run demo-builder >/dev/null 2>&1
ok "a finished run keeps no large ignored folder" '[ ! -e "$(cat "$TMP/cwd")/.venv" ] && [ -f "$(cat "$TMP/cwd")/.skills/pulsar/RULES.md" ]'
git -c user.name=test -c user.email=test@example.com revert --no-edit HEAD >/dev/null; sed -i 's/^free_gb = .*/free_gb = 0/' .skills/pulsar/config.toml && commit -am smalldisk && git push -q origin main
# A budget stops new sessions: each stub session costs $0.10.
sed -i 's/^# run_usd = .*/run_usd = 0.15/' .skills/pulsar/config.toml && commit -am budget && git push -q origin main
echo 0 > "$TMP/calls"; out="$($R run demo-nightly-dev 2>&1)"
ok "a run stops at its budget"      'echo "$out" | grep -q "^budget .*this run reached its budget" && echo "$out" | grep -q "^builder" && ! echo "$out" | grep -q "^reviewer"'
ok "the run is recorded as stopped for the budget" '$R list | grep -q "demo-nightly-dev .*last: budget"'
sed -i 's/^run_usd = .*/daily_usd = 0.05/' .skills/pulsar/config.toml && commit -am daily && git push -q origin main
out="$($R run demo-nightly-dev 2>&1)"
ok "the day's budget stops every new session" 'echo "$out" | grep -q "today.s budget is spent" && ! echo "$out" | grep -q "^planner"'
sed -i 's/^daily_usd = .*/# run_usd = 25/' .skills/pulsar/config.toml && commit -am nobudget && git push -q origin main
sed -i 's|^owner_branches = .*|owner_branches = ["agents/pulsar/main"]|' .skills/pulsar/config.toml && commit -am owner && git push -q origin main
ok "sync refuses a constellation that merges into an owner branch" '$R sync . 2>&1 | grep -q "its target .agents/pulsar/main. is an owner branch"'
ok "the collection branch follows the default branch" '[ "$(git ls-remote origin refs/heads/agents/pulsar/main | cut -f1)" = "$(git rev-parse HEAD)" ]'
# The agents merged work into the collection branch, and the owner changed the default branch.
git fetch -q origin && git checkout -q -b side origin/agents/pulsar/main && echo agent > agent.txt && git add agent.txt && commit -m "agent work" && git push -q origin side:agents/pulsar/main && git checkout -q main
echo owner > owner.txt && git add owner.txt && commit -m "owner work" && git push -q origin main
sed -i 's|^owner_branches = .*|owner_branches = []|' .skills/pulsar/config.toml && commit -am noowner0 && git push -q origin main && $R sync . >/dev/null 2>&1
git fetch -q origin
ok "both moved: the collection branch gets a merge of the default branch" 'git merge-base --is-ancestor origin/main origin/agents/pulsar/main && git cat-file -e origin/agents/pulsar/main:agent.txt && git cat-file -e origin/agents/pulsar/main:owner.txt'
git checkout -q side && echo theirs > owner.txt && git add owner.txt && git fetch -q origin && git reset -q --soft origin/agents/pulsar/main && echo theirs > owner.txt && commit -am "agent changes the same file" && git push -q origin side:agents/pulsar/main && git checkout -q main
echo mine > owner.txt && commit -am "owner changes it too" && git push -q origin main
ok "a conflict stops the sync and names the file" '$R sync . 2>&1 | grep -q "cannot take .main.: both changed owner.txt"'
git push -q origin +main:agents/pulsar/main  # a person settled it
$R sync . >/dev/null
# The preflight: a constellation does not start when its sessions could not work.
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-morning-report 2>&1)"
ok "a coding agent with no login starts nothing, and the login step is named" 'echo "$out" | grep -q "^not started: Claude Code: no login in $TMP/acc/home/.claude. Run in a terminal, and log in: "'
touch "$TMP/acc/home/.claude/.credentials.json"
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-morning-report 2>&1)"; code=$?
ok "a constellation that passes the preflight starts" 'echo "$out" | grep -q "^reporter" && [ "$code" -eq 0 ]'
mv "$PULSAR_CONFIG/demo.app.pem" "$TMP/away.pem"
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-morning-report 2>&1)"; code=$?
ok "without the agents' app a constellation does not start" 'echo "$out" | grep -q "^not started: the agents. GitHub App: it is not on this computer.*pulsar app" && [ "$code" -ne 0 ] && ! echo "$out" | grep -q "^reporter"'
ok "the refusal is in the run history" '$R logs demo-morning-report -n 1 | grep -q "preflight-failed"'
mv "$TMP/away.pem" "$PULSAR_CONFIG/demo.app.pem"; touch "$TMP/fake/no-install"
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-morning-report 2>&1)"; rm "$TMP/fake/no-install"
ok "an app that GitHub refuses stops the start" 'echo "$out" | grep -q "^not started: the agents. GitHub App: GitHub answered 404" && ! echo "$out" | grep -q "^reporter"'
# One agent that is started by itself passes the same checks, and before its setup command.
mv "$PULSAR_CONFIG/demo.app.pem" "$TMP/away.pem"; : > "$TMP/args"; before="$(ls "$PULSAR_HOME"/runs/demo-builder/*/setup-ran | wc -l)"
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-builder 2>&1)"; code=$?
ok "one agent alone does not start without the app" 'echo "$out" | grep -q "^not started: the agents. GitHub App" && [ "$code" -ne 0 ] && ! grep -q PROTOCOL "$TMP/args" && grep -q "did not start" "$PULSAR_HOME/page/demo/trouble.json"'
$R run demo-builder >/dev/null 2>&1
ok "and its setup command does not run before the app is known" '[ "$(ls "$PULSAR_HOME"/runs/demo-builder/*/setup-ran | wc -l)" -le "$before" ] && [ ! -e "$(ls -d "$PULSAR_HOME"/runs/demo-builder/* | tail -1)/setup-ran" ]'
mv "$TMP/away.pem" "$PULSAR_CONFIG/demo.app.pem"; cp "$TMP/fake/data.json" "$TMP/data.before"
moved() { sed "s|\"/repos/acme/demo/activity\": \[\]|\"/repos/acme/demo/activity\": [{\"id\": $1, \"activity_type\": \"push\", \"actor\": {\"login\": \"$2\", \"id\": 1}, \"after\": \"abc\"}]|" "$TMP/data.before" > "$TMP/fake/data.json"; }
moved 1 acme; HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-builder >/dev/null 2>&1
ok "one agent alone starts when all is well, and the page forgets the refusal" 'grep -q PROTOCOL "$TMP/args" && ! grep -q "did not start" "$PULSAR_HOME/page/demo/trouble.json"'
moved 2 "pulsar-acme-demo[bot]"; : > "$TMP/args"
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-builder 2>&1)"
ok "one agent alone does not start after the app changed the default branch, and pulsar pauses" 'echo "$out" | grep -q "the agents. app changed .main. itself" && ! grep -q PROTOCOL "$TMP/args" && $R run demo-builder | grep -q "demo-builder: paused"'
$R resume demo >/dev/null 2>&1; code=$?
ok "that pause ends in a terminal only" '[ "$code" -ne 0 ] && [ -f "$PULSAR_HOME/paused/demo" ]'
rm -f "$PULSAR_HOME/paused/demo"; cp "$TMP/data.before" "$TMP/fake/data.json"; rm -f "$PULSAR_HOME/watch/demo.json"
sed -i 's/^version = .*/version = "9.0.0"/' .skills/pulsar/config.toml && commit -am newer && git push -q origin main
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-morning-report 2>&1)"
ok "a runner older than the repository's files does not start" 'echo "$out" | grep -q "this project needs pulsar 9.0.0, and this computer has" && ! echo "$out" | grep -q "^reporter"'
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=off $R run demo-morning-report 2>&1)"
ok "nor does one session of a run that goes on already" '! grep -q PROTOCOL "$TMP/args" && $R logs demo-reporter -n 1 | grep -q "this project needs pulsar 9.0.0"'
git revert --no-edit HEAD >/dev/null && git push -q origin main
sed -i "/OOMPolicy/d" "$PULSAR_UNIT_DIR/pulsar-demo-builder.service"; $R sync >/dev/null 2>&1
ok "a sync writes a timer file of an older version again" 'grep -q OOMPolicy "$PULSAR_UNIT_DIR/pulsar-demo-builder.service"'
out="$(HOME="$TMP/acc/home" PULSAR_PREFLIGHT=on $R run demo-morning-report 2>&1)"
ok "it starts again when the two agree" 'echo "$out" | grep -q "^reporter"'
git checkout -q side && git fetch -q origin && git reset -q --hard origin/agents/pulsar/main && echo more > more.txt && git add more.txt && commit -m "more agent work" && git push -q origin side:agents/pulsar/main && git checkout -q main
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$*" >> "$STUB_OUT/gh.pulls"; case "$*" in *--input*) cat >> "$STUB_OUT/gh.pulls"; echo "{}";; *pulls?state=open*) echo "[]";; *" user"*) echo "{\\"id\\":1}";; *) echo "{\\"owner\\":{\\"login\\":\\"o\\"}}";; esac\n' > "$TMP/bin/gh"; chmod +x "$TMP/bin/gh"
$R run demo-morning-report >/dev/null 2>&1
ok "the runner opens the pull request that brings the agents' work to the default branch" 'grep -q "head=o:agents/pulsar/main&base=main" "$TMP/gh.pulls" && grep -q "\"head\": \"agents/pulsar/main\", \"base\": \"main\"" "$TMP/gh.pulls"'
rm -f "$TMP/bin/gh"
ok "state is not published by default" '$R publish demo | grep -q "state off"'
printf '#!/usr/bin/env bash\necho "[]"\n' > "$TMP/bin/gh"; chmod +x "$TMP/bin/gh"  # GitHub answers with empty lists
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$*" >> "$STUB_OUT/gh.calls"; case "$*" in *--input*) cat > "$STUB_OUT/gh.input";; *activity*) echo "[]"; exit;; esac; echo "{\\"title\\":\\"A change\\",\\"head\\":{\\"sha\\":\\"abc123\\",\\"ref\\":\\"mine\\"},\\"base\\":{\\"ref\\":\\"main\\"}}"\n' > "$TMP/bin/gh"
ok "approve posts the owner's approval on the head commit" '$R approve 7 | grep -q "approved by the owner" && grep -q "statuses/abc123" "$TMP/gh.calls" && grep -q "pulsar/review" "$TMP/gh.input" && grep -q "Approved by the owner" "$TMP/gh.input"'
ok "an agent session cannot approve" '! PULSAR_CAN=review $R approve 7 2>/dev/null'
printf '#!/usr/bin/env bash\necho "[]"\n' > "$TMP/bin/gh"
out="$($R doctor . --plugin "$ROOT/bin/pulsar" 2>&1)"; code=$?
ok "doctor passes what is in place" 'echo "$out" | grep -q "^pass  runner is the plugin.s" && echo "$out" | grep -q "^pass  timers in step"'
ok "doctor names the missing workflow for the owner's pull requests" 'echo "$out" | grep -q "^FAIL  the owner.s pull requests merge without the reviewer: .github/workflows/pulsar-owner.yml is not on the default branch"'
ok "doctor fails what is missing, with the fix" 'echo "$out" | grep -q "^FAIL  the milestone Issueless" && [ "$code" -ne 0 ]'
ok "doctor fails a missing app" 'PULSAR_CONFIG="$TMP/none" $R doctor . 2>&1 | grep -q "^FAIL  the app answers: it is not on this computer.*pulsar app"'
ok "doctor is silent about the old page of a config that does not name it" '! echo "$out" | grep -q "gone since 0.2"'
printf '\n[report]\nsheet = "https://x"\n[notify]\npush = true\n' >> .skills/pulsar/config.toml && commit -qam old && git push -q origin main
ok "doctor says in one line that the old page and the notices are gone" '[ "$($R doctor . 2>&1 | grep -c "^note  .*gone since 0.2")" = 1 ]'
git -c user.name=test -c user.email=test@example.com revert --no-edit HEAD >/dev/null && git push -q origin main
ok "doctor says what each constellation does" 'echo "$out" | grep -q "^note  constellation nightly-dev: on, " && echo "$out" | grep -q "^note  constellation bug-squad: off"'
sed -i 's|^allow_read = .*|allow_read = ["~/.local/share/uv"]|' .skills/pulsar/config.toml && commit -qam uv && git push -q origin main
ok "doctor fails a folder that holds a tool folder" '$R doctor . 2>&1 | grep -q "^FAIL  no session gets a place with tools, keys or start-up files: sandbox.allow_read: ~/.local/share/uv .*uv/python, and only that"'
git -c user.name=test -c user.email=test@example.com revert --no-edit HEAD >/dev/null && git push -q origin main
ok "doctor passes the folder of uv's Pythons" 'sed -i "s|^allow_read = .*|allow_read = [\"~/.local/share/uv/python\"]|" .skills/pulsar/config.toml && commit -qam uvpy && git push -q origin main && $R doctor . 2>&1 | grep -q "^pass  no session gets a place"'
git -c user.name=test -c user.email=test@example.com revert --no-edit HEAD >/dev/null && git push -q origin main
echo "# patched" >> "$PULSAR_HOME/bin/pulsar"
ok "doctor finds a runner that differs from the plugin" '$R doctor . --plugin "$ROOT/bin/pulsar" 2>&1 | grep -q "^FAIL  runner is the plugin.s: the installed copy differs"'
AGE="python3 $ROOT/hooks/runner_age.py"
ok "session start is silent when the runner is the plugin's version" '[ -z "$(CLAUDE_PROJECT_DIR=. $AGE)" ]'
sed -i --follow-symlinks 's/^VERSION = "[^"]*"/VERSION = "0.0.1"/' "$PULSAR_HOME/bin/pulsar" "$(dirname "$(readlink -f "$PULSAR_HOME/bin/pulsar")")/../pulsar_core/__init__.py"
ok "session start says when the timers run an older runner" 'CLAUDE_PROJECT_DIR=. $AGE | grep -q "systemMessage.*runner 0.0.1, and the plugin is" && [ -z "$(CLAUDE_PROJECT_DIR=. PULSAR_CAN=code $AGE)" ] && [ -z "$(CLAUDE_PROJECT_DIR=$TMP $AGE)" ]'
mkdir -p "$TMP/cc/plugins/cache/lucazzola/pulsar/new/bin"; cp "$ROOT/bin/pulsar" "$TMP/cc/plugins/cache/lucazzola/pulsar/new/bin/pulsar"; cp -r "$ROOT/pulsar_core" "$TMP/cc/plugins/cache/lucazzola/pulsar/new/"
out="$(CLAUDE_CONFIG_DIR="$TMP/cc" python3 "$PULSAR_HOME/bin/pulsar" install)"
ok "install from the installed copy takes the newest plugin copy" 'cmp -s "$ROOT/bin/pulsar" "$PULSAR_HOME/bin/pulsar" && echo "$out" | grep -q "version .*, from $TMP/cc/plugins/cache/lucazzola/pulsar/new/bin/pulsar"'
out="$(CLAUDE_CONFIG_DIR="$TMP/cc" python3 "$PULSAR_HOME/bin/pulsar" install)"
ok "install says that the runner is the newest" 'echo "$out" | grep -q "version .*, the newest in Claude Code.s plugin cache$" && ! echo "$out" | grep -qi "update"'
$R install >/dev/null
ok "waiting says when no pull request waits" '$R waiting | grep -q "no pull request waits"'
cp "$TMP/bin/claude" "$TMP/bin/claude.before"
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$@" > "$STUB_OUT/args"; ls -a > "$STUB_OUT/verify.files"; echo "$BASH_MAX_TIMEOUT_MS" > "$STUB_OUT/bashmax"\necho %s\n' \
  "'{\"result\":\"PULSAR-CHECK 1 0 75 fine\\nPULSAR-CHECK 2 3 5 boom\",\"is_error\":false}'" > "$TMP/bin/claude"
sed -i 's|^# test = .*|test = "true"\nlint = "false"|' .skills/pulsar/config.toml; echo draft > uncommitted.txt
git remote set-url origin "$TMP/demo.git"  # not on GitHub: verify leaves out the test of the login
ok "verify runs nothing with nobody there to accept other settings" '! $R verify . 2>&1 </dev/null | grep -q PULSAR-CHECK && $R verify . 2>&1 </dev/null | grep -q "say yes to them yourself" && [ ! -e "$TMP/verify.files" ]'
yes_to() { set -o pipefail; echo y | env -u CLAUDECODE -u CLAUDE_CODE_ENTRYPOINT NO_COLOR=1 script -qec "$*" /dev/null | tr -d '\r'; }  # a person at a terminal
out="$(yes_to $R verify . 2>&1)"; code=$?
ok "verify runs the checks in the sandbox of a run" 'grep -q "\"failIfUnavailable\": true" "$TMP/args" && grep -qx haiku "$TMP/args" && grep -q "1. true" "$TMP/args" && grep -q "2. false" "$TMP/args"'
ok "verify works on the checkout as it is, not yet committed" 'grep -qx uncommitted.txt "$TMP/verify.files"'
ok "verify gives one line per check with its time, and fails on one" 'echo "$out" | grep -q "^pass  true (1 min 15 s)$" && echo "$out" | grep -q "^FAIL  false (0 min 5 s): exit 3, boom" && [ "$code" -ne 0 ]'
ok "verify gives each check an hour" '[ "$(cat "$TMP/bashmax")" = 3600000 ] && grep -q "PULSAR-EXIT" "$TMP/args"'
sed -i 's/PULSAR-CHECK 2 3 5 boom/PULSAR-CHECK 2 0 50 ok/' "$TMP/bin/claude"
out="$(yes_to $R verify . 2>&1)"
ok "verify gives the total for check_minutes" 'echo "$out" | grep -q "the checks take 3 min in all: .\[ci\] check_minutes = 3. in .skills/pulsar/config.toml, where it is not set yet"'
git remote set-url origin https://github.com/acme/demo.git; git checkout -q .skills/pulsar/config.toml; rm uncommitted.txt; mv "$TMP/bin/claude.before" "$TMP/bin/claude"
rm -f "$PULSAR_HOME"/setup/*.accepted.json; sed -i 's/01:00:00/03:30:00/' "$TEAM/constellations/nightly-dev.toml"
$R run demo-nightly-dev >/dev/null 2>&1
ok "a run follows a change of the team by itself" 'grep -q "OnCalendar=\*-\*-\* 03:30:00" "$PULSAR_UNIT_DIR/pulsar-demo-nightly-dev.timer"'
ok "the session's tag is in its record" 'grep -q "\"session\": \"nightly-dev 20[0-9-]* [0-9:]*, run 1 of 1, round 1\"" "$(ls -d "$PULSAR_HOME"/runs/demo-reviewer/*/ | tail -1)meta.json"'
out="$(flock -n "$PULSAR_HOME/locks/demo-nightly-dev.lock" $R run demo-nightly-dev 2>&1)"; code=$?
ok "a pass is skipped while its constellation runs" 'echo "$out" | grep -q "skipped, this constellation is already running" && [ "$code" -eq 0 ] && ! echo "$out" | grep -q planner'
flock "$PULSAR_HOME/locks/demo-builder.lock" sleep 4 & held=$!; sleep 0.3
out="$(PULSAR_TURN_SECONDS=0.2 $R run demo-nightly-dev 2>&1)"; code=$?; wait $held
ok "an agent at work elsewhere is waited for" 'echo "$out" | grep -A1 "builder  *waits" | grep -q "builder  *success" && echo "$out" | grep -q "reviewer  *success" && [ "$code" -eq 0 ]'
flock "$PULSAR_HOME/locks/demo-builder.lock" sleep 60 & held=$!
PULSAR_TURN_SECONDS=0.2 $R run demo-nightly-dev > "$TMP/waits.out" 2>&1 & run=$!
for _ in $(seq 150); do grep -q '"waits": true' "$PULSAR_HOME/active/demo-nightly-dev.json" 2>/dev/null && break; sleep 0.2; done
$R stop nightly-dev >/dev/null; wait $run; pkill -P $held; wait $held
ok "a stop ends the wait for an agent" 'grep -q "builder  *waits" "$TMP/waits.out" && ! grep -q "reviewer" "$TMP/waits.out"'
sed -i 's/^verified = .*/verified = ""/' .skills/pulsar/config.toml && commit -am unverify && git push -q origin main
ok "sync refuses unverified sandbox" '! $R sync . >/dev/null 2>&1'
out="$($R run demo-builder 2>&1)"; code=$?
ok "nothing runs on files that fail the sync" 'echo "$out" | grep -q "sync failed, nothing ran: sandbox is not verified" && [ "$code" -ne 0 ]'

sed -i 's/^verified = .*/verified = "x"/' .skills/pulsar/config.toml && commit -am drop && git push -q origin main; rm "$TEAM/agents/reporter.md"
ok "sync refuses a constellation with a missing agent" '$R sync . 2>&1 | grep -q "no agent .reporter."'
rm "$TEAM/constellations/morning-report.toml"
ok "sync removes what was deleted"  '$R sync . 2>&1 | grep -q "^remove .*demo-morning-report .*Kept" && ls "$PULSAR_HOME"/routines/*morning-report.removed >/dev/null && [ ! -e "$PULSAR_UNIT_DIR/pulsar-demo-morning-report.timer" ]'

# The agents' GitHub App.
cd "$TMP" && git init -q tok && cd tok && git remote add origin https://github.com/acme/Demo-Repo.git
printf '#!/usr/bin/env bash\necho User\n' > "$TMP/bin/gh"; chmod +x "$TMP/bin/gh"
ok "without a terminal and an app, app says where to make it" '! DISPLAY= WAYLAND_DISPLAY= $R app >/dev/null 2>&1 < /dev/null && DISPLAY= WAYLAND_DISPLAY= $R app 2>&1 < /dev/null | grep -q "run .pulsar app. in your own terminal"'
ok "app --key refuses inside a Claude session" '! (echo Iv23test | CLAUDECODE=1 $R app --key "$TMP/app.pem" 2>&1) | grep -q saved && [ ! -e "$PULSAR_CONFIG/demo-repo.app.pem" ]'
ok "app --key refuses what is not a key" '! (echo Iv23test | env -u CLAUDECODE $R app --key "$TMP/fake/client" >/dev/null 2>&1) && [ ! -e "$PULSAR_CONFIG/demo-repo.app.pem" ]'
echo GH_TOKEN=x > "$PULSAR_CONFIG/demo-repo.env"
out="$(echo Iv23test | env -u CLAUDECODE $R app --key "$TMP/app.pem")"; code=$?
ok "app --key keeps the key private and tests it" '[ "$(stat -c %a "$PULSAR_CONFIG/demo-repo.app.pem")" = 600 ] && grep -qx "CLIENT_ID=Iv23test" "$PULSAR_CONFIG/demo-repo.app.env" && [ "$code" -eq 0 ] && echo "$out" | grep -q "^pass  the key signs" && echo "$out" | grep -q "^pass  installed on acme/Demo-Repo" && ! echo "$out" | grep -q FAIL'
ok "no session's token posts a commit status or writes code" 'echo "$out" | grep -q "^pass  a token for code sessions cannot post a commit status" && echo "$out" | grep -q "^pass  a token for review sessions cannot post a commit status" && echo "$out" | grep -q "^pass  the runner.s own token may write code"'
ok "each token is for this repository alone, with its role's permissions" 'grep "access_tokens" "$TMP/fake/log" | grep "\"repositories\": \[\"Demo-Repo\"\]" | grep -q "\"statuses\": \"read\"" && grep "access_tokens" "$TMP/fake/log" | grep -q "\"statuses\": \"write\"" && ! grep "access_tokens" "$TMP/fake/log" | grep -q "workflows\|administration"'
ok "app --key names the old token files to delete" 'echo "$out" | grep -q "personal tokens are no longer read.*demo-repo.env"'

# A run that acts as the app. git finds the repository through a GitHub address.
cd "$TMP" && git init -q --bare -b main demo-app.git && git clone -q demo-app.git appco 2>/dev/null && cd appco && git checkout -q -b main
printf '[url "%s"]\n\tinsteadOf = https://github.com/acme/demo-app.git\n' "$TMP/demo-app.git" > "$TMP/gitconfig"
git remote set-url origin https://github.com/acme/demo-app.git
mkdir -p .skills/pulsar .claude && cp -r "$ROOT/templates/pulsar/." .skills/pulsar/
sed -i 's/^verified = ""/verified = "2026-12-19"/; s/^timezone = ""/timezone = "Europe\/Rome"/' .skills/pulsar/config.toml
git add -A && commit -m init && git push -q origin main && $R sync . >/dev/null 2>&1
has_app demo-app
ok "sync gives no warning when the agents have their app" '[ -z "$($R sync . 2>&1 >/dev/null)" ]'
sed -i "s|\"url\": \"[^\"]*\"|\"url\": \"https://github.com/acme/demo-app.git\"|" "$PULSAR_HOME"/routines/demo-app-*.json  # git gives the rewritten address
echo "GH_TOKEN=personal" > "$PULSAR_CONFIG/demo-app.env"; chmod 600 "$PULSAR_CONFIG/demo-app.env"
cp "$TMP/bin/claude" "$TMP/bin/claude.before"
cat > "$TMP/bin/claude" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$@" > "$STUB_OUT/app.args"
{ echo "token=${GH_TOKEN:-unset}"; echo "dir=$GH_CONFIG_DIR"; echo "author=$GIT_AUTHOR_NAME <$GIT_AUTHOR_EMAIL>"
  echo "helpers=$(git config --get-all credential.helper | tr '\n' '|')"; echo "agent=${SSH_AUTH_SOCK:-unset}${GIT_ASKPASS:-}"; } > "$STUB_OUT/app.env"
cp "$GH_CONFIG_DIR/hosts.yml" "$STUB_OUT/app.hosts.1"; sleep "${STUB_SLEEP:-0}"; cp "$GH_CONFIG_DIR/hosts.yml" "$STUB_OUT/app.hosts.2"
echo '{"result":"did the thing","session_id":"abc","total_cost_usd":0.1,"is_error":false}'
EOF
chmod +x "$TMP/bin/claude"
mkdir -p "$PULSAR_HOME/runs/demo-app-builder/old/gh" && echo stale > "$PULSAR_HOME/runs/demo-app-builder/old/gh/hosts.yml"
out="$(STUB_SLEEP=2.5 PULSAR_RENEW_SECONDS=1 SSH_AUTH_SOCK=/tmp/agent.sock GIT_ASKPASS=/bin/askpass $R run demo-app-builder 2>&1)"
ok "a token left by a killed run of the routine is removed" '[ ! -e "$PULSAR_HOME/runs/demo-app-builder/old/gh" ]'
ok "a run as the app succeeds" 'echo "$out" | grep -q "demo-app-builder: success"'
ok "the session gets the app's token in a gh configuration, never the personal one" 'grep -qx "token=unset" "$TMP/app.env" && grep -q "oauth_token: ghs-read-" "$TMP/app.hosts.1" && grep -q "user: pulsar-acme-demo\[bot\]" "$TMP/app.hosts.1" && grep -q "^dir=.*/demo-app-builder/[0-9x-]*/gh$" "$TMP/app.env"'
ok "commits carry the agent's name, the session and the bot's address" 'grep -qx "author=pulsar-builder (by hand 20[0-9-]* [0-9:]*) <4242+pulsar-acme-demo\[bot\]@users.noreply.github.com>" "$TMP/app.env"'
ok "git asks gh, and none of the person's helpers" 'grep -qx "helpers=|!gh auth git-credential|" "$TMP/app.env"'
ok "the session is told who it is on GitHub" 'grep -q "Your GitHub identity is .pulsar-acme-demo\[bot\]." "$TMP/app.args"'
ok "the key, the runner's state and the owner's logins are hidden from the sandbox" 'grep -q "\"denyRead\": \[\"~\", \"$PULSAR_CONFIG\", \"$PULSAR_HOME\", \"~/.config/gh\", \"~/.git-credentials\", \"~/.config/git/credentials\", \"~/.ssh\"" "$TMP/app.args" && grep -q "\"allowRead\": \[\"~/.gitconfig\", \"$PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/work\", \"$PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/gh\", \"$PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/session.json\", \"$PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/answers\", \"$PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/texts\", \"$PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/cache\", \"$ROOT/bin\", \"$ROOT/pulsar_core\", \"/[^\"]*/s-[^\"]*\"\]" "$TMP/app.args"'
ok "the session guard is a hook of the session, and knows who is trusted" 'grep -q "session-guard $PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/work" "$TMP/app.args" && grep -q "\"app\": \"pulsar-acme-demo\[bot\]\"" "$PULSAR_HOME"/runs/demo-app-builder/*/session.json'
ok "the file tools cannot read them either" 'grep -q "\"Read(/$PULSAR_CONFIG/\*\*)\"" "$TMP/app.args" && ! grep -q "Read(/$PULSAR_HOME/runs" "$TMP/app.args" && grep -q "\"Read(~/.ssh/\*\*)\"" "$TMP/app.args" && ! grep -q "\"Read(/$PULSAR_HOME/\*\*)\"" "$TMP/app.args"'
ok "no login is inside a working copy, where a search or a commit could take it" '[ -z "$(find "$PULSAR_HOME"/runs/*/*/work -name hosts.yml 2>/dev/null)" ]'
gwork="$PULSAR_HOME/runs/demo-app-builder/now/work"; mkdir -p "$gwork/.pulsar-run" "$gwork/../gh"; echo '{"hidden": ["~/.ssh"], "opened": []}' > "$gwork/../reads.json"; ln -s ../gh "$gwork/link"
guard() { echo "{\"tool_name\":\"$1\",\"cwd\":\"$gwork\",\"tool_input\":$2}" | $R login-guard "$gwork" 2>/dev/null; echo $?; }
ok "the login guard is a hook of the session" 'grep -q "login-guard $PULSAR_HOME/runs/demo-app-builder/[0-9x-]*/work" "$TMP/app.args"'
ok "the login guard refuses the login to the file tools, through a link and in another session too" '[ "$(guard Read "{\"file_path\":\"$gwork/../gh/hosts.yml\"}")$(guard Read "{\"file_path\":\"link/hosts.yml\"}")$(guard Edit "{\"file_path\":\"$PULSAR_HOME/runs/other/now/gh/hosts.yml\"}")$(guard Grep "{\"pattern\":\"token\",\"path\":\"$PULSAR_HOME/runs\"}")$(guard Grep "{\"pattern\":\"token\",\"path\":\"/\"}")$(guard Glob "{\"pattern\":\"../gh/*\"}")" = 222222 ]'
ok "the login guard refuses a command that names the login" '[ "$(guard Bash "{\"command\":\"cat ../gh/hosts.yml\"}")$(guard Bash "{\"command\":\"cp -r ../gh .\"}")$(guard Bash "{\"command\":\"ls $PULSAR_HOME/runs/demo-app-builder/now/gh\"}")" = 222 ]'
ok "the login guard lets the session's own work pass" '[ "$(guard Read "{\"file_path\":\"README.md\"}")$(guard Write "{\"file_path\":\"$gwork/.pulsar-run/report.md\"}")$(guard Read "{\"file_path\":\"/usr/include/stdio.h\"}")$(guard Grep "{\"pattern\":\"x\"}")$(guard Bash "{\"command\":\"gh pr list; git push\"}")" = 00000 ]'
ok "a login guard that cannot read its input refuses the call" '[ "$(echo broken | $R login-guard "$gwork" >/dev/null 2>&1; echo $?)" = 2 ]'
rm -rf "$PULSAR_HOME/runs/demo-app-builder/now"
ok "the owner's SSH agent and password prompts are gone" 'grep -qx "agent=unset" "$TMP/app.env"'
ok "the token is renewed while the session runs" '! cmp -s "$TMP/app.hosts.1" "$TMP/app.hosts.2"'
ok "the token is gone when the session ends" '[ ! -e "$(sed -n "s/^dir=//p" "$TMP/app.env")" ]'
printf '[url "git@github.com:acme/"]\n\tpushInsteadOf = https://github.com/acme/\n' >> "$TMP/gitconfig"
out="$($R run demo-app-builder 2>&1)"
ok "a run whose push would leave over SSH, with the owner's key, does not start" 'echo "$out" | grep -q "preflight-failed" && grep -q "sends pushes to acme/demo-app to git@github.com:acme/demo-app.git" "$PULSAR_HOME"/runs/demo-app-builder/*/meta.json && ! ls "$PULSAR_HOME"/runs/demo-app-builder/*/gh/hosts.yml >/dev/null 2>&1'
printf '[url "%s"]\n\tinsteadOf = https://github.com/acme/demo-app.git\n' "$TMP/demo-app.git" > "$TMP/gitconfig"
sed -i 's/^bash_sandbox = true/bash_sandbox = false/' .skills/pulsar/config.toml && commit -qam nosandbox && git push -q origin main
out="$($R run demo-app-builder 2>&1)"
ok "the app does not run without the Bash sandbox" 'echo "$out" | grep -q "preflight-failed" && grep -q "needs the Bash sandbox" "$PULSAR_HOME"/runs/demo-app-builder/*/meta.json'
sed -i 's/^bash_sandbox = false/bash_sandbox = true/' .skills/pulsar/config.toml && commit -qam sandbox && git push -q origin main
touch "$TMP/fake/no-install"
out="$($R run demo-app-builder 2>&1)"; code=$?
ok "a run that cannot act as the app does not start" 'echo "$out" | grep -q "preflight-failed" && grep -q "GitHub answered 404" "$PULSAR_HOME"/runs/demo-app-builder/*/meta.json && [ "$code" -ne 0 ]'
out="$($R app demo-app 2>&1)"
ok "an app not installed on the repo says which step is missing" 'echo "$out" | grep -q "FAIL  installed on acme/demo-app: not yet. On the app.s page on GitHub press \"Install App\""'
rm "$TMP/fake/no-install"; mv "$TMP/bin/claude.before" "$TMP/bin/claude"; unset GIT_CONFIG_GLOBAL

# The owner's workflow: a status for the owner's own pull requests alone, and with any doubt none.
sed -n '/run: |/,$p' "$ROOT/templates/github/workflows/pulsar-owner.yml" | tail -n +2 | sed 's/^          //' > "$TMP/owner.sh"
cat > "$TMP/bin/gh" <<'EOF'
#!/usr/bin/env bash
case "$*" in *contents*) cat "$TMP/owner.toml";; *activity*) echo "[{\"after\": \"x\", \"activity_type\": \"branch_creation\", \"actor\": ${PUSHED:-{\"login\": \"$SENDER\", \"id\": $SENDER_ID\}}}]";; *statuses*) echo posted >> "$TMP/owner.out";; *commits*page=1) if test -e "$TMP/owner.down"; then exit 1; fi; cat "$TMP/owner.commits";; *commits*) echo '[]';; esac
EOF
one() { printf '{"sha": "%s", "author": %s, "committer": %s}' "$1" "$2" "${3:-$2}"; }  # a commit as GitHub lists it
OWN='{"login": "owner", "id": 7}' BOB='{"login": "bob", "id": 8}' WEB='{"login": "web-flow", "id": 9}' BOT='{"login": "pulsar-acme-demo[bot]", "id": 10}'
echo "[$(one x "$OWN")]" > "$TMP/owner.commits"
printf '[identity]\ngithub_app = "pulsar-acme-demo"\n[review]\nscope = "agents"\n' > "$TMP/owner.toml"
posts() { : > "$TMP/owner.out"; env OWNER_TYPE="${KIND:-User}" OWNER_ID=7 AUTHOR="$1" AUTHOR_ID="$2" SENDER="$3" SENDER_ID="$4" REPO=a/b SHA=x HEAD=mine NUMBER=5 BASE=main INTO="${INTO:-main}" TMP="$TMP" PUSHED="${PUSHED:-}" bash "$TMP/owner.sh" >/dev/null 2>&1; [ -s "$TMP/owner.out" ]; }
ok "the owner's pull request gets the status" 'posts owner 7 owner 7'
ok "nor does one with a push of somebody else in GitHub's record, whatever its commits say" '! PUSHED="{\"login\": \"bob\", \"id\": 8}" posts owner 7 owner 7'
ok "nor one into another branch than the default one" '! INTO=release posts owner 7 owner 7'
ok "one of another person who can push gets none" '! posts bob 8 bob 8'
ok "nor one of the owner that another person changed" '! posts owner 7 bob 8'
ok "nor one of an account that only has the owner's old name" '! posts owner 70 owner 70'
ok "the agents' app gets none, by author or by sender" '! posts "pulsar-acme-demo[bot]" 10 "pulsar-acme-demo[bot]" 10 && ! posts owner 7 "pulsar-acme-demo[bot]" 10'
ok "another bot gets none either" '! posts "dependabot[bot]" 11 "dependabot[bot]" 11'
for by in "$BOT" "$BOB" null; do
  echo "[$(one w "$by"), $(one x "$OWN")]" > "$TMP/owner.commits"
  ok "a later push of the owner does not pass a commit of $by" '! posts owner 7 owner 7'
done
echo "[$(one x "$OWN" "$BOB")]" > "$TMP/owner.commits"
ok "nor a commit that names the owner and that another person made" '! posts owner 7 owner 7'
echo "[$(one x "$OWN" "$WEB")]" > "$TMP/owner.commits"
ok "a commit that the owner made on GitHub's page passes" 'posts owner 7 owner 7'
echo "[$(one y "$OWN")]" > "$TMP/owner.commits"
ok "with another last commit than the one that gets the status, no status" '! posts owner 7 owner 7'
echo "[$(one x "$OWN")]" > "$TMP/owner.commits"; touch "$TMP/owner.down"
ok "without the list of commits, no status" '! posts owner 7 owner 7'
rm "$TMP/owner.down"; sed -i 's/"agents"/"all"/' "$TMP/owner.toml"
ok "with the reviewer for every pull request, no status" '! posts owner 7 owner 7'
echo "[$(one x "$BOB")]" > "$TMP/owner.commits"; printf '[trust]\npeople = ["bob"]\n' > "$TMP/owner.toml"
ok "in an organization nobody passes by default" '! KIND=Organization posts bob 8 bob 8'
printf '[trust]\ncontrol = ["eve", "Bob:8"]\n' > "$TMP/owner.toml"
ok "in an organization the people of control pass, by their id" 'KIND=Organization posts bob 8 bob 8 && ! KIND=Organization posts bob 80 bob 80'
echo "[$(one x "$OWN")]" > "$TMP/owner.commits"; echo "not toml" > "$TMP/owner.toml"
ok "with a config that cannot be read, no status" '! posts owner 7 owner 7'
for text in "[review]\nscope = 'all'" "[review]\nscope=\"some\"" "[review" "[trust]\ncontrol = 3\n[review]\nscope = 3"; do printf "$text\n" > "$TMP/owner.toml"
  ok "no status with the config: $text" '! posts owner 7 owner 7'; done
ok "the job runs for no fork and no branch of the agents" 'grep -q "^    if: .*!startsWith(github.head_ref, .agents/pulsar/.) && !startsWith(github.head_ref, .claude/.) && github.event.pull_request.head.repo.full_name == github.repository }}$" "$ROOT/templates/github/workflows/pulsar-owner.yml"'
exit $fail
