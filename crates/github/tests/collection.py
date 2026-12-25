"""What the Python program says of the collected work on this computer: why not, or "". Then it does its work on GitHub."""
import json
import sys

sys.path.insert(0, sys.argv[1])
from pulsar_core import merging, repositories  # noqa: E402

target, head = sys.argv[2:]
base = repositories.base_clone("demo", "https://github.com/acme/demo.git")
try:
    why = merging.unvouched(base, target, head)
except Exception as fault:  # noqa: BLE001  (each fault of GitHub's answer is a no)
    why = f"fault: {fault}"
merging.open_collection_pulls("demo")
print("\n" + json.dumps(why))
