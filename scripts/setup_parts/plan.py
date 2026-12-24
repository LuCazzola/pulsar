"""The plan: the exact changes under a number, what the person reads, and the yes."""
import hashlib
import json
import shlex
import sys
import time

import compare
from pulsar_core import (
    common, consent, files, github_app, installing, package, paint, repositories, states, terminal,
    workcopy,
)
from pulsar_core.bridge.plain import line_of

from . import facts, protection
from .answers import NOTHING, SECTIONS, UNSET, merge, problems_of, propose, value_problems
from .project import BRANCH
from .steps import NoPlan, Stop, the_agent

ASKED_SECONDS = 3600  # how long a question shown by the plugin's hook counts for its plan


def make(s, given):
    """Checks the answers and writes the plan: the exact changes, under a number made from them."""
    try:
        about = s.api() or {}
    except (RuntimeError, OSError) as error:
        common.die(f"GitHub cannot be read: {common.first_line(error)[:300]}. Run `gh auth login`")
    if not about.get("default_branch"):
        common.die("GitHub gives no default branch for this repository")
    s.refuse_old()
    if not s.empty and (foreign := consent.foreign_guard(s.repo, s.fetch())):
        common.die(f"{foreign}.\nThis computer did not accept this repository yet, so nothing goes on, and nothing of it ran. Look at who wrote that, "
              "take it out of the default branch, then run `pulsar setup` again")
    answers, sources = propose(s, about)
    account = answers["account"]
    if s.record.get("answers"):
        answers, sources = {"second_person": answers["second_person"], **s.record["answers"]}, {}
    if s.installed():  # the repository has its values, and this computer its account: they stay as they are
        config = s.merged_config()
        answers.update(account=account, schedules=s.constellations())
        for part in SECTIONS:
            answers[part] = {k: config.get(part, {}).get(k, UNSET.get(k, type(v)())) for k, v in answers[part].items()}
        answers["checks"] = config.get("checks", {})
        answers["timezone"] = config.get("schedule", {}).get("timezone") or answers["timezone"]
        sources = {}
    problems = problems_of(given, answers)
    if not problems:
        answers = merge(answers, given)
        problems = value_problems(answers, s.root)
    if problems:
        common.die("the answers are refused; nothing changed:\n" + "\n".join(f"- {p}" for p in problems))
    sources = {key: source for key, source in sources.items() if key not in given}
    protect = []
    try:
        protect = protection.protections(s, protection.AN_APP, answers)
    except Stop as stop:
        if not isinstance(stop, NoPlan):
            common.die(str(stop))
    # A yes is for exactly this runner and exactly these settings, so both are part of the number.
    runner, settings, unaccepted = package.digest(common.ROOT), s.bound()[1], s.unaccepted()
    number = common.digest([common.VERSION, runner, s.url, answers, settings, [(branch, then) for branch, _, then in protect], s.labels()])[:10]
    notes = notes_of(s, answers, sources, about)
    plan = {"given": given, "answers": answers, "text": plan_text(s, number, answers, sources, notes, protect, runner, settings, unaccepted), "short": short_text(s, answers, protect, about, unaccepted),
            "unaccepted": unaccepted, "notes": len(notes), "protect": {branch: common.digest(then) for branch, _, then in protect}}
    files.write_whole(s.folder / f"plans/{number}.json", json.dumps(plan, indent=1))
    return number, plan["text"]


def notes_of(s, a, sources, about):
    """What the person should read before the yes."""
    issues, hidden = about.get("open_issues_count") or 0, facts.hidden_tools(a)
    return list(filter(None, [
        "No test command was found: the agents check only spaces at the end of a line until you name one in `[checks]`."
        if sources.get("checks") == NOTHING else "",
        f"Open issues and pull requests: {issues}. The planner puts your issues with no milestone in {states.BUCKET}. "
        "It closes an issue that the code has overtaken, with its evidence." if issues else "",
        f"The sandbox hides {', '.join(hidden)}: the setup will tell you what to run." if hidden else "",
        "The guard of the repository, .skills/pulsar/hooks/guard.py, is not the one that pulsar ships: "
        f"{consent.guard_changed(repositories.read_at_default(s.base, '.skills/pulsar/hooks/guard.py'), str(s.merged_config().get('version', '0')))}."
        if s.installed() and consent.guard_changed(repositories.read_at_default(s.base, ".skills/pulsar/hooks/guard.py"), str(s.merged_config().get("version", "0"))) else ""]))


def persons_part(s):
    app = [] if github_app.has_app(s.repo) else ["press \"Create\" and \"Install\" on GitHub, for the agents' app"]
    return app + ([] if s.installed() else ["merge the pull request"]) or ["nothing"]


