"""Which places of this computer the settings of a repository may open to a session.

Everybody who can merge writes those settings, so this is the one check of them: `pulsar setup` refuses
such an answer, a sync starts nothing with it, a session does not get it, and `pulsar doctor` names it."""
import os
import re
from pathlib import Path

from . import common, connectors
from .jobs import place as job_places

# Closed also when the open folder lies above one. Other programs run what is in the first list outside
# any sandbox, or it leads to them; the second holds logins and keys.
TOOLS = ("~/.local/share/pulsar", "~/.config/pulsar", "~/.local/share/uv/tools", "~/.local/share/uv/credentials", "~/.local/bin", "~/bin", "/run", "/var/run")
KEYS = ("~/.config/gh", "~/.git-credentials", "~/.ssh", "~/.aws", "~/.azure", "~/.gnupg", "~/.kube", "~/.docker", "~/.netrc", "~/.npmrc", "~/.yarnrc.yml", "~/.pypirc",
        "~/.pgpass", "~/.my.cnf", "~/.vault-token", "~/.terraform.d", "~/.config/gcloud", "~/.config/rclone", "~/.config/containers", "~/.config/op", "~/.config/Bitwarden CLI",
        "~/.config/hub", "~/.config/glab-cli", "~/.config/doctl", "~/.config/heroku", "~/.fly", "~/.config/sops", "~/.config/age", "~/.config/pypoetry", "~/.config/pip", "~/.pip",
        "~/.password-store", "~/.local/share/keyrings", "~/.local/share/kwalletd", "~/.pki", "~/.mozilla", "~/.thunderbird", "~/.config/google-chrome", "~/.config/chromium",
        "~/.config/BraveSoftware", "~/.config/microsoft-edge", "~/.config/vivaldi", "~/.var/app", "~/snap", "~/.codex", "~/.gemini", "~/.config/github-copilot",
        "~/.bash_history", "~/.zsh_history", "~/.python_history", "~/Library/Keychains", "~/Library/Application Support")
# What a login, a shell, the desktop, an editor or a terminal starts by itself.
STARTS = ("~/.bashrc", "~/.bash_profile", "~/.bash_login", "~/.bash_logout", "~/.bash_aliases", "~/.profile", "~/.zshrc", "~/.zshenv",
          "~/.zprofile", "~/.zlogin", "~/.zlogout", "~/.pam_environment", "~/.xprofile", "~/.xsession", "~/.xsessionrc", "~/.xinitrc", "~/.inputrc",
          "~/.config/fish", "~/.config/autostart", "~/.config/environment.d", "~/.config/nvim", "~/.config/Code", "~/.config/Cursor", "~/.config/VSCodium",
          "~/.config/zsh", "~/.config/tmux", "~/.config/direnv", "~/.local/share/applications", "~/.local/share/nvim", "~/.local/share/dbus-1",
          "~/.vim", "~/.vimrc", "~/.tmux", "~/.tmux.conf", "~/.ipython", "~/.jupyter", "~/.emacs", "~/.emacs.d", "~/.vscode", "~/.vscode-server", "~/.cursor",
          "~/.oh-my-zsh", "~/.oh-my-bash", "~/.gdbinit", "~/Library/LaunchAgents")
# These lie in a folder that is good to read, so such a folder is closed only while the file is there.
KEY_FILES = ("~/.config/git/credentials", "~/.cargo/credentials", "~/.cargo/credentials.toml", "~/.cache/huggingface/token", "~/.cache/huggingface/stored_tokens",
             "~/.huggingface/token")
# Good to read. Who can write there chooses what the person's own commands run.
READ_ONLY = ("~/.gitconfig", "~/.config/git", "~/.local/lib", "~/.local/share/uv", "~/.cargo/bin", "~/.nvm", "~/.pyenv", "~/.rustup", "~/.volta",
             "~/.bun", "~/.deno", "~/.asdf", "~/.fnm", "~/.local/share/fnm", "~/.local/share/mise", "~/.config/mise", "~/.sdkman", "~/.rbenv", "~/.rvm",
             "~/.juliaup", "~/.ghcup", "~/.elan", "~/.opam", "~/miniconda3", "~/anaconda3", "~/miniforge3", "~/mambaforge", "~/micromamba", "~/go/bin")
REPOSITORY_DEPTH, FOLDERS_MOST = 4, 20_000  # how far a folder is searched for a git repository

