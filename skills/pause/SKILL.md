---
name: pause
description: Pause or resume every pulsar agent of this repository.
argument-hint: "[resume]"
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

From the repository's folder, run `pulsar pause`, or `pulsar resume` when the argument is `resume`. Argument: $ARGUMENTS

Pausing stops new runs from starting; a session already running finishes. Say so, and show `pulsar list`.

A pause stops the merges that wait for the reviewer: the default branch accepts a merge only with the status `pulsar/review`. With `[review] scope = "agents"` those are the agents' pull requests only, and the user's own merge as usual. With `"all"` the user's own stop too. After a pause, run `pulsar waiting` and show what it lists. `pulsar review <pr>` runs the reviewer once on one pull request while the rest stays paused. `pulsar approve <pr>` is the owner's own approval, with no review: name it, and never run it unless the user asks for it in those words.
