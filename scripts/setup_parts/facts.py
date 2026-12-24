"""What the repository and this computer say by themselves: the checks, the setup command, the hosts, the folders to read."""
import json
import os
import re
import shlex
import shutil
import tomllib
from pathlib import Path

import compare
from pulsar_core import installing


CHECK = re.compile(r"\b(?:(?P<test>pytest|tox|nox|vitest|jest|cargo test|go test|make (?:test|check)|(?:npm|pnpm|yarn)(?: run)? test)"
                   r"|(?P<lint>ruff|flake8|eslint|cargo clippy|cargo fmt|go vet|make lint|(?:npm|pnpm|yarn)(?: run)? lint)"
                   r"|(?P<types>mypy|pyright|tsc|(?:npm|pnpm|yarn)(?: run)? (?:typecheck|type-check))"
                   r"|(?P<build>cargo build|go build|make build|(?:npm|pnpm|yarn)(?: run)? build))\b")
INSTALLS = re.compile(r"\b(pip3?|uv pip|uv tool|npm|pnpm|yarn|apt(-get)?|brew) (install|add|ci)\b")


def ci_commands(root):
    """(name, command, file) for each check command of the CI workflows. It reads `run:` lines, not
    the whole of YAML: what it misses, the skill or the person adds."""
    found = []
    for path in sorted((root / ".github/workflows").glob("*.y*ml")):
        if path.name == "pulsar-owner.yml":
            continue
        lines, i = path.read_text(errors="replace").splitlines(), 0
        while i < len(lines):
            match = re.match(r"^(\s*)(?:- +)?run:\s*(.*)$", lines[i])
            i += 1
            if not match:
                continue
            block = [match.group(2).strip()]
            if block[0][:1] in ("|", ">"):
                block = []
                while i < len(lines) and (not lines[i].strip() or len(lines[i]) - len(lines[i].lstrip()) > len(match.group(1))):
                    block.append(lines[i].strip())
                    i += 1
            for command in block:
                kind = CHECK.search(command)
                if kind and "${{" not in command and not command.endswith("\\") and not INSTALLS.search(command):
                    found.append((kind.lastgroup, command.strip("\"'") if command[:1] in "\"'" else command, path.name))
    return found


def named(commands):
    """Commands under the names test, test-2, lint...; the same command once."""
    out = {}
    for kind, command in commands:
        if command in out.values():
            continue
        names = [kind] + [f"{kind}-{n}" for n in range(2, 50)]
        out[next(n for n in names if n not in out)] = command
    return out


