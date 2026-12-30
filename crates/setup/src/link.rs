//! The whole link of a repository: the plan, the person's yes, the first commit, the gates, the control page and the last
//! steps. It prints nothing and reads no terminal: what it asks is a [`Question`], and what happens is a [`Step`]. The caller
//! answers and shows both.
use std::path::Path;

use base::computer::{PersonsUmask, in_session_of_an_agent};
use base::ordered::{Json, Ordered};
use base::programs::{command, end_of};
use base::text::plain_line;
use base::{Computer, Fault, Result, claude_code, fail, files, trouble};
use page::connect;
use session::agent;

use crate::accept;
use crate::gates::{self, Person, Question, Reply, Setup, State, Step};
use crate::plan::{self, Number};
use crate::project::Project;

/// What a link starts from. What belongs to the process is the caller's.
pub struct Start<'a> {
    /// A folder of the repository.
    pub folder: &'a Path,
    /// The number of the plan that the caller showed, to be asked about.
    pub plan: Option<&'a str>,
    /// Without an accepted plan and without a number: whether to make a plan here and ask about it.
    pub may_propose: bool,
    /// Whether to offer the tools and the login first, without which there is no plan.
    pub prepare: bool,
    /// The rights that the person's own programs give a file.
    pub umask: PersonsUmask,
    /// The pulsar program that runs, which the runner on this computer is compared with.
    pub myself: &'a Path,
}

/// The states of the gates, in their order.
pub type States = Vec<(&'static str, State)>;

/// A link would write in the folders that pulsar keeps for itself, where the guards and the accepted settings are.
pub fn refuse_pulsars_own(computer: &Computer, folder: &Path) -> Result<()> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let folder = real(folder);
    if [&computer.config, &computer.state].into_iter().any(|own| folder.starts_with(real(own))) {
        return fail(format!("{} is a folder of pulsar itself, and no project: run this in your project", folder.display()));
    }
    Ok(())
}

/// Link the repository of `start.folder`, as far as it goes now. A second call goes on where this one stopped.
pub fn link(computer: &Computer, start: &Start, person: &dyn Person) -> Result<States> {
    if in_session_of_an_agent() {
        return fail(crate::OWNERS);
    }
    refuse_pulsars_own(computer, start.folder)?;
    computer.keep_private();
    // Each is there, and closed to others, before a gate lends the person's umask to a part of this setup.
    for folder in [&computer.state, &computer.config] {
        std::fs::create_dir_all(folder).map_err(|error| Fault::at(folder, error))?;
    }
    let person = Heard { computer, person };
    computer.listening(|| {
        let states = linked(computer, start, &person);
        person.pass_on();
        states
    })
}

/// The caller, which also gets each line that a part under the link has for the person, before the next step or question.
struct Heard<'a> {
    computer: &'a Computer,
    person: &'a dyn Person,
}

impl Heard<'_> {
    fn pass_on(&self) {
        for said in self.computer.heard() {
            let step = Step::Said { line: gates::plain(&said.line), fault: said.fault };
            self.computer.aloud(|| self.person.tell(&step));
        }
    }
}

impl Person for Heard<'_> {
    fn ask(&self, question: Question) -> Result<Reply> {
        self.pass_on();
        self.computer.aloud(|| self.person.ask(question))
    }

    fn tell(&self, step: &Step) {
        self.pass_on();
        self.computer.aloud(|| self.person.tell(step));
    }

    fn waits(&self) -> bool {
        self.pass_on();
        self.computer.aloud(|| self.person.waits())
    }
}

