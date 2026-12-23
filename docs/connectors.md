# How to write a connector

A connector is one Python file in `pulsar_core/connectors/`. It is the only place that knows a coding agent or a system's timer. The runner finds the file by itself: **no list to change, and no change in the core.** A test fails when the core, the bridge or the page names a coding agent.

Shipped today: `claude_code.py` (Claude Code) and `systemd.py` (Linux).

## A coding agent

1. Copy the shape of `claude_code.py`. Make a subclass of `Agent` from `base.py`, and end the file with `CONNECTOR = <your class>()`.
2. Fill in every method that raises `NotImplementedError`. `base.py` says what each one gives back.
3. Write in `holds` only what software holds on every session:

| Guarantee | It holds when |
|---|---|
| `sandbox` | Commands run in a sandbox that hides and write-protects the paths of the `Policy`. No sandbox means no session. |
| `network` | Commands reach the listed hosts only, and no socket of the computer. No tool of the session goes around the list. |
| `guards` | Each guard of the `Policy` runs before the tool call, and its refusal stops the call. A tool that the connector does not know has the kind `other`, and no session runs it. A guard that breaks, or that is gone, stops it too. |
| `subscription` | The session runs on the person's plan. No key for API billing reaches it. |

An agent whose connector lacks one of these does not start. The runner names the missing one. There is no weaker mode.

What to know:

- **`state` measures two things.** *Installed*: the program is there. *Configured*: it has a login on a plan, and its sandbox works. When one is missing, `why_not` says which, and `fix` gives one step.
- **Do not guess.** What only a paid call could tell goes into `unchecked`, and the model's third value is `False`.
- **`run` waits for the end** and turns the program's answer into a `Result`. A session that was cut, or that reached the usage limit, is told as such.
- **A session with `read_only`** has tools that read and search files, and no other. No settings file, plugin or MCP server adds one. The milestone talk of the control page needs it.
- **A guard gets the call in your agent's own format.** `read_call` turns it into pulsar's words, and `refuse` answers as your agent expects it.
- **`started_commands`** names what a repository makes your agent start outside its sandbox, such as hooks, but not the lines that pulsar ships. It writes the top of the repository as `TOP`. `hooks.py` judges each line, and a run does not start when an agent may change what one starts. A file that your connector cannot read gives a line that says so, and that line is refused. `folders` names your `started_folders` that lie lower in the repository: look in those too.
- **`shared_temp` and `own_files`** say which temp folders to hide, and what the session still reads.
- **`tells_cost = False`** is allowed. A repository with a `[budget]` then refuses this agent.
- **No secret** in a result, a message or an account's name.

## A timer

Make a subclass of `Timer`. Schedules stay in the form that the files use today, such as `*-*-* 01:00:00 Europe/Rome`: the connector translates. Then name the system in `timer()` in `__init__.py`.

## Test it

1. Add a stand-in for the program, as `tests/fake_agent_program.py` does it.
2. Add a class with `Conformance` in `tests/test_connectors.py`. It gives `id`, the name of the billing key, the text of the usage limit, `log_in`, `log_out`, `sandbox_on` and `hosts`. `FakeAgent` there is an example of 20 lines.
3. Run `python3 tests/test_connectors.py`. `test_rule_sandbox`, `test_rule_network`, `test_rule_guards` and `test_rule_subscription` hold the four guarantees. A connector that ships with no such class fails the tests.
4. Run a real session: `pulsar verify` in a repository, then one pass. Only after that, say that pulsar supports it.

`tests/fake_agent.py` is a whole connector for an agent that does not exist. The tests copy it into the folder. It runs a planner, a builder and a reviewer with no Claude Code on the computer.

## What works with Claude Code only

A second coding agent runs constellations today. These parts still need work for it:

| Part | Where | Without it |
|---|---|---|
| The skills (`/pulsar:init`, `/pulsar:milestone`, …) | `skills/` | The commands do the work: `pulsar setup`, `pulsar page`, `pulsar milestone`. |
| The plugin's own hooks | `hooks/hooks.json` | No question before `pulsar setup apply` in a session, no note about an old runner. |
| The repository's guard, in the format of Claude Code's hooks | `templates/pulsar/hooks/guard.py` | It holds the roles, so an agent of another kind needs a way to call it. `repository_guard` must check that it is there. |
| The settings that load that guard | `templates/claude/settings.json` | As above. |
| `pulsar setup` | `scripts/setup.py` writes those files and asks for the default agent's login | Set the repository up with Claude Code, then `pulsar set <constellation>.<agent>.harness`. |
