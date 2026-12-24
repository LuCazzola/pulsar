"""The box of `[environment] setup`: that command builds the project before a session, outside the coding
agent's sandbox, and it starts what the project's dependencies bring. So it gets a sandbox of its own:
it writes in the fresh copy, its package cache and a temp folder. It sees nothing of the home folder but the
installed tools and what the settings open, and no socket that is a file. It shares the network, so it reaches
`localhost` and the sockets with no file (abstract ones, such as an X server's): a known limit. What binds the
session after it is read-only here, and the runner compares it afterwards (`held_state` in workcopy.py)."""
import os
import shutil
from pathlib import Path

# The tools in the home folder that a build needs: programs, and no login.
TOOLS = ("~/.local/bin", "~/bin", "~/.local/lib", "~/.local/share/uv/python", "~/.local/share/uv/tools", "~/.cargo/bin", "~/.rustup", "~/.nvm", "~/.fnm",
         "~/.local/share/fnm", "~/.volta", "~/.pyenv", "~/.rbenv", "~/.rvm", "~/.asdf", "~/.local/share/mise", "~/.sdkman", "~/.bun", "~/.deno",
         "~/.juliaup", "~/.ghcup", "~/.elan", "~/.opam", "~/.nix-profile", "~/.linuxbrew", "~/go/bin", "~/miniconda3", "~/anaconda3", "~/miniforge3",
         "~/mambaforge", "~/micromamba", "~/.local/share/pnpm")
RUN = ("/run/current-system", "/run/opengl-driver")  # where some systems keep their programs


def problem():
    return "" if shutil.which("bwrap") else ("`bwrap` is not installed, and the setup command runs in a sandbox of its own: "
                                             "install the package bubblewrap")


def command(setup, work, writes, hidden, reads=(), held=()):
    """The command that runs the shell line `setup` in `work`. `writes`: the folders it may change. `reads`: what
    it sees of the home folder beside the tools. `hidden`: paths that it does not see, also inside those.
    `held`: paths in `work` that it may read and not change. Its /tmp, /dev and /run are its own."""
    work, home = Path(work).resolve(), Path.home().resolve()
    line = ["bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--unshare-pid", "--unshare-ipc", "--unshare-uts", "--die-with-parent",
            "--new-session", "--tmpfs", "/tmp", "--tmpfs", "/run"]
    names = os.path.dirname(os.path.realpath("/etc/resolv.conf"))  # who knows the names of hosts: often in /run
    for name in (*RUN, *([names] if names.startswith("/run/") else [])):
        line += ["--ro-bind-try", name, name]
    def hide(path):
        return ["--tmpfs", str(path)] if path.is_dir() else ["--ro-bind", os.devnull, str(path)]
    closed = [p for p in dict.fromkeys(Path(h).expanduser().resolve() for h in hidden) if p != home and not home.is_relative_to(p) and p.exists()]
    for path in closed:
        line += hide(path) if not path.is_relative_to(home) else []
    line += ["--tmpfs", str(home)]
    opened = []
    for name in dict.fromkeys([*TOOLS, *map(str, reads)]):
        path = Path(os.path.normpath(os.path.expanduser(name)))
        if path.exists() and not home.is_relative_to(path.resolve()):
            opened += [path, path.resolve()]
    for path in sorted(set(opened), key=lambda p: len(p.parts)):
        line += ["--ro-bind", str(path.resolve()), str(path)]
    for path in closed:  # what an opened folder holds of them
        line += hide(path) if any(path.is_relative_to(o) for o in opened) else []
    for name in dict.fromkeys([str(work), *map(str, writes)]):  # after the hidden ones: the copy lies inside the runner's hidden state
        path = Path(name).expanduser().resolve()
        path.mkdir(parents=True, exist_ok=True)
        line += ["--bind", str(path), str(path)]
        for inner in closed:  # what `writes` opened again
            line += hide(inner) if inner != path and inner.is_relative_to(path) and path != work else []
    for name in dict.fromkeys(map(str, held)):
        path = Path(name)
        if path.exists() and not path.is_symlink() and path.resolve() == path and path.is_relative_to(work):
            line += ["--ro-bind", str(path), str(path)]
    return [*line, "--chdir", str(work), "/bin/sh", "-c", setup]
