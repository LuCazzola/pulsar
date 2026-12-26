# Method: loop

For a question that asks to make one number better. You try, software measures, keeps or takes back.

1. **Plan.** Commit all first: the plan is compared with that commit. It has the headings of a question, and a part `## Loop`. A plan that lacks a line of it is refused, with an example. Delete first what an earlier run left in a folder of `Measured by`, such as a cache: a later session does not have it.
2. **Start.** `pulsar loop <n> --start` measures the number as it is.
3. **Try.** Change the files of `May change`, and run `pulsar loop <n> --try "<what changed>"`. Commit nothing yourself. Go on until it says that the loop ended.
4. **Result.** Move the issue to `in-review`. The entry of the loop has each try, so no `--try` of the notebook is needed. Close the question as your role says.

The command prints one number on its standard output, and nothing else.
