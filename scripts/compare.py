#!/usr/bin/env python3
"""Compare what a repository has of pulsar with this version, for `init` run on a repository that is already set up.
Prints one line per file with its state, and changes nothing unless asked.

  compare.py [repo]                  the report
  compare.py [repo] --json           the same, for a program
  compare.py [repo] --diff <path>    the installed file against its template
  compare.py [repo] --apply <path>…  replace installed files with their templates
  compare.py [repo] --clean          take out what the program has itself now (from before 0.3.19), in this checkout
  compare.py [repo] --stamp          record the plugin version in the repository's config.toml
  compare.py --record                (plugin maintenance) add this version's hashes to templates.lock.json

States:
  same     the installed file is the template
  new      the template has it, the repository does not
  update   the installed file is one of an earlier release: nobody changed it, replace it
  changed  you changed it: read the diff, then decide
  yours    your own file, which no update replaces
  old      from before 0.3.19: the program has its own now, and a repository's is not used. `--clean` takes it out
"""
import argparse
import difflib
import json
import re
import stat
import sys
import tomllib
from pathlib import Path

PLUGIN = Path(__file__).resolve().parents[1]
TEMPLATES = PLUGIN / "templates"
LOCK = PLUGIN / "templates.lock.json"
sys.path.insert(0, str(PLUGIN))
sys.path.insert(1, str(PLUGIN / "scripts"))
from pulsar_core import VERSION, crossing, files  # noqa: E402

MARKER = ".skills/pulsar/config.toml"           # holds `version = "<plugin version>"`
RULES = ".skills/pulsar/RULES.md"
WORKFLOW = "github/workflows/pulsar-owner.yml"
FILES = {"pulsar/config.toml": MARKER, "PROJECT_RULES.md": RULES, WORKFLOW: f".{WORKFLOW}"}  # template -> installed file
OWN = {MARKER, RULES}                           # the repository's own content: a template only starts it
SECTION = ("CLAUDE.section.md", "CLAUDE.md", "## pulsar")   # a section of a shared file, by its heading


def put(repo, path, content, mode=None):
    try:
        files.write_whole(path, content, mode, inside=repo)
    except files.Linked:
        sys.exit(f"compare: {path.relative_to(repo)} is a link, or lies in one, so nothing was written: put a plain file there")


def flat(table, prefix=""):
    out = {}
    for key, value in table.items():
        if isinstance(value, dict):
            out.update(flat(value, f"{prefix}{key}."))
        else:
            out[f"{prefix}{key}"] = value
    return out


def installed_version(repo):
    try:
        return tomllib.loads((repo / MARKER).read_text()).get("version")
    except (OSError, tomllib.TOMLDecodeError):
        return None


def state_of(mine, template):
    """The state of a text against its template: `template` is its name in templates/."""
    if mine is None:
        return "new"
    if mine == (TEMPLATES / template).read_text():
        return "same"
    return "update" if crossing.untouched(template, mine) else "changed"


def block_of(text, heading):
    """The section that starts at `heading`, up to the next heading of the same level."""
    lines = text.splitlines()
    if heading not in lines:
        return None
    start = lines.index(heading)
    level = heading.split(" ")[0]
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith(level + " ")), len(lines))
    return "\n".join(lines[start:end]).strip() + "\n"


def text_of(path):
    return path.read_text() if path.is_file() else None


def report(repo):
    from setup_parts import cleanup
    out = {"installed": installed_version(repo), "plugin": VERSION, "files": [], "keys": []}
    for template, target in FILES.items():
        mine = text_of(repo / target)
        out["files"].append({"state": "yours" if target in OWN and mine is not None else state_of(mine, template), "path": target})
    template, target, heading = SECTION
    out["files"].append({"state": state_of(block_of(text_of(repo / target) or "", heading), template), "path": f"{target} (the section `{heading}`)"})
    out["files"] += [{"state": "old", "path": path} for path in cleanup.leftovers(repo)]
    mine, theirs = (flat(tomllib.loads(path.read_text())) for path in (repo / MARKER, TEMPLATES / "pulsar/config.toml"))
    out["keys"] = [key for key in theirs if key not in mine and key != "version"]
    return out


def print_report(result):
    print(f"installed: {result['installed'] or 'no version recorded'}    plugin: {result['plugin']}")
    for entry in sorted(result["files"], key=lambda e: (e["state"] == "same", e["state"], e["path"])):
        print(f"{entry['state']:8} {entry['path']}")
    if result["keys"]:
        print(f"\nkeys the template has and {MARKER} lacks:\n" + "\n".join(f"  {key}" for key in result["keys"]))


def resolve(repo, name):
    """A template path for an installed path (or a template path) the user named."""
    for template, target in FILES.items():
        if name in (template, target) or (repo / target).resolve() == (repo / name).resolve():
            return template, repo / target
    sys.exit(f"compare: {name} is shared with other tools: edit the part the report names, do not replace the file" if name == "CLAUDE.md"
             else f"compare: no template installs {name}")


def stamp(repo):
    marker = repo / MARKER
    line = f'version = "{VERSION}"'
    lines = marker.read_text().splitlines()
    for i, existing in enumerate(lines):
        if re.match(r"version\s*=", existing):
            lines[i] = line + existing[existing.index("#") - 2:] if "#" in existing else line
            break
        if existing.strip() and not existing.lstrip().startswith("#"):
            lines[i:i] = [line + "   # the plugin version that set up or last updated this repository", ""]
            break
    else:
        lines.append(line)
    put(repo, marker, "\n".join(lines) + "\n")


def record():
    """Add the hashes of this version's templates that a repository gets: the next version then knows an untouched one."""
    lock = json.loads(LOCK.read_text())
    for template in (WORKFLOW, SECTION[0]):
        lock["files"][template] = sorted({*lock["files"].get(template, []), crossing.mark((TEMPLATES / template).read_text())})
    LOCK.write_text(json.dumps(lock, indent=1) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("repo", nargs="?", default=".")
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--diff", metavar="PATH")
    parser.add_argument("--apply", nargs="+", metavar="PATH")
    parser.add_argument("--clean", action="store_true")
    parser.add_argument("--stamp", action="store_true")
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    repo = Path(args.repo).resolve()
    if args.record:
        return record()
    if not (repo / MARKER).exists():
        sys.exit(f"compare: {MARKER} not found in {repo}: nothing is installed here")
    if args.diff:
        template, path = resolve(repo, args.diff)
        mine, theirs = ((text_of(p) or "").splitlines(keepends=True) for p in (path, TEMPLATES / template))
        sys.stdout.writelines(difflib.unified_diff(mine, theirs, f"installed/{path.relative_to(repo)}", f"template/{template}"))
    elif args.apply:
        for name in args.apply:
            template, path = resolve(repo, name)
            if FILES[template] in OWN and path.exists():
                sys.exit(f"compare: {path.relative_to(repo)} holds this repository's own content; edit it, do not replace it")
            put(repo, path, (TEMPLATES / template).read_bytes(), stat.S_IMODE((TEMPLATES / template).stat().st_mode))
            print(f"replaced {path.relative_to(repo)}")
    elif args.clean:
        from setup_parts import cleanup
        print("\n".join(cleanup.clean(repo)) or "nothing to take out")
    elif args.stamp:
        stamp(repo)
        print(f"{MARKER}: version = \"{VERSION}\"")
    elif args.json:
        print(json.dumps(report(repo), indent=1))
    else:
        print_report(report(repo))


if __name__ == "__main__":
    main()