# The package caches: the variable that moves each one, and where the owner's own builds keep it.
CACHES = {"UV_CACHE_DIR": "~/.cache/uv", "PIP_CACHE_DIR": "~/.cache/pip", "POETRY_CACHE_DIR": "~/.cache/pypoetry",
          "npm_config_cache": "~/.npm", "npm_config_cache_dir": "~/.cache/pnpm", "npm_config_store_dir": "~/.local/share/pnpm/store",
          "YARN_CACHE_FOLDER": "~/.cache/yarn", "GOMODCACHE": "~/go/pkg/mod", "GOCACHE": "~/.cache/go-build", "CARGO_HOME": "~/.cargo"}


def forms(path):
    """A place as it is written, and as the disk has it after links; without the case, as some disks."""
    full = re.sub("^/+", "/", os.path.normpath(os.path.expanduser(str(path))))
    return {full.casefold(), os.path.realpath(full).casefold()}


def within(inner, outer):
    return any(i == o or i.startswith(o.rstrip("/") + "/") for i in forms(inner) for o in forms(outer))


def touches(path, places):
    return any(within(path, place) or within(place, path) for place in places)


def repository_below(folder):
    """A git repository in a folder, "" without one. It looks a few levels deep: a data folder can be large."""
    seen = 0
    for at, inner, files in os.walk(folder):
        seen += 1
        if ".git" in inner or ".git" in files or "HEAD" in files and "objects" in inner:  # the second: one with no checkout
            return at
        if seen > FOLDERS_MOST:
            break
        if len(Path(at).relative_to(folder).parts) >= REPOSITORY_DEPTH:
            inner[:] = []
    return ""


def problem(path, write=False):
    """Why a session may not read `path`, or with `write` not write it; "" when it may."""
    if not isinstance(path, str) or not re.match(r"~?/", path + "/" * (path == "~")) or ".." in Path(path).parts:
        return "must start with ~/ or / and have no `..`"
    if re.search(r"[*?\[\]{}$\x00-\x1f\x7f]", path):
        return "must name one folder, with no pattern and no variable"
    if touches(path, (*TOOLS, common.STATE)):
        return "opens a folder of tools or keys that other programs use. Leave it out, or open a cache"
    agents = connectors.AGENTS.values()
    if touches(path, (*KEYS, *(h for h in hidden_paths() if h not in KEY_FILES), *(f for a in agents for f in a.private_folders()))) or any(
            within(path, f) or within(f, path) and os.path.lexists(os.path.expanduser(f)) for f in KEY_FILES):
        return "opens a login or a key. Leave it out"
    if touches(path, (*STARTS, *(f for t in connectors.TIMERS.values() for f in t.start_folders))):
        return "opens a file that starts programs when you log in. Leave it out"
    if write and touches(path, READ_ONLY):
        return "opens programs or settings that your own commands use. A session may read it and not write it"
    full = Path(os.path.realpath(os.path.expanduser(path)))
    if write and any(p.name == ".git" or (p / ".git").exists() and p == full for p in (full, *full.parents)):
        return "opens a git repository: what is written there runs with your next git command. Open the one folder in it that holds the data"
    # The package caches hold repositories too, and no session gets the person's own (`session_policy`).
    if write and not any(within(path, c) for c in CACHES.values()) and (found := repository_below(full)):
        return f"holds the git repository {found}: what is written there runs with your next git command. Open a folder that holds data alone"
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


def keys():
    """Every place of a login or a key, for the setup command, which sees what `allow_read` opens."""
    return (*KEYS, *KEY_FILES, *hidden_paths(), "~/.local/share/uv/credentials", *(str(f) for a in connectors.AGENTS.values() for f in (*a.login_files(), *a.private_folders())))


def caches_in(folder):
    """The environment that keeps every package cache in `folder`. A session has one of its own, gone when
    it ends: what it writes there reaches no build of the owner, no other session and no setup. The
    setup runs outside the sandbox, so its cache is one that no session can write."""
    return {**{name: str(folder / name) for name in CACHES}, "POETRY_VIRTUALENVS_IN_PROJECT": "true", "GOFLAGS": "-modcacherw"}


# What no agent session reads, with any tool: the app's key, the owner's
# own credentials, the runner's state (other sessions' working copies, with their tokens,
# and the cache clones), and the folders of jobs, whose logs still hold private names. `login_guard.session_policy` opens a session's own working copy again.
def hidden_paths():
    return [str(common.SECRETS), str(common.STATE), "~/.config/gh", "~/.git-credentials", "~/.config/git/credentials", "~/.ssh", *job_places.folders_here()]
