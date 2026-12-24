"""`pulsar accept`: the person looks at settings that somebody else merged, and at texts of the repository from before
0.3.19, and lets this computer use them."""
import os

from . import common, consent, crossing, local_settings, repositories, routines, sync, team, terminal, watch
from .bridge import trouble


def texts(repo):
    """Each text that waits, whole, with a question of its own. Returns whether one was taken."""
    took = False
    for name, text in crossing.left(repo)["waits"].items():
        print(f"\n{name} of {repo} was in the repository, and pulsar did not write it. An agent reads it as its orders:\n\n"
              + "\n".join(f"  | {common.plain_line(line)}" for line in text.splitlines()) + "\n")
        if terminal.says_yes(f"Use it here, as {team.place_of(local_settings.own_folder(repo) / name)}?"):
            crossing.take(repo, name)
            took = True
        else:
            print("not used. It waits here, and `pulsar accept` asks again")
    trouble.note(repo, crossing.WAITS)
    return took


def cmd_accept(args):
    """The person's yes to settings of the repository that decide what runs on this computer. It is asked
    in a terminal only: a model must not say it, and a pipe is nobody."""
    if os.environ.get("PULSAR_CAN") or not terminal.at_terminal():
        common.die("`pulsar accept` asks you, so run it yourself in a terminal. No agent session and no script can say yes")
    repo = args.repo or routines.repo_here()
    url = routines.repo_url(repo)
    if not url:
        common.die(f"this computer does not know '{repo}': run this in the folder of the repository")
    base = repositories.base_clone(repo, url)
    if now := repositories.moved_default(base):
        if not terminal.says_yes(f"GitHub's default branch is `{now}` now, and it was `{repositories.default_branch(base)}`. Is that your change?"):
            common.die("nothing was accepted, and nothing starts here")
        common.sh("git", "remote", "set-head", "origin", now, cwd=base)
        watch.note_of(repo).unlink(missing_ok=True)  # its record of the other branch says nothing about this one
    crossing.once(repo, base, give_up=True)
    took = texts(repo)
    try:
        commit, settings, lines = consent.shown(repo, base)
        if not lines:
            consent.keep(repo, commit, settings)
            print("no setting waits: this computer uses the repository's settings as they are")
            if took and not sync.setup_unfinished(repo):
                sync.sync_repo(repo, url)
            return
        print(f"These settings of {repo} decide what runs on this computer, outside the sandbox too (`environment.setup`).\n"
              f"They are on the default branch, commit {commit[:10]}, and this computer did not accept them:\n\n" + "\n".join(lines) + "\n")
    except consent.Unknown as error:
        common.die(f"nothing was accepted: {error}")
    if not terminal.says_yes("Use them on this computer?"):
        common.die("nothing was accepted, and nothing starts here on these settings")
    consent.keep(repo, commit, settings)
    if not sync.setup_unfinished(repo):
        sync.sync_repo(repo, url)
    print("accepted on this computer")
