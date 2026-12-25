---
name: pause
description: Pause or resume every pulsar agent of this repository.
argument-hint: "[resume]"
disable-model-invocation: true
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

From the repository's folder, run `pulsar pause`, or `pulsar resume` when the argument is `resume`. Argument: $ARGUMENTS

A pause stops new runs. A session that runs already finishes: say so. Then show `pulsar list` and `pulsar waiting`.

The agents' pull requests wait for the reviewer during a pause. With `[review] scope = "all"` the user's own wait too. `pulsar review <pr>` reviews one while the rest stays paused. `pulsar approve <pr>` is the owner's own approval, with no review. Name it, and run it only when the user asks for it in those words.
