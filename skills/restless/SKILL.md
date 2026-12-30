---
name: restless
description: Run this repository's pulsar agents without pause for a set number of hours, optionally toward a goal or with preferred milestones.
argument-hint: '<constellation> <hours> ["what you want from this run"]'
disable-model-invocation: true
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

One constellation runs pass after pass, with no idle time, until the hours are over.

Arguments: $ARGUMENTS. First the constellation, then the hours (72 is fine), then what the user wants from this run, with or without quotes. Example: `/pulsar:restless dev-squad 8 "prefer the login milestone, then the faster start"`. In a command you show, always write the quotes.

- With no constellation named, list those of `pulsar status` with their descriptions, and ask which.
- Match each milestone the user names to an open one (`gh api "repos/{owner}/{repo}/milestones?state=open" --jq '.[].title'`). Pass its exact title with `--prefer`, once for each. Say that it is a preference: the agents take other work when those have nothing ready.
- A goal in free words goes in `--goal`.
- When the user wants the squad to wait for their answers or for new work until the time is over, add `--stay`. With `--task`, the run ends with the task all the same.
- When the user names one task alone, pass the number of its issue with `--task`, and no `--goal` or `--prefer`. The run takes no other task and ends with it.
- When the user names one goal alone, pass its milestone with `--only-goal`, and no `--task` or `--prefer`. The run takes no task of another goal.
- When the user wants agents of their choice for one task, such as a scientist and a builder, give no constellation: `pulsar restless --team <agent>,<agent> --task <number> --hours <hours>`. Only agents of `pulsar list` join, in the named order. Say that the team is gone after the run, and that without a reviewer its pull request waits for another squad's reviewer.

1. `pulsar list` must show the constellation. Otherwise run `pulsar sync .`. If it still is not there, its file is not on the default branch yet.
2. Tell the user that the run uses the plan of their own sessions, so those may meet the limit. When the limit is spent, the run tries again after 5, 10, then every 15 minutes, and goes on where it stopped.
3. Start it detached, from the repository's folder, so it outlives this session:

   ```bash
   systemd-run --user --unit "pulsar-restless-<repo>-<constellation>" --working-directory="$PWD" --setenv=PATH="$PATH" \
     ~/.local/share/pulsar/bin/pulsar restless <constellation> --hours <hours> [--stay] [--goal "<goal>"] [--prefer "<milestone title>" ...] [--task <number> | --only-goal "<milestone title>"]
   ```

4. A constellation that runs already refuses a second start. When the user wants one more beside it, add `--another`, and give the unit a name of its own, such as `pulsar-restless-<repo>-<constellation>-2`. The copy tells its name, such as `dev-squad-b`, which `pulsar stop` takes.
5. Say what ends it: the deadline, a pass in which every agent finds nothing to do (not with `--stay`), `pulsar stop <constellation>` (after the present session; `--round` after the present round; `--undo` takes it back), `/pulsar:pause`, or a reboot. The timer's own passes of this constellation are skipped meanwhile, and the schedule goes on afterwards. To follow it: `journalctl --user -u pulsar-restless-<repo>-<constellation> -f`, or the control page.
