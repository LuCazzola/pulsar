<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="110"></p>

<h1 align="center">Your repo moves while you sleep.</h1>

<p align="center">
You write the milestones. Scheduled Claude Code agents plan, build, review and merge,<br>
on your own machine and your own plan.
</p>

<p align="center">
<a href="https://lucazzola.github.io/pulsar/"><b>See the site</b></a> ·
<a href="#start-tonight">Install</a> ·
<a href="docs/design.md">Design</a> ·
<a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
<a href="https://lucazzola.github.io/pulsar/"><img src="assets/site-hero.png" alt="One night of the nightly-dev constellation: the planner queues tasks, the builder opens a pull request, the reviewer sends it back once, then merges it." width="860"></a>
</p>

> **pulsar**, *noun*: a star that turns without stopping and sends out a beam at intervals so
> regular that it can serve as a clock.

## Start tonight

```text
/plugin marketplace add LuCazzola/pulsar
/plugin install pulsar@pulsar
```

Then, in the repo the agents will work on:

```text
/pulsar:init
```

It interviews you, installs the files, verifies the sandbox and builds the page for your phone.

## Agents that work together are a constellation

A constellation is a team of agents with an order, a schedule and a branch to merge into. It is
one small file in your repo:

```toml
# .skills/pulsar/constellations/nightly-dev.toml
agents     = ["planner", "builder", "reviewer"]
loop       = ["builder", "reviewer"]
max_rounds = 3
schedule   = "*-*-* 01:00:00"
```

Five come installed. Change them, or write your own.

| Constellation | Agents | Starts |
|---|---|---|
| `nightly-dev` | planner, then builder and reviewer in a loop | 01:00, every day |
| `morning-report` | reporter | 07:00, every day |
| `midday-triage` | planner | 13:00, Monday to Friday |
| `weekly-upkeep` | gardener, reviewer | Sunday, 05:00 |
| `hotfix` | builder and reviewer in a loop | When you start it |

Every agent is a file too: its model, its effort, its limits and its instructions. A **method**
says how it works a task:

- `lion`: one session does the whole task.
- `elephant-goldfish`: one session keeps the plan and writes a brief. Fresh sessions each do one
  job from the brief, and know nothing else.

## Need a sprint? No problem

```text
/pulsar:restless nightly-dev for 8 hours, on the importer milestone
```

A restless run starts the constellation again the moment it ends, until the time is up or nothing
is left to do.

- **Out of usage on your plan?** The run waits for the limit to reset, then goes on.
- **Out of the budget you set?** No new session starts, and the page says how much the run spent.

```toml
# .skills/pulsar/config.toml
[budget]
daily_usd = 60
run_usd   = 25
```

## All of it runs on your machine

No server of ours, no daemon, no new account.

| On your machine | The only things outside |
|---|---|
| systemd timers, the runner (one Python file), a fresh clone for each run, the sandbox, the guard hook, your tokens, the run history | **Claude**: the model calls of each agent, on your plan. **GitHub**: your issues and pull requests. **The page**: a read-only view in the Claude app |

Rules, agents and constellations are files committed in your repo. Read them, change them, review
them like code.

## Wake up to one page

<p align="center">
<img src="assets/page-today.png" alt="What waits for you, then the morning report" width="270">
<img src="assets/page-runs.png" alt="One entry for each run, with a line for each agent" width="270">
<img src="assets/page-work.png" alt="Milestones, tasks by state and pull requests" width="270">
</p>

The page `<repo>:Pulsar` lives in the Claude app on your phone and stays current by itself. A
question or a pull request that needs you is at the top, with a link.

## Safe to leave alone

Each agent has one job. A hook blocks the rest: it is enforced, not asked in a prompt.

| Role | May | Cannot |
|---|---|---|
| planner | write issues and labels | push code or merge |
| builder | push a branch, open a pull request | merge, or touch `main` |
| reviewer | run the checks again, then merge | review a change it wrote |

- The sandbox is verified before the first timer.
- `main` takes changes only through a pull request, yours included.
- When only you can decide, the agent asks on the issue and takes other work.
- A change that claims an effect shows it before and after.

## The skills

| Skill | When | Does |
|---|---|---|
| `pulsar:init` | Once, and again after a plugin update | Sets everything up. On an installed repo it shows what changed and applies only what you accept |
| `pulsar:milestone` | You want something built | Asks until nothing is left open, then writes the milestone |
| `pulsar:restless` | You want it done now | Runs one constellation without pause for some hours |
| `pulsar:constellation` | You change the team | Adds, edits or removes a constellation or an agent |
| `pulsar:status` | You ask | Says what changed and what is blocked |
| `pulsar:pause` | You want silence | Stops every agent of the repo, or starts them again |
| `pulsar:sync` | By Claude, after a change merges | Makes the timers on your machine match the repo |

On the machine, `pulsar doctor` checks an install item by item, and `pulsar tokens` prints the
token file each role reads.

## The set

Pulsar is one of three plugins. Each works alone, and they use each other when a repo has them.

- [parallax](https://github.com/LuCazzola/parallax): docs that follow the code. Agents start from
  them and keep them current.
- [meridian](https://github.com/LuCazzola/meridian): development rules and tickets. Agents obey
  its rules and use its work states.

## Status

Version 0.1.0. One repo has run it with real timers and a real planner, builder and reviewer
loop; 0.1.0 carries what that run found, and has not yet run a night itself. Expect faults.

## Requirements

- Claude Code, on a personal plan
- Linux with systemd
- Python 3.11+, `git`, `gh`, `bubblewrap` and `socat`

## Development

```bash
bash tests/test_guard.sh
bash tests/test_runner.sh
python3 tests/test_state.py
python3 tests/test_compare.py
claude plugin validate .
```

The site is on the branch `gh-pages`, which holds nothing else: GitHub Pages serves it from the
root of that branch. `main` holds no site file. The screenshots in `assets/` are the phone page
(`templates/artifact/index.html`) rendered with sample data; render them again when the page
changes, and copy them to `gh-pages` too.

## License

MIT
