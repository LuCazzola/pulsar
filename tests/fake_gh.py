#!/usr/bin/env python3
"""A stand-in for `gh api`, for the tests: it asks tests/fake_github.py (PULSAR_GITHUB_API).
`{owner}/{repo}` is acme/demo."""
import json
import os
import sys
import urllib.error
import urllib.request

args = sys.argv[1:]
if args[:1] != ["api"]:
    sys.exit("fake gh: only `gh api`")
method = args[args.index("-X") + 1] if "-X" in args else "GET"
path = next(a for a in args[1:] if "/" in a).replace("{owner}/{repo}", "acme/demo")
body = sys.stdin.read().encode() if "--input" in args else None
request = urllib.request.Request(os.environ["PULSAR_GITHUB_API"] + "/" + path, method=method, data=body,
                                 headers={"Authorization": "Bearer ghs-owner"})
try:
    with urllib.request.urlopen(request) as answer:
        print(answer.read().decode())
except urllib.error.HTTPError as error:
    sys.exit(f"gh: {json.loads(error.read()).get('message')} (HTTP {error.code})")
