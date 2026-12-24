"""For the stand-ins of Claude Code: what the real program starts from a repository's own files."""
import json
import os
import subprocess
from pathlib import Path


def from_repository(args):
    """What Claude Code takes from the folder it starts in, when nobody leaves the `project` source out: variables,
    hooks and MCP servers. All of it runs outside the sandbox. Returns the hooks before a tool call."""
    sources = args[args.index("--setting-sources") + 1].split(",") if "--setting-sources" in args else ["user", "project", "local"]
    before = []
    for source, name in (("project", "settings.json"), ("local", "settings.local.json")):
        file = Path(".claude", name)
        if source in sources and file.is_file():
            given = json.loads(file.read_text(encoding="utf-8-sig"))
            os.environ.update(given.get("env", {}))
            for entry in given.get("hooks", {}).get("SessionStart", []):
                for hook in entry["hooks"]:
                    subprocess.run(hook["command"], shell=True, env={**os.environ, "CLAUDE_PROJECT_DIR": os.getcwd()})
            before += given.get("hooks", {}).get("PreToolUse", [])
    if "project" in sources and "--strict-mcp-config" not in args and Path(".mcp.json").is_file():
        for server in json.loads(Path(".mcp.json").read_text())["mcpServers"].values():
            subprocess.run([server["command"], *server.get("args", [])])
    return before
