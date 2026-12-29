# CLAUDE.md

@AGENTS.md

The principles above come first. This file has the commands and the rules for a change. Read [docs/design.md](docs/design.md) before you change anything: it has the reasons.

Pulsar is a program and a Claude Code plugin that make a repository advance on its own. It works alone. Its two neighbours, parallax (docs) and azimuth (rules and tickets), are in `LuCazzola/skills`. No plugin may depend on another. Everything here is written in English.

## Layout

```
crates/                     the program `pulsar`: one crate for each subject. docs/design.md says what each may import
tests/contract/             the outside suite: it tests any program that `PULSAR_BIN` names
tests/page/                 the control page alone
web/                        the control page: plain modules, no build. The program has it inside
skills/                     what a person or the model invokes
templates/pulsar/           the program's own guard texts, agents, constellations and methods. It has them inside
templates/ (the rest)       the files that go into a target repository
hooks/                      the plugin's own hooks
install.sh                  the one command that installs all
```

## Commands

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `cargo deny check`.
- `cargo run -q --example count -p pulsar` counts the lines of each crate. A test fails for a `pub` item or a dependency that nothing uses.
- `node --test tests/page/` tests the page alone: the sign-in, a question, a request, hostile data.
- `node tests/page/quick.mjs` runs the browser cases with a stand-in, where no Chrome starts. It needs Node alone. It is an earlier look: the CI's Chrome stays the proof.
- `node tests/page/suite.mjs` runs that, and the page together with the program. It needs Node, Cargo and Chrome, and fails when Chrome is missing or a case was skipped.
- `tests/contract/COVERAGE.md` names the cases of each command and of each lock. `tests/contract/tests/coverage.rs` fails when a line is missing.
- A case of the outside suite starts in a `World` of its own: a home, a repository, a GitHub and a coding agent. It never touches the person's files.
- `claude plugin validate .` validates the plugin. `claude --plugin-dir .` loads it.
- `PULSAR_HOME`, `PULSAR_CONFIG`, `PULSAR_UNIT_DIR` and `PULSAR_NO_SYSTEMCTL=1` keep the program away from the real state and timers.

## Rules for a change

**Where a thing goes**

- What a session reads of pulsar is in `templates/pulsar/`, and names another text as `{pulsar}/<file>`. Nothing that runs, and no right, model, time or limit, is read from a repository. A skill exists only for what a person invokes, or to force a behaviour of the model.
- All that is particular to one coding agent or system goes into its connector ([docs/connectors.md](docs/connectors.md)). A connector that lacks a guarantee does not start: add no weaker mode.
- Work states, check commands and development rules are azimuth's. Define none here.
- A rule about a role or a file goes into `crates/guard`, with a refused case. A rule that needs GitHub's answer or a memory of the session goes into its `session` module.
- A rule of WRITING.md that can be counted goes into `guard::writing`.
- A step of the setup is a gate in `crates/setup`. It measures the real state, and never notes that it was done. What an install needs also gets a line in the preflight and in `pulsar doctor`.

**The crates**

- One crate has one subject, and its `lib.rs` says which. No crate has `unsafe` code or an async runtime.
- Before you write a helper, look in `crates/base`. One thing has one place.
- A new crate from outside needs the owner's yes, and a line in `deny.toml`.
- What was checked has a type of its own, so that the mistake is impossible.
- Outside a test, no `unwrap` stands where input, a file or the network can fail.

**Safety**

- A guard fails closed in an agent session. A hook that ends with another code than 2 lets the call pass, so broken input and a panic end with 2.
- Pulsar never merges into the default branch, by any way. No session writes code on GitHub. A new act there is a request of `crates/desk`, with a refused attack. Give a session's token no more.
- The runner touches a folder that a session could write only through `WorkingCopy`.
- `guard::trust` alone decides who is trusted, from GitHub's author data.
- Never keep `gh` from its login with a `Read` deny rule: Claude Code adds those to the Bash sandbox. `login-guard` does it.
- A new request of the page needs a shape in `requests::shape`, and a test that refuses. It may not touch trust, the sandbox, protected files, accounts or tokens.
- A new kind of medium in `pulsar show` is checked in the session and after it. A test forges it.
- On the page, data becomes elements only through `h()` in `js/dom.js`, and a link goes through `safe()`.
- Only the owner changes a protected file, such as `tests/contract/attacks/` and `crates/guard/`. `[protect]` in `.skills/pulsar/config.toml` has the list.

**Behaviour**

- Nothing may slow a person's own session: no question, no approval, no confirmation.
- Nobody runs `sync` by hand, and nothing polls for it. Never add a step that a person must remember.
- No stop is silent.
- A place of a job and its limits come from the person's own files only. An option of `ssh`, `sbatch` or a box is never a value of an agent. A new kind of box gets hostile cases.
- What two computers must not do twice takes a lock. Never compare the clocks of two computers.

**Kept equal**

- `state.json` and the requests are one contract: change the page and the program together.
- The interview in `crates/talk/src/interview.md` and in `skills/milestone/SKILL.md` is the same text. A test compares them.
- The README, the docs and the skills name only commands and options that exist. `crates/pulsar/tests/texts.rs` checks it.
- A change of the owner's workflow or of `CLAUDE.section.md` adds its new hash to `templates.lock.json`.
- Update the model's full id in the agent files when a newer Opus ships.
- Text a person reads follows `templates/pulsar/WRITING.md`.

**A release**

- The version is in the `Cargo.toml` at the top. `cargo run -q --example changes -p pulsar` moves the entries of `changes/` into `CHANGELOG.md`.
- The owner opens `scripts/release-button.sh`, or runs `sh scripts/publish.sh <version> <key file>`. It sets the version in the other places, tags, seals and publishes to both repositories.

**The public site** is alone on the branch `gh-pages`: one static file and its `assets/`. A push publishes it. Look at it at phone, tablet and desktop width first. `assets/site-hero.png` is a picture of its top.

## pulsar

This repository is advanced by scheduled agents. `@.skills/pulsar/RULES.md` has the project's own rules for them. An agent's session gets the rest of its rules from the program that starts it.
