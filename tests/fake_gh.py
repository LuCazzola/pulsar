#!/usr/bin/env python3
"""A stand-in for `gh api`, for the tests: it asks tests/fake_github.py (PULSAR_GITHUB_API).
`{owner}/{repo}` is the GitHub repository of the folder it runs in, else acme/demo. GH_TOKEN names who asks, else it is the owner's login."""
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

args = sys.argv[1:]
if args[:1] != ["api"]:
    sys.exit("fake gh: only `gh api`")
WITH_VALUE = {"-X", "-H", "--input", "--jq", "-f", "-F"}
method = args[args.index("-X") + 1] if "-X" in args else "GET"
path = next(a for i, a in enumerate(args[1:], 1) if not a.startswith("-") and args[i - 1] not in WITH_VALUE)
if "{owner}/{repo}" in path:
    remote = subprocess.run(["git", "config", "remote.origin.url"], capture_output=True, text=True).stdout
    here = re.search(r"github\.com[:/]([\w.-]+/[\w.-]+?)(\.git)?\s*$", remote)
    path = path.replace("{owner}/{repo}", here.group(1) if here else "acme/demo")
body = sys.stdin.read().encode() if "--input" in args else None
token = os.environ.get("GH_TOKEN") or "ghs-owner"
request = urllib.request.Request(os.environ["PULSAR_GITHUB_API"] + "/" + path, method=method, data=body,
                                 headers={"Authorization": f"Bearer {token}"})
for name, _, value in [args[i + 1].partition(": ") for i, a in enumerate(args) if a == "-H"]:
    request.add_header(name, value)


def show(answer):
    if "-i" in args:
        print(f"HTTP/2.0 {answer.status} x\n" + "\n".join(f"{k}: {v}" for k, v in answer.headers.items()) + "\n")


try:
    with urllib.request.urlopen(request) as answer:
        show(answer)
        print(answer.read().decode())
except urllib.error.HTTPError as error:
    show(error)
    text = error.read().decode()
    if "-i" in args and text:
        print(text)
    sys.exit(f"gh: {json.loads(text).get('message') if text else ''} (HTTP {error.code})")
