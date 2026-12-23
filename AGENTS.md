# Design principles of pulsar

For each person and each coding agent that changes pulsar. They come before every other rule here. When a change breaks one, stop and ask the owner. `CLAUDE.md` has the names, the commands and the architecture; `docs/design.md` has the reasons.

1. **Software over text.** What has a structure, software enforces: a refusal, a schema, a fixed list, a hook, or data that the agent gets ready-made. Agents forget texts. Text is only for judgement and behaviour. Before you add a sentence to an agent's text, try to replace it with a check. When a check exists, shorten the text.
2. **Make the choice small.** Give an agent only what it can take, not everything and a rule. A refusal says how to do it right.
3. **Simple to install.** One command, good defaults, and few questions. Pulsar finds out what is on the computer, and asks only what it cannot find. A new feature adds no step by hand, or its pull request says why it must.
4. **The installer sets up, the skill teaches.** The installer is a program that needs no coding agent. A skill shows an agent how to use pulsar, and installs nothing.
5. **An agnostic core.** Coding agents and operating systems are small connectors. Pulsar reports what is available and configured, and offers only that. A connector that cannot hold a safety guarantee does not start.
6. **Pulsar gives the frame, the repository gives the content.** What to render, what to check and what to build belong to the repository's own files. No code or text of pulsar names a kind of project.
7. **Personal and narrow.** For one person, or a small team. No feature for a company. Nothing may slow a person's own work: pulsar asks nothing in a session that a person started, and only strangers wait.
8. **A request to a person gets a decision.** It gives enough context to answer it on the spot, and the effect of each choice. Pulsar refuses a vague one.
9. **Few words, clear screens.** A person sees at once what needs them. Show the constellations first, the agents one level down. Show a picture, a clip or a chart when it tells more than words.
10. **Secrets stay out of reach.** No session, page, log or commit gets a key that it does not need. The person's subscription pays for the sessions, never an API key.
11. **Proof, not a claim.** Each protection has a test that passes and one that refuses. Say what was not tried for real.
