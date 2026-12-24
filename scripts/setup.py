"""pulsar setup: the part of the setup that must not go wrong, as a program.

`pulsar_core/installing.py` loads this file for `pulsar setup`. It stays in the plugin, beside the templates it
installs: a scheduled run never needs it.

  pulsar setup                         in a terminal: show the plan, ask for one yes, do it to the end
  pulsar setup plan [--answers FILE]   check the answers, print the exact changes and the plan's number
  pulsar setup apply --plan N          do that plan, after the person's yes
  pulsar setup apply                   go on where it stopped; no new yes
  pulsar setup status                  measure every gate; changes nothing in the repository or on GitHub
  pulsar setup clean                   open a pull request that takes files of an older pulsar out of the repository

A gate is one thing that must be true. Its check measures the real state each time, so a gate
passes because it is so, never because somebody said it. `apply` goes through the gates in
order, does what is missing, and leaves what depends on a gate that does not pass. The answers
file holds only what differs from the plan of `pulsar setup plan`.
"""
import argparse
import fcntl
import json
import os
import shlex
import subprocess
import sys
from pathlib import Path

from pulsar_core import common, connectors, crossing, github_app, installing, terminal
from pulsar_core.bridge import page

PLUGIN = Path(__file__).resolve().parents[1]
sys.path.insert(sys.path.index(str(PLUGIN)) + 1, str(PLUGIN / "scripts"))  # before all that is not pulsar's: no other module takes these names
from setup_parts import cleanup, computer, last_gates, on_github, plan, protection, repo_files  # noqa: E402
from setup_parts.project import Setup  # noqa: E402
from setup_parts.steps import Stop, my_login, offer, run, the_agent  # noqa: E402

# name, check, what makes it so, the gates it needs ("*": all before it)
GATES = (
    ("tools", computer.gate_tools, None, ()),
    ("github", computer.gate_github, None, ()),
    ("sandbox", computer.gate_sandbox, None, ("tools",)),
    ("runner", computer.gate_runner, computer.do_runner, ()),
    ("account", computer.gate_account, computer.do_account, ("tools",)),
    ("linger", computer.gate_linger, lambda _s: connectors.timer().let_outlive_login(), ()),
    ("branch", repo_files.gate_branch, repo_files.do_branch, ("github",)),
    ("files", repo_files.gate_files, repo_files.do_files, ("branch",)),
    ("labels", on_github.gate_labels, on_github.do_labels, ("github",)),
    ("identity", on_github.gate_identity, on_github.do_identity, ("files",)),
    ("verify", last_gates.gate_verify, last_gates.do_verify, "*"),
    ("pull request", on_github.gate_pr, on_github.do_pr, "*"),
    ("merge", on_github.gate_merged, on_github.do_merged, "*"),
    ("collection", on_github.gate_collection, on_github.do_collection, "*"),
    ("protection", protection.gate_protect, protection.do_protect, "*"),
    ("own pull requests", protection.gate_events, protection.do_events, "*"),
    ("workflows", last_gates.gate_workflows, None, "*"),
    ("settings", last_gates.gate_settings, last_gates.do_settings, "*"),
    ("timers", last_gates.gate_timers, last_gates.do_timers, "*"),
    ("health", last_gates.gate_health, None, "*"),
)


def measure(step, s):
    """(state, detail, the Stop) of a check or an action: pass, you, or FAIL."""
    try:
        return "pass", step(s) or "", None
    except Stop as stop:
        return stop.who, str(stop), stop
    except (RuntimeError, OSError, KeyError, ValueError, github_app.AppError) as error:
        return "FAIL", common.first_line(error)[:300], None
    except SystemExit as stop:  # a helper of the runner that stops the program
        return "FAIL", str(stop.code).removeprefix("pulsar: "), None


def settle(s, check, do, change):
    """Check. With `change`, offer the person's command, or do what is missing, each once, and check again."""
    offered = []
    while True:
        state, detail, stop = measure(check, s)
        if stop and change:
            if stop.command not in offered and offer(stop):
                offered.append(stop.command)
                continue
            if do:
                action, do = do, None
                now, why, _ = measure(action, s)
                if now != "pass":
                    return now, why
                continue
        return "todo" if stop and state == "FAIL" and do else state, detail


