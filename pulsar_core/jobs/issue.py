"""The word about a job on its issue: it waits for the job, and it goes back to where it was when the job ended or needs a look."""
import datetime as dt

from .. import records, states
from ..bridge.plain import quiet

LINES, SIGNS = 15, 1500  # of the log, in the comment


def comment(hands, job, text):
    note = {"agent": "runner", "tag": f"job {job['id']}"}
    hands.api(f"/issues/{job['issue']}/comments", "POST", {"body": records.record_text(note, "", "", "", text, dt.datetime.now())})


def wait_for(hands, job):
    """The issue is blocked by the job, so no session takes it. `pulsar unblock` leaves such an issue alone."""
    now = [label["name"] for label in hands.api(f"/issues/{job['issue']}").get("labels", [])]
    job["was"] = next((state for state in ("changes-requested", "in-progress") if job["labels"].get(state, state) in now), "ready-for-agent")
    comment(hands, job, f"Blocked by job {job['id']}.\n\n\"{job['name']}\" takes about {job['hours']:g} hours. The runner puts this issue back when it ends.")
    states.move_issue(hands, job["labels"], job["issue"], "blocked")


def told(job):
    """What an agent needs to go on, from the job's record alone."""
    # Two spaces before each line of the log: none of them can look like a line that pulsar reads, such as `Blocked by`.
    lines = "\n".join(f"  {li}" for li in "\n".join(job["tail"].splitlines()[-LINES:])[-SIGNS:].replace("```", "'''").splitlines())
    note = quiet(job["note"])
    end = {"done": "The job is done.", "failed": f"The job failed: {note}.", "stopped": f"The job was stopped: {note}.", "lost": f"The job is lost: {note}. It is not started again by itself."}
    text = [end.get(job["state"], f"The job may be stuck: {note}. It still runs. Look at it, then stop it or leave it."), "",
            f"- **Name:** {job['name']}", f"- **Commit:** {job['sha'][:10]}", f"- **Place:** {job['place'] or 'none'}", f"- **Time:** {job['ran']:.1f} of {job['hours']:g} hours"]
    if job["files"]:
        text.append(f"- **Results:** {job['files']} files: `pulsar job result {job['id']}`")
    text += [f"- **Not brought:** {quiet(why)}" for why in job["missing"]]
    return "\n".join([*text, *(["", "The last lines of its log:", "", "```text", lines, "```"] if lines else [])])


def tell(hands, job):
    """Comment, and put the issue back into the queue when it still waits for this job."""
    now = [label["name"] for label in hands.api(f"/issues/{job['issue']}").get("labels", [])]
    if job["was"] and job["labels"].get("blocked", "blocked") in now:
        states.move_issue(hands, job["labels"], job["issue"], job["was"])
    comment(hands, job, told(job))