def ecosystem(root):
    """What the manifests say: the checks, the setup command, the hosts, and the folders to read."""
    checks, setups, hosts, reads, sources = [], [], [], [], []
    def text(*names):
        return "".join((root / name).read_text(errors="replace") for name in names if (root / name).is_file())
    def found(source, setup, its_hosts, its_checks):
        sources.append(source)
        setups.append(setup)
        hosts.extend(its_hosts)
        checks.extend(its_checks)
    project, needs = text("pyproject.toml"), text("requirements.txt", "requirements-dev.txt")
    before = ""  # what comes before a Python tool
    if project or needs or text("setup.py"):
        if text("uv.lock"):
            before, setup = "uv run ", "uv sync --locked"
            reads += [p for p in ("~/.local/share/uv/python",) if Path(p).expanduser().is_dir()]
        elif text("poetry.lock"):
            before, setup = "poetry run ", "poetry install"
        else:
            wants = [f"-r {n}" for n in ("requirements.txt", "requirements-dev.txt") if text(n)]
            if not wants or "[build-system]" in project:
                extra = next((e for e in ("dev", "test", "tests") if re.search(rf"(?m)^{e}\s*=", project)), "")
                wants.append(f"-e '.[{extra}]'" if extra else "-e .")
            tools = [t for t in ("pytest", "ruff") if t in project + needs or (t == "pytest" and (root / "tests").is_dir())]
            before = VENV
            setup = "python3 -m venv .venv && echo .venv >> .git/info/exclude && .venv/bin/pip install -q " + " ".join(wants + tools)
        found("the Python manifest", setup, ["pypi.org", "files.pythonhosted.org"], [])
        if "pytest" in project + needs or (root / "pytest.ini").is_file() or list(root.glob("tests/test_*.py")):
            checks.append(("test", before + "pytest -q"))
        if "ruff" in project + needs or (root / "ruff.toml").is_file():
            checks.append(("lint", before + "ruff check"))
    if text("package.json"):
        try:
            scripts = json.loads(text("package.json")).get("scripts", {})
        except ValueError:
            scripts = {}
        tool = "pnpm" if text("pnpm-lock.yaml") else "yarn" if text("yarn.lock") else "npm"
        setup = f"{tool} install --frozen-lockfile" if tool != "npm" else "npm ci" if text("package-lock.json") else "npm install"
        found("package.json", setup, ["registry.yarnpkg.com" if tool == "yarn" else "registry.npmjs.org"],
              [(kind, f"{tool} run {name}") for name, kind in (("test", "test"), ("lint", "lint"), ("typecheck", "types"), ("build", "build"))
               if name in scripts and "no test specified" not in scripts[name]])
    if text("Cargo.toml"):
        found("Cargo.toml", "cargo fetch", ["index.crates.io", "static.crates.io"], [("test", "cargo test")])
    if text("go.mod"):
        found("go.mod", "go mod download", ["proxy.golang.org", "sum.golang.org"], [("test", "go test ./..."), ("lint", "go vet ./...")])
    target = next((name for name in ("test", "check") if re.search(rf"(?m)^{name}:", text("Makefile"))), "")
    if target and not checks:
        checks.append(("test", f"make {target}"))
        sources.append("the Makefile")
    return {"checks": checks, "setup": " && ".join(setups), "hosts": hosts, "reads": reads,
            "venv": before == VENV, "source": " and ".join(sources)}


VENV = ".venv/bin/"
BUILTINS = {"cd", "test", "[", "export", "set", "true", "false", "echo", "source", ".", "(", "{", "!", "if", "for", "command"}
# Installed language versions under the home folder that a check only reads.
TOOL_HOMES = (".nvm", ".pyenv", ".rustup", ".volta", ".bun", ".deno", "miniconda3", "anaconda3")


def first_word(command):
    """The program a command starts, or "" when that cannot be read."""
    try:
        words = shlex.split(command)
    except ValueError:
        return ""
    words = [w for w in words if not re.fullmatch(r"[A-Za-z_]\w*=.*", w)]
    return "" if not words or words[0] in BUILTINS or "$" in words[0] else words[0]


def tool_in_home(tool):
    """Where a program lies, as `~/...`, when it is under the home folder; else ""."""
    path = shutil.which(tool) if tool and "/" not in tool else None
    home = str(Path.home())
    return "~" + path[len(home):] if path and path.startswith(home + "/") else ""


PROTECT = ("CODEOWNERS", ".github/CODEOWNERS", "pytest.ini", "tox.ini", "ruff.toml", ".ruff.toml", "mypy.ini", ".flake8",
           ".eslintrc.json", ".eslintrc.js", "eslint.config.js", "eslint.config.mjs", "jest.config.js", "vitest.config.ts",
           ".pre-commit-config.yaml", "clippy.toml", "rustfmt.toml", ".golangci.yml")


def constellations():
    """Name -> schedule of each shipped constellation; "" runs by hand only."""
    return {p.stem: tomllib.loads(p.read_text()).get("schedule", "")
            for p in sorted((compare.TEMPLATES / "pulsar/constellations").glob("*.toml"))}


def hidden_tools(answers):
    """The programs of the checks that the sandbox hides: their folder may not be opened."""
    if "~" not in answers["sandbox"]["deny_read"]:
        return []
    return sorted({where for c in answers["checks"].values() for where in [tool_in_home(first_word(c))]
                   if where and installing.opens_tools(os.path.dirname(where))})


def time_zone():
    link = os.path.realpath("/etc/localtime")
    return link.split("/zoneinfo/")[-1] if "/zoneinfo/" in link else "UTC"
