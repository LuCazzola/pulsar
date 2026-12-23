#!/usr/bin/env python3
"""Compare the plugin's templates with what a repository has installed, for `init` run on a
repository that is already set up. Prints one line per file with its state, and changes
nothing unless asked.

  compare.py [repo]                  the report
  compare.py [repo] --json           the same, for a program
  compare.py [repo] --diff <path>    the installed file against its template
  compare.py [repo] --apply <path>…  replace installed files with their templates
  compare.py [repo] --stamp          record the plugin version in the repository's marker file
  compare.py --record                (plugin maintenance) store this version's template hashes

States:
  same     the installed file is the template
  new      the template has it, the repository does not
  update   the installed file is the template of an earlier release: nobody changed it, replace it
  behind   the same, but it was left old at the last update and the template did not change since
  yours    you changed it, and the template did not change since: leave it
  changed  you changed it and the template changed too: read the diff, then decide
  taken    (a row) the template's new row has a number the repository gave to a rule of its own
  data     your own file, which no update touches: the template only starts it
  merge    a file the repository shares with other tools lacks a part the template has: add the part
A file made of keyed rows or keys (the rule table, config.toml) is yours as a whole; its rows
and keys are compared one by one instead.
"""
import argparse
import difflib
import hashlib
import json
import re
import stat
import subprocess
import sys
import tomllib
from pathlib import Path

PLUGIN = Path(__file__).resolve().parents[1]
TEMPLATES = PLUGIN / "templates"
LOCK = PLUGIN / "templates.lock.json"
sys.path.insert(0, str(PLUGIN))
from pulsar_core import files  # noqa: E402

# ---- what this plugin installs, and where ---------------------------------------------
MARKER = ".skills/pulsar/config.toml"           # holds `version = "<plugin version>"`
TREES = {"pulsar": ".skills/pulsar"}            # template folder -> installed folder
SINGLE = {"github/workflows/pulsar-owner.yml": ".github/workflows/pulsar-owner.yml"}   # template file -> installed file
BLOCKS = {"CLAUDE.section.md": ("CLAUDE.md", "## pulsar")}   # a section of a shared file, by its heading
HOOKS = {"claude/settings.json": ".claude/settings.json"}    # a shared JSON file: only pulsar's hooks are compared
ROWS = {"pulsar/RULES.md"}                      # tables compared row by row, by the number in the first cell
KEYS = {"pulsar/config.toml"}                   # TOML compared key by key
DATA = {"pulsar/SHOW.md"}                      # the repository's own content
# ---------------------------------------------------------------------------------------

ROW_ID = re.compile(r"^\|\s*`?([A-Za-z]+\d+|\d+)`?\s*\|")


def put(repo, path, content, mode=None):
    try:
        files.write_whole(path, content, mode, inside=repo)
    except files.Linked:
        sys.exit(f"compare: {path.relative_to(repo)} is a link, or lies in one, so nothing was written: put a plain file there")


def digest(data):
    return hashlib.sha256(data if isinstance(data, bytes) else data.encode()).hexdigest()[:16]


def plugin_version():
    """Of the plugin, or of the installed copy of the runner, which has these files and no plugin.json."""
    manifest = PLUGIN / ".claude-plugin/plugin.json"
    if manifest.is_file():
        return json.loads(manifest.read_text())["version"]
    return re.search(r'(?m)^VERSION = "([^"]+)"', (PLUGIN / "pulsar_core/__init__.py").read_text()).group(1)


def template_files():
    """Template path (from templates/) -> installed path (from the repository root)."""
    files = {template: target for template, target in SINGLE.items() if (TEMPLATES / template).is_file()}
    for tree, target in TREES.items():
        for path in sorted((TEMPLATES / tree).rglob("*")):
            if path.is_file() and "__pycache__" not in path.parts:
                rel = path.relative_to(TEMPLATES).as_posix()
                files[rel] = f"{target}/{path.relative_to(TEMPLATES / tree).as_posix()}"
    return files


def rows_of(text):
    """ID -> row, for a Markdown table whose first cell is an ID."""
    return {m.group(1): line.strip() for line in text.splitlines() if (m := ROW_ID.match(line))}


def flat(table, prefix=""):
    out = {}
    for key, value in table.items():
        if isinstance(value, dict):
            out.update(flat(value, f"{prefix}{key}."))
        else:
            out[f"{prefix}{key}"] = value
    return out


def snapshot():
    """The hashes of this version's templates: whole files, and each row of the row files."""
    files = {t: digest((TEMPLATES / t).read_bytes()) for t in list(template_files())}
    files.update({t: digest(block_of((TEMPLATES / t).read_text(), heading)) for t, (_, heading) in BLOCKS.items()})
    rows = {t: {i: digest(r) for i, r in rows_of((TEMPLATES / t).read_text()).items()} for t in sorted(ROWS)}
    return {"files": files, "rows": rows}


