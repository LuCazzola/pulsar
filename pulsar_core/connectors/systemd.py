"""The timer on Linux: user units of systemd. All that pulsar knows of systemd is here."""
import os
import re
import shutil
import subprocess
from pathlib import Path

from .base import ConnectorError, State, Timer

# A command that takes too much memory dies alone. Without the first, systemd ends the whole run with it.
MEMORY = ("OOMPolicy=continue", "MemoryMax=80%")


class Systemd(Timer):
    id = "systemd"
    name = "systemd"
    start_folders = ("~/.config/systemd", "~/.local/share/systemd")
    outlive_step = "run `loginctl enable-linger`"

    def __init__(self):
        self.units = Path(os.environ.get("PULSAR_UNIT_DIR") or Path.home() / ".config/systemd/user")
        self.live = os.environ.get("PULSAR_NO_SYSTEMCTL") != "1"  # off in tests: the files are written, nothing is told to systemd

    def _systemctl(self, *args, check=True):
        if not self.live:
            return None
        done = subprocess.run(["systemctl", "--user", *args], capture_output=True, text=True)
        if check and done.returncode != 0:
            raise ConnectorError(f"`systemctl --user {' '.join(args)}` failed: {done.stderr.strip()}")
        return done

    def state(self):
        if not self.live:
            return State(True, configured=True)
        if not shutil.which("systemctl"):
            return State(False, why_not="systemd is not on this computer", fix="Pulsar has no other timer yet")
        said = subprocess.run(["systemctl", "--version"], capture_output=True, text=True).stdout
        version = (re.findall(r"^systemd (\S+)", said) or [""])[0]
        if subprocess.run(["systemctl", "--user", "show-environment"], capture_output=True).returncode != 0:
            return State(True, version, why_not="systemd does not answer for your user", fix="Log in to this computer once, not through `su`")
        if not self.outlives_login():
            return State(True, version, why_not="timers stop when you log out", fix="Run: loginctl enable-linger")
        return State(True, version, configured=True)

    def schedule_problem(self, schedule):
        if schedule.startswith("-") or any(not c.isprintable() for c in schedule):  # an option, or more lines of the unit
            return f"{schedule!r} is not a systemd calendar expression: it is one line, and it starts with no `-`"
        done = subprocess.run(["systemd-analyze", "calendar", "--", schedule], capture_output=True, text=True)
        return "" if done.returncode == 0 else f"'{schedule}' is not a systemd calendar expression: {done.stderr.strip()}"

    def install(self, name, command, env, schedule, enabled=True, exact=False, hours=0):
        for text in (name, schedule, *map(str, command), *env, *env.values()):
            if any(ord(c) < 32 for c in text or ""):
                raise ConnectorError(f"the timer of {name!r} was not written: {text!r} has a control character")
        self.units.mkdir(parents=True, exist_ok=True)
        limit = f"TimeoutStartSec={hours}h\n" if hours else ""
        lines = "\n".join(f'Environment="{key}={value}"' for key, value in env.items())
        (self.units / f"pulsar-{name}.service").write_text(
            f"[Unit]\nDescription=pulsar routine {name}\n\n"
            f"[Service]\nType=oneshot\n{limit}" + "".join(f"{one}\n" for one in MEMORY) + f"{lines}\n"
            f"ExecStart={' '.join(map(str, command))}\n")
        timer = self.units / f"pulsar-{name}.timer"
        if not schedule:
            timer.unlink(missing_ok=True)
            self._systemctl("daemon-reload")
            return
        timer.write_text(
            f"[Unit]\nDescription=pulsar timer {name}\n\n"
            f"[Timer]\nOnCalendar={schedule}\n{'AccuracySec=5s' if exact else 'Persistent=true'}\n\n"
            f"[Install]\nWantedBy=timers.target\n")
        self._systemctl("daemon-reload")
        self._systemctl("enable" if enabled else "disable", "--now", timer.name)

    def remove(self, name):
        if self.has(name):
            self._systemctl("disable", "--now", f"pulsar-{name}.timer", check=False)
        for kind in ("timer", "service"):
            (self.units / f"pulsar-{name}.{kind}").unlink(missing_ok=True)
        self._systemctl("daemon-reload")

    def has(self, name):
        return (self.units / f"pulsar-{name}.timer").is_file()

    def current(self, name):
        unit = self.units / f"pulsar-{name}.service"
        return unit.is_file() and set(MEMORY) <= set(unit.read_text().splitlines())

    def next_start(self, name):
        done = self._systemctl("show", f"pulsar-{name}.timer", "-p", "NextElapseUSecRealtime", "--value", check=False)
        return done.stdout.strip() if done and done.returncode == 0 else ""

    def start_detached(self, name, command, env):
        """systemd puts its own variables in the place of `$NAME`, and a word can come from a title on GitHub."""
        command = [str(part) for part in command]
        if not self.live:
            subprocess.Popen(command, env={**os.environ, **env}, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL, start_new_session=True)
            return
        done = subprocess.run(["systemd-run", "--user", "--collect", "--quiet", f"--unit=pulsar-{name}",
                               *(f"--property={one}" for one in MEMORY),
                               *(f"--setenv={key}={value}" for key, value in env.items()),
                               *(part.replace("$", "$$") for part in command)], capture_output=True, text=True)
        if done.returncode != 0:
            raise ConnectorError(f"systemd did not start {name}: {done.stderr.strip()}")

    def outlives_login(self):
        if not self.live:
            return True
        done = subprocess.run(["loginctl", "show-user", os.environ.get("USER", ""), "-p", "Linger", "--value"],
                              capture_output=True, text=True) if shutil.which("loginctl") else None
        return bool(done) and done.stdout.strip() == "yes"

    def let_outlive_login(self):
        subprocess.run(["loginctl", "enable-linger"], capture_output=True)


CONNECTOR = Systemd()
