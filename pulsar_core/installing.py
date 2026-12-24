"""`pulsar install` and the start of `pulsar setup`: the copies of the runner on this computer."""
import os
import re
import subprocess
import sys
from pathlib import Path

from . import common, connectors, package, places


def command_link():
    """Where `pulsar install` puts the command `pulsar` for the person's own terminal."""
    return Path(os.environ.get("PULSAR_LINK_DIR") or Path.home() / ".local/bin") / "pulsar"


def file_version(path):
    match = re.search(r'^VERSION = "([^"]+)"', path.read_text(errors="replace"), re.M) if path.is_file() else None
    return match.group(1) if match else ""


def plugin_copies():
    """The runners of the pulsar plugins that the coding agents keep, newest version first."""
    found = [(file_version(p), p) for agent in connectors.AGENTS.values() for p in agent.plugin_copies()]
    return sorted([f for f in found if f[0]], key=lambda f: common.version_key(f[0]), reverse=True)


def cmd_install(_args):
    source = common.RUNNER
    if common.ME == common.INSTALLED:
        # Run from a terminal, `pulsar` is the installed copy itself: take the newest plugin copy.
        copies = plugin_copies()
        if copies and common.version_key(copies[0][0]) > common.version_key(common.VERSION):
            source = copies[0][1].resolve()
    taken = source != common.RUNNER or common.ME != common.INSTALLED
    if taken:
        try:
            package.install(package.root_of(source), common.INSTALLED)
        except OSError as error:
            common.die(f"nothing is installed: {error}")
    version = file_version(common.INSTALLED)
    print(f"installed {common.INSTALLED}, version {version}" + (f", from {source}" if taken else
          f", the newest in {connectors.agent().name}'s plugin cache"))
    # Only a coding agent's session has the plugin's bin folder on its PATH. A terminal finds the
    # command through a link in a folder of the person's PATH, or not at all.
    link = command_link()
    on_path = str(link.parent) in [str(Path(p).expanduser()) for p in os.environ.get("PATH", "").split(os.pathsep) if p]
    if link.is_symlink() and link.resolve() == common.INSTALLED.resolve():
        print(f"the command `pulsar` in a terminal is {link}")
    elif link.exists() or link.is_symlink():
        print(f"{link} is another file, so it stays. In a terminal, run {common.INSTALLED}")
    else:
        link.parent.mkdir(parents=True, exist_ok=True)
        link.symlink_to(common.INSTALLED)
        print(f"the command `pulsar` in a terminal is {link}")
    if not on_path:
        rc = "~/.zshrc" if os.environ.get("SHELL", "").endswith("zsh") else "~/.bashrc"
        print(f"{link.parent} is not on the PATH, so a terminal does not find `pulsar`. This line repairs it:\n"
              f"echo 'export PATH=\"{link.parent}:$PATH\"' >> {rc} && . {rc}")


def cmd_update(_args):
    """The newest plugin in each coding agent here that has it, then the runner of that plugin."""
    for agent in connectors.AGENTS.values():
        if not agent.plugin_copies():
            continue
        for command in agent.update_commands():
            print(f"$ {' '.join(command)}", flush=True)
            try:
                done = subprocess.run(command, env={**os.environ, **agent.account_env(agent.session_account())}).returncode
            except OSError as error:
                done = error
            if done:
                common.die(f"{agent.name} did not update the plugin ({done}), so the runner stays {common.VERSION}")
    copies = plugin_copies()
    if not copies:
        common.die("no coding agent on this computer has the pulsar plugin, so there is nothing to update from: README.md has the command that installs pulsar")
    version, newest = copies[0]
    if common.version_key(version) < common.version_key(common.VERSION):
        print(f"this runner is {common.VERSION}, newer than the plugin ({version}): it stays")
        return
    os.umask((common.PERSONS_UMASK or [0o022])[0])  # the other runner reads it at its own start
    os.execv(sys.executable, [sys.executable, str(newest), "install"])


def setup_file(repo):
    """What `pulsar setup` remembers of a repository on this computer: the accepted plan, `ready`, the proof of `verify`."""
    return common.STATE / "setup" / f"{repo}.json"


def cmd_setup(argv):
    """`pulsar setup` is scripts/setup.py, beside the templates it installs. A plugin copy that is
    newer than the installed runner takes over, so a setup never installs old files."""
    program = common.ROOT / "scripts/setup.py"
    newer = [path for version, path in plugin_copies() if common.version_key(version) > common.version_key(common.VERSION)] if common.ME == common.INSTALLED else []
    if newer or not program.is_file():
        copies = [path for path in newer or [path for _, path in plugin_copies()] if (path.parents[1] / "scripts/setup.py").is_file()]
        if not copies:
            common.die("the pulsar plugin with the setup program is not installed for this account: "
                f"run `/plugin install pulsar@lucazzola` in {connectors.agent().name}")
        os.umask((common.PERSONS_UMASK or [0o022])[0])  # the other runner reads it at its own start
        os.execv(sys.executable, [sys.executable, str(copies[0]), "setup", *argv])
    import importlib.util
    spec = importlib.util.spec_from_file_location("pulsar_setup", program)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    sys.exit(module.main(argv))


def opens_tools(path):
    """Whether no session may read this place."""
    return bool(places.problem(path))
