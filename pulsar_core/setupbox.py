"""The box of `[environment] setup`: that command builds the project before a session, outside the coding
agent's sandbox, and it starts what the project's dependencies bring. So it gets a sandbox of its own:
it writes in the fresh copy, its package cache and a temp folder, and sees no login, no key and no socket."""
import os
import shutil
from pathlib import Path

SOCKETS = ("/run/docker.sock", "/run/containerd", "/run/podman", "/run/dbus", "/run/libvirt", "/run/snapd.socket")
SECRETS = ("~/.aws", "~/.azure", "~/.config/gcloud", "~/.docker", "~/.gnupg", "~/.kube", "~/.netrc", "~/.npmrc", "~/.pypirc", "~/.password-store",
           "~/.local/share/keyrings", "~/.mozilla", "~/.config/google-chrome", "~/.config/chromium", "~/.bash_history", "~/.zsh_history",
           "~/.cache/huggingface/token", "~/.huggingface/token")


def problem():
    return "" if shutil.which("bwrap") else ("`bwrap` is not installed, and the setup command runs in a sandbox of its own: "
                                             "install the package bubblewrap")


def command(setup, work, writes, hidden):
    """The command that runs the shell line `setup` in `work`. `writes`: the folders it may change.
    `hidden`: paths that it does not see. Its /tmp is its own, and gone after it."""
    work, home = Path(work).resolve(), Path.home().resolve()
    line = ["bwrap", "--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev", "--proc", "/proc", "--tmpfs", "/dev/shm", "--unshare-pid", "--unshare-ipc", "--die-with-parent",
            "--new-session", "--tmpfs", "/tmp"]
    for name in dict.fromkeys([*hidden, *SECRETS, *SOCKETS, f"/run/user/{os.getuid()}"]):
        path = Path(name).expanduser().resolve()
        if path == home or home.is_relative_to(path) or not path.exists():
            continue
        line += ["--tmpfs", str(path)] if path.is_dir() else ["--ro-bind", os.devnull, str(path)]
    for name in dict.fromkeys([str(work), *map(str, writes)]):  # after the hidden ones: the copy lies inside the runner's hidden state
        path = Path(name).expanduser().resolve()
        path.mkdir(parents=True, exist_ok=True)
        line += ["--bind", str(path), str(path)]
    return [*line, "--chdir", str(work), "/bin/sh", "-c", setup]