def load_lock():
    return json.loads(LOCK.read_text()) if LOCK.exists() else {}


def version_key(version):
    return [int(n) for n in re.findall(r"\d+", version)]


def since(lock, installed):
    """The releases before the recorded one, and the recorded one and later. With no version
    recorded, every release is in the second list."""
    versions = sorted(lock, key=version_key)
    # The numbers restarted once. A release from before is under `0.0.0-<its number>`. A number
    # used on both sides counts from the earlier one: more releases compared, none missed.
    start = next((v for v in (f"0.0.0-{installed}", installed) if v in lock), None)
    later = [v for v in versions if not start or version_key(v) >= version_key(start)]
    return [lock[v] for v in versions if v not in later], [lock[v] for v in later]


def past(releases, template, part="files"):
    """What this template was in each of these releases: its hash."""
    return [r[part][template] for r in releases if template in r.get(part, {})]


def installed_version(repo):
    try:
        return tomllib.loads((repo / MARKER).read_text()).get("version")
    except (OSError, tomllib.TOMLDecodeError):
        return None


def state_of(mine, now, earlier, older=()):
    """`mine` and `now` are hashes; `earlier` the hashes this template had in the recorded release
    and later, `older` the hashes it had before."""
    if mine is None:
        return "new"
    if mine == now:
        return "same"
    if mine in earlier:
        return "update"
    if mine in older:
        # Nobody changed it: it was left old at the last update. Offer it again only when the
        # template changed since then.
        return "update" if any(h != now for h in earlier) else "behind"
    return "changed" if any(h != now for h in earlier) else "yours"


def block_of(text, heading):
    """The section that starts at `heading`, up to the next heading of the same level."""
    lines = text.splitlines()
    if heading not in lines:
        return None
    start = lines.index(heading)
    level = heading.split(" ")[0]
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith(level + " ")), len(lines))
    return "\n".join(lines[start:end]).strip() + "\n"


def hooks_of(text):
    """(event, matcher, command) for each hook in a settings file."""
    try:
        events = json.loads(text).get("hooks", {})
    except ValueError:
        return set()
    return {(event, entry.get("matcher", ""), hook.get("command", ""))
            for event, entries in events.items() for entry in entries for hook in entry.get("hooks", [])}


def old_hook(command):
    """The guard's hook as it was before 0.3.17, for the present one."""
    return command.replace("python3 -I ", "python3 ", 1) if "hooks/guard.py" in command else ""


def report(repo):
    lock = load_lock()
    installed = installed_version(repo)
    older, releases = since(lock, installed)
    now = snapshot()
    out = {"installed": installed, "plugin": plugin_version(), "files": [], "rows": {}, "keys": {}}
    for template, target in template_files().items():
        path = repo / target
        earlier, before = (past(rs, template) for rs in (releases, older))
        if template in DATA:
            state = "data" if path.exists() else "new"
        elif template in ROWS | KEYS:
            state = "yours" if path.exists() else "new"
        else:
            state = state_of(digest(path.read_bytes()) if path.is_file() else None, now["files"][template], earlier, before)
        out["files"].append({"state": state, "path": target, "template": template})
        if template in ROWS and path.exists():
            mine, theirs = rows_of(path.read_text()), rows_of((TEMPLATES / template).read_text())
            rows = []
            for rid, row in theirs.items():
                earlier_rows, before_rows = ([r["rows"][template][rid] for r in rs if rid in r["rows"].get(template, {})]
                                             for rs in (releases, older))
                state = state_of(digest(mine[rid]) if rid in mine else None, digest(row), earlier_rows, before_rows)
                if state == "yours" and releases and rid not in releases[0]["rows"].get(template, {}):
                    state = "taken"  # the row is new in the template, and the repository gave its number to a rule of its own
                rows.append({"id": rid, "state": state})
            rows += [{"id": rid, "state": "yours"} for rid in mine if rid not in theirs]
            out["rows"][target] = rows
        if template in KEYS and path.exists():
            mine = flat(tomllib.loads(path.read_text()))
            theirs = flat(tomllib.loads((TEMPLATES / template).read_text()))
            out["keys"][target] = [key for key in theirs if key not in mine and key != "version"]
    for template, (target, heading) in BLOCKS.items():
        path = repo / target
        mine = block_of(path.read_text(), heading) if path.is_file() else None
        earlier, before = (past(rs, template) for rs in (releases, older))
        state = state_of(digest(mine) if mine else None, now["files"][template], earlier, before)
        out["files"].append({"state": state, "path": f"{target} (the section `{heading}`)", "template": template})
    out["hooks"] = {}
    for template, target in HOOKS.items():
        path = repo / target
        missing = sorted(hooks_of((TEMPLATES / template).read_text()) - (hooks_of(path.read_text()) if path.is_file() else set()))
        out["files"].append({"state": "merge" if missing else "same", "path": target, "template": template})
        if missing:
            have = hooks_of(path.read_text()) if path.is_file() else set()
            out["hooks"][target] = [{"event": e, "matcher": m, "command": c, **({"replaces": old_hook(c)} if (e, m, old_hook(c)) in have else {})} for e, m, c in missing]
    return out


