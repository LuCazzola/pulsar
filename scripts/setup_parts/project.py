"""The setup of one repository: what is read of it, here and on GitHub, and the record that this computer keeps of the setup."""
import json
import tomllib
from functools import cached_property
from pathlib import Path

from pulsar_core import common, consent, crossing, doctor, files, installing, local_settings, repositories, routines, states, team

from .steps import NoPlan, Stop, last_line, run

BRANCH = "pulsar-init"
CONFIG = ".skills/pulsar/config.toml"


class Setup:
    def __init__(self, path):
        top = run("git", "rev-parse", "--show-toplevel", cwd=path)
        if top.returncode != 0:
            common.die(f"{path} is not in a git repository. Make one with a GitHub remote, then run this again")
        self.root = Path(top.stdout.strip())
        self.url = run("git", "config", "--get", "remote.origin.url", cwd=self.root).stdout.strip()
        self.owner, self.name = common.github_name(self.url)
        if not self.owner:
            common.die(f"the remote `origin` must be on GitHub, and it is {self.url or 'not set'}")
        self.repo = routines.repo_slug(self.url)
        self.record_file = installing.setup_file(self.repo)
        self.folder = self.record_file.parent
        self.record = files.load(self.record_file, {})
        self.base = None

    # what is read

    def git(self, *args, cwd=None):
        return run("git", *args, cwd=cwd or self.root)

    def api(self, path="", method="GET", data=None):
        return repositories.gh(self.root, f"repos/{self.owner}/{self.name}/{path}".rstrip("/"), method, data)

    def fetch(self):
        """The runner's own clone, with the default branch as it is on GitHub now."""
        if self.base is None:
            self.base = repositories.base_clone(self.repo, self.url)
        return self.base

    @cached_property
    def empty(self):
        """No branch on GitHub, and no commit here."""
        there = self.git("ls-remote", "--heads", "origin")
        if there.returncode != 0 or there.stdout.strip():
            return False
        if self.git("rev-parse", "--verify", "-q", "HEAD").returncode == 0:
            common.die("the repository is empty on GitHub, and it has commits here. Push them, then run this again: git push -u origin HEAD")
        return True

    def first_commit(self):
        """After the yes: a commit with no file, so nothing of the person's goes out unseen."""
        if not self.empty:
            return
        branch = self.default()
        tree = run("git", "hash-object", "-t", "tree", "-w", "/dev/null", cwd=self.root).stdout.strip()
        made = self.git("commit-tree", tree, "-m", "chore: start the repository")
        done = made if made.returncode else self.git("push", "-q", "origin", f"{made.stdout.strip()}:refs/heads/{branch}")
        if done.returncode != 0:
            common.die(f"the first commit did not go out: {last_line(done)}")
        self.git("fetch", "-q", "origin")
        self.git("update-ref", f"refs/heads/{branch}", made.stdout.strip())
        self.empty = False

    def default(self):
        return self.branch() if self.empty else repositories.default_branch(self.fetch())

    def branch(self):
        return self.git("symbolic-ref", "--short", "-q", "HEAD").stdout.strip()

    def merged_config(self):
        """config.toml on the default branch, or {}."""
        return {} if self.empty else repositories.config_at(self.fetch())

    def installed(self):
        """The setup's files are on the default branch: nothing in the repository is left to do."""
        return bool(self.merged_config().get("sandbox", {}).get("verified"))

    def constellations(self):
        """Name -> schedule of each constellation that runs here: this computer's own, or the usual one before the first
        setup. The teams are the person's, so the repository says nothing of them."""
        if not self.empty:
            crossing.once(self.repo, self.fetch())
        given = local_settings.local_settings(self.repo)["constellations"]
        new = not given and not any(r.get("constellation") for r in routines.all_routines(self.repo))
        return {name: given.get(name, {}).get("schedule", spec.get("schedule", spec.get("usual_schedule", "") if new else ""))
                for name, spec in team.constellations(self.repo).items() if not given.get(name, {}).get("removed")}

    def set_team(self, schedules, limits):
        """Write what the person said yes to in the file of this computer: when each constellation starts, and longer
        sessions for slow checks. A limit that is there already stays."""
        now, here = self.constellations(), local_settings.local_settings(self.repo)
        first = not here["constellations"]
        for name, schedule in schedules.items():
            if first or now.get(name) != schedule:
                local_settings.change_local(self.repo, f"constellations.{name}", "schedule", schedule)
        for agent, values in limits.items():
            for key, value in values.items():
                if key not in here["agents"].get(agent, {}):
                    local_settings.change_local(self.repo, f"agents.{agent}", key, value)

    def on_branch(self, path):
        """A file as committed on `pulsar-init`, or None."""
        shown = self.git("show", f"refs/heads/{BRANCH}:{path}")
        return shown.stdout if shown.returncode == 0 else None

    def read(self, path):
        """An installed file where it now lives: the default branch, the checkout on `pulsar-init`,
        or that branch's last commit when the person works on another one."""
        if self.installed():
            return repositories.read_at_default(self.base, path)
        if self.branch() == BRANCH:
            file = self.root / path
            return file.read_text() if file.is_file() else None
        return self.on_branch(path)

    def config(self):
        try:
            return tomllib.loads(self.read(CONFIG) or "")
        except ValueError as error:
            raise Stop(f"{CONFIG} is not valid TOML: {error}. Correct it, or delete it and run this again") from None

    def save(self, **changes):
        self.record.update(changes)
        self.folder.mkdir(parents=True, exist_ok=True)
        files.write_whole(self.record_file, json.dumps(self.record, indent=1) + "\n")

    def refuse_old(self):
        """An install of another version is an update, which this program does not do."""
        if (self.root / ".pulsar").is_dir():
            common.die("this repository has an old `.pulsar/` folder. `/pulsar:init` moves it: this is an update, not a setup")
        have = self.merged_config().get("version")
        if have and common.version_key(have) > common.version_key(common.VERSION):
            common.die(f"the repository's pulsar files are version {have} and this program is {common.VERSION}: update the plugin")
        unfinished = self.record.get("answers") and not self.record.get("ready")
        if have and common.version_key(have) < common.version_key(common.VERSION) and not unfinished:
            common.die(f"pulsar {have} is installed here, and this is {common.VERSION}. `/pulsar:init` updates it; setup changes nothing")

    def protection(self, branch):
        """GitHub's answer for a branch, None when it has no protection; NoPlan when it cannot have one."""
        try:
            return self.api(f"branches/{branch}/protection")
        except RuntimeError as error:
            said = str(error)
            if "not protected" in said.lower() or ("404" in said and "Upgrade" not in said):
                return None
            if "Upgrade" in said:
                raise NoPlan("GitHub gives no branch protection to a private repository on a free plan. With their own GitHub App "
                             "the agents cannot write code by themselves, and pulsar holds the branches. "
                             "Or make the repository public, or use a paid plan", "you") from None
            raise Stop(f"GitHub did not give the protection of {branch}: {common.first_line(error)[:300]}") from None

    @property
    def azimuth(self):
        return (self.root / ".skills/azimuth/azimuth.toml").is_file()

    def pushers(self):
        """How many people can push to the repository, 1 when GitHub does not say."""
        try:
            return len(doctor.who_pushes(self.api("collaborators?per_page=100")))
        except (RuntimeError, OSError, TypeError, ValueError):
            return 1

    def bound(self):
        """(commit, settings) of the default branch, whoever wrote them and whatever the repository says of itself: a yes
        to the plan is a yes to them on this computer."""
        if self.empty:
            return "", {}
        try:
            commit = consent.head_of(self.fetch())
            return commit, consent.binding(self.base, commit)
        except consent.Unknown as error:
            common.die(f"the settings on the default branch cannot be read: {error}")

    def environment(self):
        """`[environment]` of the config.toml that will run: a `pulsar-init` that is here already goes before the default branch."""
        try:
            return (self.merged_config() if self.read(CONFIG) is None else self.config()).get("environment", {})
        except Stop as stop:
            common.die(str(stop))

    def boxed(self):
        """Whether the setup command runs in its sandbox: no answer of the setup switches it off."""
        return self.environment().get("setup_sandbox", True) is not False

    def unaccepted(self):
        """What binds this computer on the default branch, as far as it did not accept it: lines for the person. Nothing of
        the checkout runs before they were shown."""
        if self.empty:
            return []
        try:
            return consent.shown(self.repo, self.fetch())[2]
        except consent.Unknown as error:
            common.die(f"the settings on the default branch cannot be read: {error}")

    def labels(self):
        return ["ci"] + ([] if self.azimuth else list(states.WORK_STATES))
