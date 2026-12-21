---
name: restless
description: Run this repository's pulsar agents without pause for a set number of hours, optionally toward a goal or with preferred milestones.
argument-hint: '<constellation> <hours> ["what you want from this run"]'
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Start a restless run: one constellation runs pass after pass, with no idle time, until the hours are over. It spends the subscription's usage on this repository now, instead of a little each night.

Arguments: $ARGUMENTS. The first is the constellation, the second the number of hours (72 is fine), the rest, in double quotes, is what the user wants from this run: a goal, or the milestones they prefer. Example: `/pulsar:restless nightly-dev 8 "prefer the login milestone, then the faster start"`. Take the text without quotes too. When you show the user a command to type, always show it with the quotes. The repository is the current one. When the user names milestones they want to move first, match each to an open milestone (`gh api "repos/{owner}/{repo}/milestones?state=open" --jq '.[].title'`) and pass its exact title with `--prefer "<title>"`, once for each. Say that it is a preference: the agents take those first, and other work when those are done or have nothing ready. A goal in free words still goes in `--goal`. With no constellation named, list the ones in `.skills/pulsar/constellations/` with their descriptions and ask which.

1. `pulsar list` must show the constellation; otherwise run `pulsar sync .`; if it still is not there, its file is not on the default branch yet.
2. Tell the user two things. The run draws on the same subscription usage as their own sessions, so their own work may meet the limit. When the limit is spent the run retries after 5, 10, then every 15 minutes, and the cut session continues where it stopped.
3. Start it detached, from the repository's folder, so it outlives this session:

   ```bash
   systemd-run --user --unit "pulsar-restless-<repo>-<constellation>" --working-directory="$PWD" --setenv=PATH="$PATH" --setenv=CLAUDE_CONFIG_DIR="${CLAUDE_CONFIG_DIR:-$HOME/.claude}" \
     ~/.local/share/pulsar/bin/pulsar restless <constellation> --hours <hours> [--goal "<goal>"] [--prefer "<milestone title>" ...]
   ```

4. Say that the timer of this constellation still fires during the run and its pass is skipped, and that the schedule goes on as before afterwards. Report what ends it: the deadline, `/pulsar:pause`, a pass in which every agent reports nothing to do (the milestones are done or wait for the human), or `systemctl --user stop pulsar-restless-<repo>-<constellation>`. It does not survive a reboot. Follow it with `journalctl --user -u pulsar-restless-<repo>-<constellation> -f` or the page `<repo>:Pulsar`.
