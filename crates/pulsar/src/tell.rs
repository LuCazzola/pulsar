//! `pulsar tell` and `pulsar told`: a person's line to a squad about a task.
use base::repository::Clone;
use base::supervisor::Acted;
use base::{Computer, Result, fail, routines, told};
use github::data::Issue;
use github::{Gh, Policy};

/// `pulsar tell`: note the text, and say when the squad hears it.
pub fn tell(computer: &Computer, repo: &str, squad: &str, task: u64, text: &str) -> Result<()> {
    let id = note(computer, repo, squad, task, text)?;
    computer.tell(format!(
        "{id}: {squad} hears it about #{task} when its next session starts, or when a session that runs next reads or writes \
         on GitHub. `pulsar told --back {id}` takes it back"
    ));
    Ok(())
}

/// Note the text, after the squad is one of this computer and the task is an open one of a trusted person. The answer is
/// its id.
pub fn note(computer: &Computer, repo: &str, squad: &str, task: u64, text: &str) -> Result<String> {
    let repo = routines::named_or_here(computer, repo)?;
    let all = routines::of(computer, &repo);
    let mut squads: Vec<&str> = all.iter().filter_map(|one| one.constellation()).collect();
    squads.sort_unstable();
    let Some(team) = all.iter().find(|one| one.constellation() == Some(squad)) else {
        let there = if squads.is_empty() { "there is none".to_string() } else { format!("there is: {}", squads.join(", ")) };
        return fail(format!("`{}` is no squad of {repo} on this computer: {there}", base::text::plain_line(squad)));
    };
    let clone = Clone::open(computer, &repo, team.text("url"))?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let issue: Issue = gh.get(&format!("/issues/{task}"))?;
    if issue.pull_request.is_some() {
        return fail(format!("#{task} is a pull request: name the issue of the task"));
    }
    if !policy.trusts(issue.user.as_ref()) {
        return fail(format!("#{task} is by a person who is not trusted here, so it is no task"));
    }
    if issue.state != "open" {
        return fail(format!("#{task} is closed: open it again on GitHub, or name an open task"));
    }
    told::add(computer, &repo, squad, task, text)
}

/// List what holds, or take one back.
pub fn told(computer: &Computer, repo: &str, back: Option<&str>) -> Result<()> {
    let repo = routines::named_or_here(computer, repo)?;
    if let Some(id) = back {
        // An act of the supervisor that is no text: the page's list names them so.
        if !id.starts_with('t') {
            computer.tell(page::acted_back(computer, &repo, id)?);
            return Ok(());
        }
        let task = told::take_back(computer, &repo, id)?;
        computer.tell(told::taken_back(id, task));
        return Ok(());
    }
    close_the_closed(computer, &repo)?;
    let holding = told::holding(computer, &repo)?;
    let ordered: Vec<_> = Acted::of(computer, &repo)?.orders.into_iter().filter(|one| one.holds()).collect();
    if holding.is_empty() && ordered.is_empty() {
        computer.tell("no text holds");
    }
    for one in holding {
        let by = one.supervisor.map_or_else(String::new, |by| format!(" · from the supervisor, because: {}", by.why));
        computer.tell(format!("{} · {} · #{} · {}{by}", one.id, one.squad, one.task, one.text));
    }
    for one in ordered {
        let (task, first) = (one.task, one.first);
        computer.tell(format!("s{task}-{first} · #{task} waits for #{first} · from the supervisor, because: {}", one.why));
    }
    Ok(())
}

/// A text ends with its task. Where GitHub does not answer, it is listed still.
fn close_the_closed(computer: &Computer, repo: &str) -> Result<()> {
    let tasks: Vec<u64> = told::holding(computer, repo)?.iter().map(|one| one.task).collect();
    let all = routines::of(computer, repo);
    let Some(routine) = all.first().filter(|_| !tasks.is_empty()) else { return Ok(()) };
    let gh = Gh::at(&Clone::open(computer, repo, routine.text("url"))?.folder);
    let closed = |task: &u64| gh.get::<Issue>(&format!("/issues/{task}")).is_ok_and(|issue| issue.state == "closed");
    told::close(computer, repo, &tasks.into_iter().filter(closed).collect::<Vec<_>>())
}
