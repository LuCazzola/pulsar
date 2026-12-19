---
name: pause
description: Pause or resume every pulsar agent of this repository.
argument-hint: "[resume]"
disable-model-invocation: true
---

The repository name is the last part of `git remote get-url origin`, lower-case, without `.git`.

Run `pulsar pause <repo>`, or `pulsar resume <repo>` when the argument is `resume`. Argument: $ARGUMENTS

Pausing stops new runs from starting; a session already running finishes. Say so, and show `pulsar list`.