def print_report(result):
    print(f"installed: {result['installed'] or 'no version recorded (set up before versions were recorded)'}"
          f"    plugin: {result['plugin']}")
    for entry in sorted(result["files"], key=lambda e: (e["state"] == "same", e["state"], e["path"])):
        print(f"{entry['state']:8} {entry['path']}")
    for target, rows in result["rows"].items():
        moved = [r for r in rows if r["state"] not in ("same", "yours")]
        if moved:
            print(f"\nrows of {target} (compare each with the template before you replace it):")
            for row in moved:
                print(f"  {row['state']:8} {row['id']}")
    for target, hooks in result.get("hooks", {}).items():
        print(f"\nhooks the template has and {target} lacks (add each; keep the file's other entries):")
        for hook in hooks:
            print(f"  {hook['event']}  matcher: {hook['matcher'] or '(none)'}\n    {hook['command']}"
                  + (f"\n    in place of: {hook['replaces']}" if hook.get("replaces") else ""))
    for target, keys in result["keys"].items():
        if keys:
            print(f"\nkeys the template has and {target} lacks:")
            for key in keys:
                print(f"  {key}")


def resolve(repo, name):
    """A template path for an installed path (or a template path) the user named."""
    files = template_files()
    for template, target in files.items():
        if name in (template, target) or (repo / target).resolve() == (repo / name).resolve():
            return template, repo / target
    if any(name in (template, target) for template, target in HOOKS.items()) or name in BLOCKS or name == "CLAUDE.md":
        sys.exit(f"compare: {name} is shared with other tools: edit the part the report names, do not replace the file")
    sys.exit(f"compare: no template installs {name}")


def stamp(repo):
    marker = repo / MARKER
    line = f'version = "{plugin_version()}"'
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


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("repo", nargs="?", default=".")
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--diff", metavar="PATH")
    parser.add_argument("--apply", nargs="+", metavar="PATH")
    parser.add_argument("--stamp", action="store_true")
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    repo = Path(args.repo).resolve()
    if args.record:
        lock = load_lock()
        version, now = plugin_version(), snapshot()
        tag = f"{PLUGIN.name}-v{version}"
        released = subprocess.run(["git", "-C", str(PLUGIN), "tag", "-l", tag], capture_output=True, text=True).stdout.strip()
        if released and lock.get(version) not in (None, now):
            sys.exit(f"compare: {version} is released (tag {tag}), and its hashes must stay those of the release. "
                     "Raise the version in plugin.json first, then record")
        lock[version] = now
        LOCK.write_text(json.dumps(dict(sorted(lock.items(), key=lambda kv: version_key(kv[0]))), indent=1) + "\n")
        return
    if not (repo / MARKER).exists():
        sys.exit(f"compare: {MARKER} not found in {repo}: nothing is installed here")
    if args.diff:
        template, path = resolve(repo, args.diff)
        mine = path.read_text().splitlines(keepends=True) if path.is_file() else []
        theirs = (TEMPLATES / template).read_text().splitlines(keepends=True)
        sys.stdout.writelines(difflib.unified_diff(mine, theirs, f"installed/{path.relative_to(repo)}", f"template/{template}"))
    elif args.apply:
        for name in args.apply:
            template, path = resolve(repo, name)
            if template in ROWS | KEYS | DATA and path.exists():
                sys.exit(f"compare: {path.relative_to(repo)} holds this repository's own content; edit it, do not replace it")
            put(repo, path, (TEMPLATES / template).read_bytes(), stat.S_IMODE((TEMPLATES / template).stat().st_mode))
            print(f"replaced {path.relative_to(repo)}")
    elif args.stamp:
        stamp(repo)
        print(f"{MARKER}: version = \"{plugin_version()}\"")
    elif args.json:
        print(json.dumps(report(repo), indent=1))
    else:
        print_report(report(repo))


if __name__ == "__main__":
    main()
