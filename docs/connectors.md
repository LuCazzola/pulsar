# How to write a connector

A connector is the code that knows one coding agent, or one system's timer. Pulsar ships two: Claude Code (`crates/session/src/claude_code.rs`) and systemd (`crates/base/src/systemd.rs`). The program is one file, so a connector is compiled in.

## A coding agent

1. Add `crates/session/src/<name>.rs`, with a type that implements the trait `CodingAgent` of `agent.rs`. Copy the shape of `claude_code.rs`. The trait says what each method gives back.
2. Add the module in `lib.rs`, and the type to `agent::all()`. The first of that list is the usual one.
3. Write in `holds` only what software holds on every session, each as a `Guarantee`:

| Guarantee | It holds when |
|---|---|
| `Sandbox` | Commands run in a sandbox that hides and write-protects the paths of the `Policy`. No sandbox means no session. |
| `Network` | Commands reach the listed hosts only, and no socket of the computer. No tool of the session goes around the list. |
| `Guards` | Each `Guard` of the `Policy` runs before the tool call, and its refusal stops the call. A tool that the connector does not know has the kind `Other`, and no session runs it. A guard that breaks, or that is gone, stops it too. |
| `Subscription` | The session runs on the person's plan. No key for API billing reaches it. |

Only a `Fit` starts a session, and `Fit::of` refuses an agent that lacks one. It names each missing one. There is no weaker mode.

What to know:

- **`state` measures two things.** *Installed*: the program is there. *Configured*: it has a login on a plan, and its sandbox works. When one is missing, the `State` says which, and gives one step to repair it.
- **Do not guess.** What only a paid call could tell is not claimed.
- **`run` waits for the end** and turns the program's answer into an `End`. A session that was cut, or that reached the usage limit, is told as such. `Spent::until` is the moment when the limit ends, when the message says it. Read it only from a whole message of the program, and never from words that a session wrote. The core keeps it, and refuses one that is past or more than 8 days ahead.
- **A session with `reads_only`** has tools that read and search files, and no other. No settings file, plugin or MCP server adds one. The milestone talk of the control page needs it.
- **A guard gets the call in your agent's own format.** Add a module beside `crates/guard/src/claude_code.rs`: it reads that format into the `Asked` of `call.rs`.
- **A session takes no settings from the repository**: no hook, variable or MCP server that lies there. The guards come from the `Policy` alone.
- **`instruction_files` and `skill_files`** say where a project keeps its words for your agent. The program names those files in the prompt.
- **`shared_temp` and `own_files`** say which temp folders to hide, and what the session still reads.
- **`tells_cost`** says whether your agent reports what a session cost. When it does not, no run and no interview starts in a repository with a `[budget]`.
- **`cost_usd` can be `None`** also when it does, for a cut session. With a `[budget]`, such a session counts at the highest cost that its agent had here. With no cost known at all, no more sessions start until midnight.
- **No secret** in a result, a message or an account's name.

## A timer

There is no trait yet: `Computer` holds a `Systemd` value. A second system needs the trait first, with what `Systemd` gives. Schedules stay in the form that the files use today, such as `*-*-* 01:00:00 Europe/Rome`: the connector translates.

## Test it

There is no shared test that a new connector joins. Write one test for each guarantee, against a stand-in for the program. These are the ones of Claude Code:

| Guarantee | Test |
|---|---|
| all four | `an_agent_that_lacks_a_guarantee_starts_no_session` in `crates/session/tests/start.rs` |
| `Sandbox`, `Network` | `claude_code_gets_the_same_start_as_from_the_version_before` in the same file, and `settings_that_leave_the_plan_or_the_sandbox_are_named` in `claude_code.rs` |
| `Guards` | `crates/guard/src` has the tests of each guard. `tests/contract/attacks/guards.rs` tries them from outside |
| `Subscription` | `no_key_and_no_login_of_the_person_reaches_claude_code` in `start.rs` |

Then run a real session: `pulsar verify` in a repository, then one pass. Only after that, say that pulsar supports it.

## What works with Claude Code only

A second coding agent is not a matter of one file yet. These parts know Claude Code:

| Part | Where | Without it |
|---|---|---|
| The settings `harness`, `model` and `effort` | `crates/base` (`set.rs`, `local.rs`, `sync.rs`) | Only `claude-code` is taken. |
| The account of a repository, and the plugin | `crates/base/src/claude_code.rs` | `pulsar update` looks for Claude Code's plugin. |
| The skills (`/pulsar:init`, `/pulsar:milestone`, …) | `skills/` | The commands do the work: `pulsar setup`, `pulsar page`, `pulsar milestone`. |
| The plugin's own hooks | `hooks/hooks.json` | No question before `pulsar setup apply` in a session, no note about an old program. |