def walk(s, change):
    """Go through the gates, and show each. Returns the state of each."""
    states = {}
    for name, check, do, needs in GATES:
        waits = [gate for gate, state in states.items() if state != "pass" and (needs == "*" or gate in needs)]
        states[name], detail = ("wait", f"after {waits[0]}") if waits else settle(s, check, do, change)
        if not waits or not change:
            print(f"{states[name]:5} {name}" + (f": {detail}" if detail else ""), flush=True)
    return states


def finish(states):
    """The last lines, and the exit code: 0 all pass, 3 the person's turn, 1 a fault."""
    passed = [*states.values()].count("pass")
    if passed == len(states):
        print("\nAll gates pass. The agents start at their next scheduled time.")
        return 0
    yours = ", ".join(gate for gate, state in states.items() if state == "you")
    print(f"\n{passed} of {len(states)} gates pass. " + (f"Waiting for you: {yours}. " if yours else "") + "Go on with: pulsar setup apply")
    return 1 if "FAIL" in states.values() else 3


def last_steps(s):
    """After the last gate, in a terminal: the skills, then the control page. Neither holds the agents up."""
    commands = the_agent().skill_commands()
    if commands and not installing.plugin_copies():
        done = [run(*command) for command in commands]
        print(f"pass  {the_agent().name} has pulsar's skills" if done[-1].returncode == 0 else
              f"note  {the_agent().name} did not take pulsar's skills. Run: " + " && ".join(shlex.join(c) for c in commands), flush=True)
    if not page.page_on(s.repo):
        me = my_login()
        full = f"{me}/{page.STATE_REPO}"
        if me and terminal.at_terminal() and terminal.says_yes("\nThe control page shows what the agents do, and takes your answers, on your phone too.\n"
                                                 f"What it shows is in a PRIVATE repository on GitHub, {full}. Set it up now?"):
            subprocess.run([str(common.INSTALLED), "page", "--repo", s.repo, "--create", full], cwd=s.root)
    print("\nThe agents work on milestones only. Write the first one: "
          + ("on the page, at Work, then New. Or" if page.page_on(s.repo) else "`pulsar page` sets up the page for it. Or")
          + f" in {the_agent().name}: `/pulsar:milestone`")


def main(argv):
    parser = argparse.ArgumentParser(prog="pulsar setup", description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("step", nargs="?", default="", choices=["", "plan", "apply", "status", "clean"])
    parser.add_argument("--path", default=".")
    parser.add_argument("--answers", default="", help="plan: a JSON file with what differs from the proposal")
    parser.add_argument("--plan", default="", help="apply: the number of the plan the person saw")
    parser.add_argument("--yes", default="", help=argparse.SUPPRESS)  # what the plugin's hook adds when the person said yes
    args = parser.parse_args(argv)
    if os.environ.get("PULSAR_CAN"):
        common.die("`pulsar setup` is the owner's; an agent session does not run it")
    if not args.step:
        computer.prepare()
    s = Setup(args.path)
    if args.step == "plan":
        given = {}
        if args.answers:
            try:
                given = json.loads(Path(args.answers).read_text())
            except (OSError, ValueError) as error:
                common.die(f"{args.answers} cannot be read as JSON: {error}")
        number, text = plan.make(s, given)
        print(f"{text}\n\nTo start: pulsar setup apply --plan {number}")
        return 0
    if args.step == "status":
        if not s.record.get("answers"):
            common.die("no setup was started here: run `pulsar setup plan`")
        return finish(walk(s, change=False))
    if args.step == "clean":
        address = cleanup.pull_request(s)
        print(f"read this pull request, and merge it when everybody here has pulsar {crossing.SINCE} or later: {address}" if address else "nothing is left of an older pulsar")
        return 0
    s.folder.mkdir(parents=True, exist_ok=True)
    with open(s.folder / f"{s.repo}.lock", "w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            common.die("another `pulsar setup` runs for this repository now")
        if args.step == "apply" and args.plan:
            plan.accept(s, args.plan, args.yes)
        elif not s.record.get("accepted"):
            if args.step == "apply" or terminal.in_agent_session() or not sys.stdin.isatty():
                common.die("no plan was accepted here. Run `pulsar setup plan`: it prints the changes and the next command")
            number, _ = plan.make(s, {})
            plan.accept(s, number)
        s.first_commit()
        s.refuse_old()
        code = finish(walk(s, change=True))
    if code == 0:
        last_steps(s)
    return code
