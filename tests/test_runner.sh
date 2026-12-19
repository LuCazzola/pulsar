#!/usr/bin/env bash
# Tests bin/pulsar with a stub `claude`, a throwaway repository and no systemctl calls.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
export PULSAR_HOME="$TMP/state" PULSAR_UNIT_DIR="$TMP/units" PULSAR_NO_SYSTEMCTL=1
R="python3 $ROOT/bin/pulsar"
fail=0
ok() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
commit() { git -c user.name=test -c user.email=test@example.com commit -q "$@"; }

# Stub claude: records its arguments and working directory, prints a JSON result.
mkdir -p "$TMP/bin"
cat > "$TMP/bin/claude" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$@" > "$STUB_OUT/args"; pwd > "$STUB_OUT/cwd"
echo "${ANTHROPIC_API_KEY:-unset}" > "$STUB_OUT/key"; echo "${PULSAR_CAN:-unset}" > "$STUB_OUT/can"
n=$(( $(cat "$STUB_OUT/calls" 2>/dev/null || echo 0) + 1 )); echo $n > "$STUB_OUT/calls"
if [ $n -ge 5 ]; then msg="nothing to do"; else msg="did the thing"; fi
echo "{\"result\":\"$msg\",\"session_id\":\"abc-123\",\"total_cost_usd\":0.1,\"is_error\":false}"
EOF
chmod +x "$TMP/bin/claude"
export PATH="$TMP/bin:$PATH" STUB_OUT="$TMP" ANTHROPIC_API_KEY=should-be-removed

# A repository with pulsar installed and one scheduled agent.
cd "$TMP" && git init -q --bare -b main demo.git && git clone -q demo.git checkout 2>/dev/null && cd checkout || exit 1
git checkout -q -b main
mkdir -p .pulsar && cp -r "$ROOT/templates/pulsar/." .pulsar/
sed -i 's/^verified = ""/verified = "2026-12-19"/; s/^timezone = ""/timezone = "Europe\/Rome"/' .pulsar/config.toml
git add -A && commit -m init && git push -q origin main

$R install >/dev/null
ok "install copies the runner"      '[ -x "$PULSAR_HOME/bin/pulsar" ]'
out="$($R sync . 2>&1)"
ok "sync creates the builder"       'echo "$out" | grep -q "create .*demo-builder"'
ok "timer has schedule and zone"    'grep -q "OnCalendar=\*-\*-\* 03:00:00 Europe/Rome" "$PULSAR_UNIT_DIR/pulsar-demo-builder.timer"'
ok "timer catches up missed runs"   'grep -q "Persistent=true" "$PULSAR_UNIT_DIR/pulsar-demo-builder.timer"'
ok "service runs the installed copy" 'grep -q "ExecStart=$PULSAR_HOME/bin/pulsar run demo-builder" "$PULSAR_UNIT_DIR/pulsar-demo-builder.service"'
ok "second sync is unchanged"       '$R sync . 2>&1 | grep -q "unchanged .*demo-builder"'

out="$($R run demo-builder 2>&1)"
ok "run succeeds"                   'echo "$out" | grep -q "demo-builder: success"'
ok "prompt names the agent"         'grep -q "Follow .pulsar/PROTOCOL.md as agent builder." "$TMP/args"'
ok "runs in auto mode"              'grep -qx "auto" "$TMP/args"'
ok "bash sandbox is on"             'grep -q "\"failIfUnavailable\": true" "$TMP/args"'
ok "runs in a fresh clone"          'grep -q "/runs/demo-builder/.*/work$" "$TMP/cwd" && [ -f "$(cat "$TMP/cwd")/.pulsar/PROTOCOL.md" ]'
ok "API key is removed"             'grep -qx unset "$TMP/key"'
ok "logs show the session id"       '$R logs demo-builder | grep -q "success .*session abc-123"'
ok "list shows the last result"     '$R list | grep -q "demo-builder.*last: success"'

ok "role reaches the guard"         'grep -qx "code" "$TMP/can"'
ok "sync registers all four agents" '[ "$($R list | wc -l)" -eq 4 ]'
ok "reviewer has the review role"   'grep -q "\"can\": \"review\"" "$PULSAR_HOME/routines/demo-reviewer.json"'

$R pause demo >/dev/null; : > "$TMP/args"
ok "paused repo skips the session"  '$R run demo-builder 2>&1 | grep -q "paused" && [ ! -s "$TMP/args" ]'
ok "paused sprint stops at once"    '$R sprint demo --hours 1 2>&1 | grep -q "repository is paused"'
$R resume demo >/dev/null
out="$($R sprint demo --hours 1 --goal "ship login" 2>&1)"
ok "sprint runs planner first"      'echo "$out" | head -1 | grep -q "cycle 1 planner"'
ok "sprint passes the goal"         'grep -q "Sprint goal: ship login" "$TMP/args"'
ok "sprint loops while work is done" 'echo "$out" | grep -q "cycle 2 reviewer"'
ok "sprint stops when all are idle" 'echo "$out" | tail -1 | grep -q "every agent is idle" && ! echo "$out" | grep -q "cycle 3"'

sed -i 's/^verified = .*/verified = ""/' .pulsar/config.toml && commit -am unverify && git push -q origin main
ok "sync refuses unverified sandbox" '! $R sync . >/dev/null 2>&1'

sed -i 's/^verified = .*/verified = "x"/' .pulsar/config.toml && git rm -q .pulsar/agents/builder.md && commit -am drop && git push -q origin main
ok "sync removes a deleted agent"   '$R sync . 2>&1 | grep -q "remove .*demo-builder" && [ ! -e "$PULSAR_UNIT_DIR/pulsar-demo-builder.timer" ]'
exit $fail
