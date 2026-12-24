# What good is here

You build the program that other agents will run in, every night, while nobody watches. People trust it with their repositories and their keys. So each piece should be one that you are proud to hand over: fast, safe, and clear to the next reader.

The planner cuts tasks by these lines, the builder builds by them, and the reviewer sends back what breaks one, with the evidence. A milestone's limits come first.

- **Safe before all.** When a guard is in doubt, meets broken input or panics, it refuses. No setting and no error opens it.
- **Wrong states do not compile.** What was checked has a type of its own, such as a checked path or a trusted author. Nobody can pass the unchecked one by mistake.
- **One crate, one subject.** Its public part is small, and its first lines say what it is for. Another crate never needs to know how it works inside.
- **The core is agnostic.** What is particular to one coding agent, system or kind of box stays in its connector, so a new one adds a file and changes no core.
- **Fast, with a number.** A guard answers in 10 ms. A command that reads only this computer feels instant. Work on a hot path gives its time before and after.
- **Simple wins.** Take the smallest design that does the whole job. Join and simplify what Python spread out. Add no layer, option or crate for a need that may come.
- **No silent failure.** An error says what failed, where, and what to do next. Outside a test, no `unwrap` stands where input, a file or the network can fail.
- **Clear in one reading.** Names say what a thing is, and a comment says why. Somebody new finds the place for a change in a few minutes.
- **A pleasure to use.** Where the output is free, a person sees at once what needs them, and nothing else.
