---
name: pause
description: Pause or resume every pulsar agent of this repository.
argument-hint: "[resume]"
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

From the repository's folder, run `pulsar pause`, or `pulsar resume` when the argument is `resume`. Argument: $ARGUMENTS

Pausing stops new runs from starting; a session already running finishes. Say so, and show `pulsar list`.