fn linked(computer: &Computer, start: &Start, person: &dyn Person) -> Result<States> {
    let folder = start.folder;
    if start.prepare {
        gates::prepare(person);
    }
    let of = || -> Result<Project> {
        let mut project = Project::of(computer, folder)?;
        project.myself = start.myself.to_path_buf();
        Ok(project)
    };
    let mut project = of()?;
    refuse_pulsars_own(computer, project.root())?;
    let Some(_lock) = files::lock(computer, &format!("setup-{}", project.repo), false)? else {
        return fail("another `pulsar setup` runs for this repository now");
    };
    let yes = |number: &Number, asked: &accept::Asked| match person.ask(Question::Plan { number, plan: asked })? {
        Reply::Yes => Ok(()),
        Reply::No | Reply::Unasked => fail("nothing changed"),
    };
    match start.plan {
        Some(plan) => {
            let Some(number) = Number::of(plan) else {
                return fail(format!("there is no plan {} here: run `pulsar setup plan`", plain_line(plan)));
            };
            accept::accept(&project, &number, |asked| yes(&number, asked))?;
        }
        None if !accept::accepted(computer, &project.repo)? => {
            if !start.may_propose {
                return fail("no plan was accepted here. Run `pulsar setup plan`: it prints the changes and the next command");
            }
            let number = plan::make(&project, &Json::Object(Ordered::default()))?.number;
            accept::accept(&project, &number, |asked| yes(&number, asked))?;
        }
        None => {}
    }
    if start.umask.lend(|| accept::first_commit(&project))? {
        project = of()?;
    }
    project.refuse_what_it_cannot_hold()?;
    let repo = project.repo.clone();
    let mut setup = Setup::new(project, start.umask)?;
    let states = gates::walk(&mut setup, person, true);
    let passed = states.iter().all(|(_, state)| *state == State::Pass);
    // Passed also with no session, such as when the settings are those of an earlier proof again.
    if states.iter().any(|(name, state)| *name == "verify" && *state == State::Pass) {
        trouble::note(computer, &repo, gates::TROUBLE, "", None)?;
    }
    // Asked here when no gate had to ask: nobody was told that they can go.
    let wants_page = if passed { setup.ask_last(person)? } else { setup.wants_page() };
    if passed || !trouble::under(computer, &repo, gates::TROUBLE).is_empty() {
        connect_page(computer, folder, &repo, wants_page, person);
    }
    person.tell(&end(&states));
    if passed {
        last_steps(computer, &repo, person)?;
    }
    Ok(states)
}

/// How the gates ended, as a step.
pub fn end(states: &[(&'static str, State)]) -> Step {
    let named = |wanted: State| states.iter().filter(|(_, state)| *state == wanted).map(|(name, _)| *name).collect::<Vec<_>>();
    Step::End {
        passed: named(State::Pass).len(),
        of: states.len(),
        yours: named(State::You),
        failed: states.iter().any(|(_, state)| *state == State::Fail),
    }
}

/// The state repository of the control page of this computer, "" when it has no page.
pub(crate) fn state_repo(computer: &Computer) -> String {
    connect::after_connect(computer).map(|setup| setup.state_repo().to_string()).unwrap_or_default()
}

pub(crate) fn new_state_repo(folder: &Path) -> Option<String> {
    let me = base::github::ask(folder, "user").ok()?;
    Some(format!("{}/pulsar-state", me["login"].as_str()?))
}

fn page_on(computer: &Computer, repo: &str) -> bool {
    connect::after_connect(computer).is_ok_and(|setup| setup.shows(repo))
}

/// Put the repository on the control page, after the timers are made or the checks failed. It asks nothing: the person
/// may be gone.
fn connect_page(computer: &Computer, folder: &Path, repo: &str, wants_page: bool, person: &dyn Person) {
    let there = Some(state_repo(computer)).filter(|full| !full.is_empty());
    let wanted = if wants_page { new_state_repo(folder) } else { None };
    let Some(full) = there.or(wanted).filter(|_| !page_on(computer, repo)) else { return };
    let program = computer.installed().display().to_string();
    let done = end_of(command(&program, &["page", "--repo", repo, "--create", &full], Some(folder)), None);
    let lines = |text: &[u8]| String::from_utf8_lossy(text).lines().map(plain_line).collect::<Vec<_>>();
    person.tell(&Step::ControlPage { said: lines(&done.out), faults: lines(done.err.as_bytes()) });
}

/// After the last gate: the skills, and where the first milestone is written. Neither holds the agents up.
fn last_steps(computer: &Computer, repo: &str, person: &dyn Person) -> Result<()> {
    let agent = agent::named("")?;
    let commands = agent.skill_commands();
    if !commands.is_empty() && claude_code::plugin_folders(computer).is_empty() {
        let mut taken = false;
        for words in commands {
            let Some((program, words)) = words.split_first() else { continue };
            taken = end_of(command(program, words, None), None).ok;
        }
        let by_hand = if taken { Vec::new() } else { commands.iter().map(|words| words.join(" ")).collect() };
        person.tell(&Step::Skills { agent: agent.name().to_string(), by_hand });
    }
    person.tell(&Step::FirstMilestone { agent: agent.name().to_string(), on_page: page_on(computer, repo) });
    Ok(())
}
