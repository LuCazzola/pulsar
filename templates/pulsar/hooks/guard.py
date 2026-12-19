#!/usr/bin/env python3
"""pulsar guard: a PreToolUse hook.

Blocks (exit 2):
  1. editing a protected file with a file-editing tool
  2. `git push` to the default branch, from a role that does not write code,
     or of a branch whose diff against the default branch touches a protected file
  3. GitHub API writes outside the session's role: merging and commit statuses
     are for `review`; closing a milestone is for `plan`; every other milestone
     write and all branch-protection writes are for the human

The runner sets PULSAR_CAN (code | review | plan) for agent sessions; it is
unset in interactive sessions. Set PULSAR_HUMAN=1 in the environment Claude
Code starts in to bypass the guard. The guard catches drift; the hard boundary
is branch protection on GitHub.
"""
import json
import os
import re
import subprocess
import sys

PROTECTED = (
    ".pulsar/RULES.md",
    ".pulsar/PROTOCOL.md",
    ".pulsar/hooks/",
    ".pulsar/agents/",
    ".claude/settings.json",
)
WRITE_METHOD = re.compile(r"(?:-X|--method)[\s=]*(POST|PUT|PATCH|DELETE)\b", re.I)
READ_METHOD = re.compile(r"(?:-X|--method)[\s=]*GET\b", re.I)
FIELD_FLAG = re.compile(r"(?:^|\s)(?:-f|-F|--field|--raw-field|--input)(?:\s|=)")


def is_protected(rel_path):
    rel_path = rel_path.replace(os.sep, "/")
    return any(
        rel_path == p or (p.endswith("/") and rel_path.startswith(p)) for p in PROTECTED
    )


def git(root, *args):
    result = subprocess.run(
        ["git", "-C", root, *args], capture_output=True, text=True, check=False
    )
    return result.stdout.strip() if result.returncode == 0 else ""


def default_branch(root):
    ref = git(root, "symbolic-ref", "--short", "refs/remotes/origin/HEAD")
    return ref.split("/", 1)[1] if "/" in ref else "main"


def block(reason):
    print(f"pulsar guard: {reason}", file=sys.stderr)
    sys.exit(2)


def check_edit(root, tool_input):
    path = tool_input.get("file_path") or tool_input.get("notebook_path") or ""
    if not path:
        return
    rel = os.path.relpath(os.path.realpath(os.path.join(root, path)), os.path.realpath(root))
    if is_protected(rel):
        block(f"{rel} is a protected file (see .pulsar/RULES.md).")


def check_push(root, command, can):
    if not re.search(r"\bgit\b[^|;&]*\bpush\b", command):
        return
    if can and can != "code":
        block(f"a '{can}' session does not push code.")
    base = default_branch(root)
    current = git(root, "rev-parse", "--abbrev-ref", "HEAD")
    push_args = re.split(r"\bpush\b", command, maxsplit=1)[1]
    push_args = re.split(r"[|;&]", push_args, maxsplit=1)[0].split()
    refspecs = [a for a in push_args if not a.startswith("-")][1:]  # drop the remote
    targets = [r.split(":")[-1].lstrip("+") for r in refspecs] or [current]
    targets = [t.replace("refs/heads/", "") for t in targets]
    if base in targets or "HEAD" in targets and current == base:
        block(f"pushing to the default branch '{base}' is not allowed; open a pull request.")
    changed = git(root, "diff", "--name-only", f"origin/{base}...HEAD").splitlines()
    touched = [f for f in changed if is_protected(f)]
    if touched:
        block("this branch changes protected files: " + ", ".join(touched))


def check_github(command, can):
    for part in re.split(r"[|;&\n]+", command):
        if re.search(r"\bgh\s+pr\s+merge\b", part) and can != "review":
            block("only the reviewer merges pull requests.")
        if not re.search(r"\bgh\s+api\b", part):
            continue
        is_write = bool(WRITE_METHOD.search(part)) or (
            bool(FIELD_FLAG.search(part)) and not READ_METHOD.search(part)
        )
        if not is_write:
            continue
        if re.search(r"/protection\b|/rulesets\b", part):
            block("branch protection is changed by the human only.")
        if re.search(r"/pulls/\d+/merge\b|/statuses/", part) and can != "review":
            block("only the reviewer merges pull requests and posts commit statuses.")
        if re.search(r"/milestones\b", part):
            closing = (
                can == "plan"
                and "state=closed" in part
                and not re.search(r"\b(title|description|due_on)=", part)
            )
            if not closing:
                block("milestones belong to the human; the planner may only close a finished one.")


def main():
    if os.environ.get("PULSAR_HUMAN") == "1":
        return
    try:
        event = json.load(sys.stdin)
    except ValueError:
        return
    root = os.environ.get("CLAUDE_PROJECT_DIR") or event.get("cwd") or os.getcwd()
    can = os.environ.get("PULSAR_CAN", "")
    tool_input = event.get("tool_input") or {}
    if event.get("tool_name") == "Bash":
        command = tool_input.get("command", "")
        check_push(root, command, can)
        check_github(command, can)
    else:
        check_edit(root, tool_input)


if __name__ == "__main__":
    main()
