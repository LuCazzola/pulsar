"""Which places of this computer the settings of a repository may open to a session.

Everybody who can merge writes those settings, so this is the one check of them: `pulsar setup` refuses
such an answer, a sync starts nothing with it, a session does not get it, and `pulsar doctor` names it."""
import os
import re
from pathlib import Path

from .bridge import core

# Closed also when the open folder lies above one. Other programs run what is in the first list outside
# any sandbox, or it leads to them; the second holds logins and keys.
TOOLS = ("~/.local/share/pulsar", "~/.config/pulsar", "~/.local/share/uv/tools", "~/.local/share/uv/credentials", "~/.local/bin", "~/bin", "/run", "/var/run")
KEYS = ("~/.config/gh", "~/.git-credentials", "~/.ssh", "~/.aws", "~/.azure", "~/.gnupg", "~/.kube", "~/.docker", "~/.netrc", "~/.npmrc", "~/.pypirc",
        "~/.config/gcloud", "~/.config/rclone", "~/.config/containers", "~/.password-store", "~/.local/share/keyrings", "~/.mozilla",
        "~/.config/google-chrome", "~/.config/chromium", "~/Library/Keychains")
# What a login, a shell or the desktop starts by itself.
STARTS = ("~/.bashrc", "~/.bash_profile", "~/.bash_login", "~/.bash_logout", "~/.bash_aliases", "~/.profile", "~/.zshrc", "~/.zshenv",
          "~/.zprofile", "~/.zlogin", "~/.zlogout", "~/.pam_environment", "~/.xprofile", "~/.xsession", "~/.xsessionrc", "~/.xinitrc",
          "~/.config/fish", "~/.config/autostart", "~/.config/environment.d", "~/Library/LaunchAgents")
# These lie in a folder that is good to read, so such a folder is closed only while the file is there.
KEY_FILES = ("~/.config/git/credentials", "~/.cargo/credentials", "~/.cargo/credentials.toml")
# Good to read. Who can write there chooses what the person's own commands run.
READ_ONLY = ("~/.gitconfig", "~/.config/git", "~/.local/lib", "~/.local/share/uv", "~/.cargo/bin", "~/.nvm", "~/.pyenv", "~/.rustup", "~/.volta",
             "~/.bun", "~/.deno", "~/miniconda3", "~/anaconda3", "~/go/bin")


def forms(path):
    """A place as it is written, and as the disk has it after links; without the case, as some disks."""
    full = re.sub("^/+", "/", os.path.normpath(os.path.expanduser(str(path))))
    return {full.casefold(), os.path.realpath(full).casefold()}


def within(inner, outer):
    return any(i == o or i.startswith(o.rstrip("/") + "/") for i in forms(inner) for o in forms(outer))


def touches(path, places):
    return any(within(path, place) or within(place, path) for place in places)


def problem(path, write=False):
    """Why a session may not read `path`, or with `write` not write it; "" when it may."""
    if not isinstance(path, str) or not re.match(r"~?/", path + "/" * (path == "~")) or ".." in Path(path).parts:
        return "must start with ~/ or / and have no `..`"
    if re.search(r"[*?\[\]{}$\x00-\x1f\x7f]", path):
        return "must name one folder, with no pattern and no variable"
    if touches(path, (*TOOLS, core.STATE)):
        return "opens a folder of tools or keys that other programs use. Leave it out, or open a cache"
    agents = core.connectors.AGENTS.values()
    if touches(path, (*KEYS, *(h for h in core.hidden_paths() if h not in KEY_FILES), *(f for a in agents for f in a.private_folders()))) or any(
            within(path, f) or within(f, path) and os.path.lexists(os.path.expanduser(f)) for f in KEY_FILES):
        return "opens a login or a key. Leave it out"
    if touches(path, (*STARTS, *(f for t in core.connectors.TIMERS.values() for f in t.start_folders))):
        return "opens a file that starts programs when you log in. Leave it out"
    if write and touches(path, READ_ONLY):
        return "opens programs or settings that your own commands use. A session may read it and not write it"
    full = Path(os.path.realpath(os.path.expanduser(path)))
    if write and any(p.name == ".git" or (p / ".git").exists() and p == full for p in (full, *full.parents)):
        return "opens a git repository: what is written there runs with your next git command. Open the one folder in it that holds the data"
    return ""


def problems(sandbox):
    """One line for each place in `[sandbox]` that no session may get."""
    out = []
    for key in ("allow_read", "allow_write"):
        places = sandbox.get(key, [])
        if not isinstance(places, list):
            out.append(f"sandbox.{key}: must be a list")
            continue
        out += [f"sandbox.{key}: {path} {why}" for path in places if (why := problem(path, key == "allow_write"))]
    return out