def short_text(s, a, protect, about, unaccepted=()):
    """What the yes is for, in 10 lines at most. `details` shows the plan itself."""
    starts, branch = sum(bool(s) for s in a["schedules"].values()), s.default()
    issues = about.get("open_issues_count") or 0
    checks = ", ".join(a["checks"].values()) or "azimuth's checks"
    return "\n".join(filter(None, [
        f"Pulsar for {s.owner}/{s.name}: agents work here on a timer, and you merge what they make.\n",
        f"- Checks that must pass: {line_of(checks, 80)}",
        f"- Before each session, this runs{'' if s.boxed() else ' outside any sandbox'}: {line_of(a['environment']['setup'], 160)}" if a["environment"]["setup"] else "",
        f"- The sandbox opens to read: {line_of(', '.join(a['sandbox']['allow_read']) or 'nothing', 160)}. To write: {line_of(', '.join(a['sandbox']['allow_write']) or 'nothing', 120)}",
        "- READ FIRST: the repository holds settings that this computer did not accept yet, and they decide what runs here. They stand below, and in `details`" if unaccepted else "",
        f"- This computer: the runner and {starts} timers. They run while you are logged out, on your {the_agent().name} plan",
        "- GitHub: what is missing of the labels, the agents' branch and the protection" if s.installed() else
        f"- GitHub: labels, the branch `{BRANCH}`{f', a first commit on `{branch}`' if s.empty else ''} and a pull request",
        f"- After your merge: you change `{branch}` only through pull requests{', which another person approves' if a['second_person'] else ''}" if protect else
        f"- After your merge: pulsar holds `{branch}`. GitHub protects no branch of a private repository on a free plan",
        "- You: " + ", then ".join(persons_part(s)),
        f"- Your open issues, {issues} with the pull requests: the planner sorts them, and closes what the code has overtaken" if issues else ""]))


def plan_text(s, number, a, sources, notes, protect, runner, settings, unaccepted=()):
    def source(key):
        return f"   (from: {line_of(sources[key], 160)})" if key in sources else ""
    branch, out = s.default(), []
    say = out.append
    say(f"Pulsar setup for {s.owner}/{s.name}, plan {number}\n")
    say("Scheduled agents will work on this repository. Their work waits on `agents/pulsar/main` until you take it.\n")
    say("What the agents get")
    for name, command in a["checks"].items() or [("checks", "azimuth's")]:
        say(f"- check {name}: {command}{source('checks')}")
    say(f"- setup of a fresh copy: {a['environment']['setup'] or 'none'}{source('environment')}")
    if a["environment"]["setup"]:
        say("    It runs before each session, in a sandbox of its own: it writes in the copy, and sees no login" if s.boxed() else
            "    It runs before each session, outside any sandbox and with your logins (`setup_sandbox = false`)")
        for key, does in (("setup_reads", "reads"), ("setup_writes", "writes in")) if s.boxed() else ():
            if opened := workcopy.strings(s.environment().get(key)):
                say(f"    It also {does}: {', '.join(opened)}")
    say(f"- network: only {', '.join(a['sandbox']['allowed_domains'])}")
    hidden = ", ".join(a["sandbox"]["deny_read"]) or "only your logins and keys"
    say(f"- hidden files: {hidden}; open to read: {', '.join(a['sandbox']['allow_read']) or 'nothing'}")
    say(f"- writes outside their copy: {', '.join(a['sandbox']['allow_write']) or 'none'}")
    say(f"- files only you change: pulsar's own{''.join(', ' + p for p in a['protect']['paths'])}")
    say(f"- people they listen to: you{''.join(', ' + p for p in a['trust']['people'])}")
    if a["trust"].get("control"):
        say(f"- people who start and set them from the page: you, {', '.join(a['trust']['control'])}")
    if unaccepted:
        say("\nThis is in the repository already, and this computer did not accept it yet. It decides what runs here. Your yes accepts it:")
        for line in unaccepted:
            say(f"    {line}")
        say("")
    roles = [common.plain_line(f"{name[6:-5]} {value}") for name, value in settings.items() if name.startswith("agent ") and name.endswith(": can")]
    if roles:
        say(f"- agents of the repository, and what each may do: {', '.join(roles)}")
    say("- your own pull requests: " + ("no review; a small workflow passes them" if a["review"]["scope"] == "agents"
                                        else "the reviewer decides them too; a pause stops them"))
    starts = [f"{n} {s}" for n, s in a["schedules"].items() if s]
    say(f"- starts, {a['timezone']}: {'; '.join(starts) or 'none'}")
    say(f"- by hand only: {', '.join(n for n, s in a['schedules'].items() if not s) or 'none'}")
    say(f"- {the_agent().account_word}: {a['account']}{source('account')}")
    say("- GitHub identity: their own GitHub App")
    say("\nOn this computer")
    say(f"- install the runner {common.VERSION} in {common.INSTALLED}. The SHA-256 of its files: {runner}")
    say(f"- run the checks once in the sandbox, on your {the_agent().name} plan; then make {len(starts)} timers")
    say("- let the timers run while you are logged out (linger)")
    if the_agent().skill_commands() and not installing.plugin_copies():
        say(f"- add pulsar's skills to {the_agent().name}")
    say("\nNothing changes in the repository: it has pulsar already" if s.installed()
        else f"\nIn the repository, on the new branch `{BRANCH}`")
    if not s.installed():
        say(f"- add .skills/pulsar/ and {', '.join(compare.SINGLE.values())}")
        say("- add a section to CLAUDE.md and two hooks to .claude/settings.json; everything else in them stays")
    say("\nOn GitHub")
    if s.empty:
        say(f"- push: the first commit of `{branch}`, with no file in it")
    say(f"- labels: create the labels {', '.join(s.labels())}, and the milestone {states.BUCKET}")
    if s.installed():
        say(f"- push: make the branch `{repositories.COLLECT}` when it is missing")
    else:
        say(f"- push: push `{BRANCH}`, and after your merge make the branch `{repositories.COLLECT}`")
        say(f"- pr: open a pull request from `{BRANCH}` into `{branch}`")
    say("- protect: set branch protection, after your merge. You then change "
        f"`{branch}` only through pull requests, administrators too" if protect else
        "- protect: nothing. GitHub protects no branch of a private repository on a free plan, so pulsar holds the lock:\n"
        "    the agents' login reads code and writes none, and the runner checks each push and merge.\n"
        f"    Only you merge into `{branch}`. Nothing on GitHub stops a mistake of your own there")
    if protect and a["second_person"]:
        say(f"    More than one person can push here, so another person approves each pull request into `{branch}`,\n"
            "    and a new commit takes the approval back. Who pushed the last commit cannot approve it. `\"second_person\": false` in the answers leaves this out")
    for name, now, then in protect:
        say(f"    now  {name}: {json.dumps(now) if any(now.values()) else 'no protection'}")
        say(f"    then {name}: {json.dumps(then)}")
    if notes:
        say("\nRead this\n" + "\n".join(f"- {n}" for n in notes))
    say("\nYour part after the yes\n" + "\n".join(f"- {part}" for part in persons_part(s)))
    if not s.installed():
        say("The setup waits for your merge and goes on by itself")
    return "\n".join(common.plain_line(line) for line in "\n".join(out).split("\n"))


