# How to write a connector

A connector is one Python file in `pulsar_core/connectors/`. It is the only place that knows a coding agent or a system's timer. The runner finds the file by itself: no list to change.

Shipped today: `claude_code.py` (Claude Code) and `systemd.py` (Linux).

## A coding agent

1. Copy the shape of `claude_code.py`. Make a subclass of `Agent` from `base.py`, and end the file with `CONNECTOR = <your class>()`.
2. Fill in every method that raises `NotImplementedError`. `base.py` says what each one gives back.
3. Write in `holds` only what software holds on every session:

| Guarantee | It holds when |
|---|---|
| `sandbox` | Commands run in a sandbox that hides and write-protects the paths of the `Policy`. No sandbox means no session. |
| `network` | Commands reach the listed hosts only. |
| `guards` | Each guard of the `Policy` runs before the tool call, and its refusal stops the call. A guard that does not run stops it too. |
| `subscription` | The session runs on the person's plan. No key for API billing reaches it. |

An agent whose connector lacks one of these does not start. The runner names the missing one. There is no weaker mode.

What to know:

- **`state` measures two things.** *Installed*: the program is there. *Configured*: it has a login on a plan, and its sandbox works. When one is missing, `why_not` says which, and `fix` gives one step.
- **Do not guess.** What only a paid call could tell goes into `unchecked`, and the model's third value is `False`.
- **`run` waits for the end** and turns the program's answer into a `Result`. A session that was cut, or that reached the usage limit, is told as such.
- **A session with `read_only`** has tools that read and search files, and no other. No settings file, plugin or MCP server adds one. The milestone talk of the control page needs it.
- **A guard gets the call in your agent's own format.** `read_call` turns it into pulsar's words, and `refuse` answers as your agent expects it.
- **`tells_cost = False`** is allowed. A repository with a `[budget]` then refuses this agent.
- **No secret** in a result, a message or an account's name.

## A timer

Make a subclass of `Timer`. Schedules stay in the form that the files use today, such as `*-*-* 01:00:00 Europe/Rome`: the connector translates. Then name the system in `timer()` in `__init__.py`.

## Test it

1. Add a stand-in for the program, as `tests/fake_agent_program.py` does it.
2. Add a class with `Conformance` in `tests/test_connectors.py`. `tests/fake_agent.py` is a complete example that passes.
3. Run `python3 tests/test_connectors.py`.
4. Run a real session: `pulsar verify` in a repository, then one pass. Only after that, say that pulsar supports it.

A repository's own guard hook (`templates/pulsar/hooks/guard.py`) is written for Claude Code's format. Another agent needs a way to call it, and `repository_guard` to check that it is there.