def accept(s, number, yes=""):
    """Take a plan as accepted. In a coding agent's session the yes is the answer to the question that the
    plugin's hook shows; in a terminal the program asks. A caller with neither is refused."""
    try:
        given = json.loads((s.folder / "plans" / f"{number}.json").read_text())["given"]
    except (OSError, ValueError, KeyError, TypeError):
        common.die(f"there is no plan {number} here: run `pulsar setup plan`")
    fresh, text = make(s, given)  # made again: the file is only where the given answers were kept
    if fresh != number:
        common.die(f"something changed since plan {number} was shown. Run `pulsar setup plan` and show the new one")
    plan = json.loads((s.folder / "plans" / f"{number}.json").read_text())
    if terminal.in_agent_session():
        note = s.folder / "plans" / f"{number}.asked"
        try:
            shown = json.loads(note.read_text())
            note.unlink()
            good = (0 <= time.time() - shown["at"] < ASKED_SECONDS and bool(yes) and hashlib.sha256(yes.encode()).hexdigest() == shown["yes"]
                    and hashlib.sha256(text.encode()).hexdigest() == shown["text"])
        except (OSError, ValueError, KeyError, TypeError):
            good = False
        if not good:
            common.die("the person was not asked about this plan as it is now, or did not say yes, so nothing changed. The plugin's hook shows it "
                  f"when this command runs by itself in {the_agent().shell_tool}. Or the person runs, in a terminal:\n"
                  f"cd {shlex.quote(str(s.root))} && {common.INSTALLED if common.INSTALLED.is_file() else common.RUNNER} "
                  f"setup apply --plan {number}")
    else:
        if not sys.stdin.isatty():
            common.die("a person must say yes to this plan: run this command in a terminal")
        print("\n" + plan["short"])
        if plan.get("unaccepted"):  # they run here after the yes, so they are not behind the word `details`
            print("\nIn the repository already, and not accepted on this computer yet:\n" + "\n".join(f"  {line}" for line in plan["unaccepted"]))
        more = f"details ({plan['notes']} to read)" if plan["notes"] else "details"
        while (said := input(paint.text(f"\nStart? [Y/n], or {more}: ")).strip().lower()) == "details":
            print("\n" + text)
        if said not in ("", "y", "yes"):
            common.die("nothing changed")
    commit, settings = s.bound()
    if s.installed():  # the number holds these settings, so the yes was for them
        consent.keep(s.repo, commit, settings)
    # A branch or a check that was good stays good: only the measured state counts.
    s.save(answers=plan["answers"], accepted=number, seen=common.digest(settings), ready="", protect=plan["protect"])
