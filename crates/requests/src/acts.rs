//! What each request does: the function of the command that a person would type.
use base::constellations::{self, Action};
use base::repository::Clone as Cached;
use base::runs::{self, After};
use base::supervisor::{self, Said};
use base::text::first_written;
use base::{Fault, Result, Routine, claude_code, copies, messages, pause, routines, set, tables, told, trouble};
use github::{Gh, branches, data, lines, milestones};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jobs::{asked, store};
use run::stop;

use crate::person::Person;
use crate::shape::{Act, AgentSetting, Name, Number, Prefer, Setting};
use crate::{Desk, No, take_back};

/// The longest restless run that the page can start.
const RESTLESS_DAYS: i64 = 7;

/// What a coding agent offers on this computer.
#[derive(Debug, Clone, Default)]
pub struct Offer {
    pub models: Vec<String>,
    pub efforts: Vec<String>,
}

pub(crate) struct Actions<'a> {
    desk: &'a Desk<'a>,
    /// GitHub's part of the state changed, or may have.
    pub github: bool,
}

/// The first line of a fault, as a sentence for a person.
impl From<Fault> for No {
    fn from(fault: Fault) -> No {
        let line = first_written(&fault.to_string(), 300);
        let mut signs = line.chars();
        No(signs.next().map(|first| first.to_uppercase().chain(signs).collect()).unwrap_or(line))
    }
}

type Done = Result<String, No>;

impl<'a> Actions<'a> {
    pub fn of(desk: &'a Desk<'a>) -> Actions<'a> {
        Actions { desk, github: false }
    }

    /// What the person hears when it is done.
    pub fn act(&mut self, act: &Act, login: &str) -> Done {
        let (computer, repo) = (self.desk.computer, self.desk.repo);
        match act {
            // It starts nothing, so it works in a pause too.
            Act::SupervisorOff { started } => {
                run::restless::supervisor::off_of(computer, repo, started)?;
                Ok("The supervisor ends now.".into())
            }
            Act::Pause => {
                pause::put(computer, repo)?;
                Ok("Paused. A session that runs now ends its work.".into())
            }
            Act::Resume => {
                pause::lift(computer, repo, false)?; // who has the page's token is not known to be the person
                Ok("Resumed.".into())
            }
            Act::Set { constellation, setting } => self.set(constellation, setting),
            Act::RunOnce { constellation } => {
                let routine = self.startable(constellation)?;
                routines::start_apart(computer, &format!("once-{}", routine.id()), &["run", routine.id()])?;
                Ok(format!("{constellation} starts now."))
            }
            Act::Restless { constellation, until, prefer } => self.restless(constellation, *until, prefer),
            Act::RestlessStay { constellation, until, prefer } => self.stay(constellation, *until, prefer),
            Act::RestlessTask { constellation, task, until } => self.for_task(constellation, *task, *until),
            Act::Team { agents, task, until } => self.team(agents, *task, *until),
            Act::Stop { constellation } => Ok(stop::plan(computer, &self.constellation(constellation)?, After::Session)?),
            Act::StopRound { constellation } => Ok(stop::plan(computer, &self.constellation(constellation)?, After::Round)?),
            Act::StopUndo { constellation } => Ok(stop::undo(computer, &self.constellation(constellation)?)?),
            Act::Another { constellation, until, prefer, after } => self.another(constellation, *until, prefer, after),
            Act::CopyStop { constellation, started, undo } => self.copy_stop(constellation, started, *undo),
            Act::ConstellationAdd { constellation, does, schedule, agents } => {
                let add = Action::Add { agents: &texts(agents), description: does, schedule };
                self.change(constellation, &add, "is there, on this computer.")
            }
            Act::ConstellationAgents { constellation, agents } => {
                self.change(constellation, &Action::Agents(&texts(agents)), "has its new agents from its next pass.")
            }
            Act::ConstellationRemove { constellation } => self.change(constellation, &Action::Remove, "is removed on this computer."),
            Act::ConstellationBack { constellation } => self.change(constellation, &Action::Back, "is back."),
            Act::TaskLine { number, mark } => {
                let clone = self.clone()?;
                self.github = true;
                lines::move_task(computer, &self.gh(), &clone, number.get(), mark.as_deref())?;
                Ok(format!("#{number} is on the other line now."))
            }
            Act::Rank { order } => {
                let order: Vec<Vec<u64>> = order.iter().map(|group| group.iter().map(|number| number.get()).collect()).collect();
                self.github = true;
                milestones::set_ranks(computer, &self.gh(), &order)?;
                Ok("The ranking is saved. The agents follow it from their next session.".into())
            }
            Act::MilestoneClose { number } => {
                self.github = true;
                Ok(match milestones::close(computer, &self.gh(), number.get())? {
                    0 => "The milestone is closed.".into(),
                    1 => format!("The milestone is closed. Its 1 open task went to {}.", milestones::BUCKET),
                    moved => format!("The milestone is closed. Its {moved} open tasks went to {}.", milestones::BUCKET),
                })
            }
            Act::MilestoneDue { number, due } => {
                self.github = true;
                milestones::set_due(computer, &self.gh(), number.get(), *due)?;
                Ok(due.map_or_else(|| "The milestone has no due date now.".into(), |day| format!("The milestone is due on {day}.")))
            }
            Act::MilestoneWay { number, branch, next, ask } => {
                self.github = true;
                let choices = milestones::Choices { branch: Some(branch.clone()), next: Some(next.clone()), ask: Some(*ask) };
                let targets = routines::of(computer, self.desk.repo);
                let usual = branches::usual(targets.iter().map(|routine| routine.text("target")));
                milestones::set_way(computer, &self.gh(), number.get(), &choices, &self.clone()?.default, &usual)?;
                Ok("Saved. Tasks at work keep their branch.".into())
            }
            Act::Answer { ask, value, head } => {
                self.github = true;
                self.person(login).answer(&self.base(), ask, value, head)
            }
            Act::TakeBack { number, reason } => {
                let back = take_back::Back { computer, repo, policy: self.desk.policy, gh: self.gh(), login };
                let said = back.take(*number, reason)?;
                self.github = true;
                Ok(said)
            }
            Act::LineBack { line } => self.line_back(line),
            // It stays on this computer, so it needs no GitHub.
            Act::WriteToWatch { text } => {
                if !supervisor::is_on(computer, repo) {
                    return No::because("No supervisor is on for this project, so nobody would read it. It was not kept.");
                }
                let when = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
                Said::change(computer, repo, |said| said.tell(text.trim(), when))?;
                Ok("The supervisor hears it within 2 minutes.".into())
            }
            Act::AdviceBack { number, head } => {
                // Hidden here first: then no look shows it, also when GitHub does not answer.
                let noted = Said::change(computer, repo, |said| {
                    let found = said.advice.iter_mut().find(|one| one.task == number.get() && one.sum == *head);
                    Ok(found.map(|one| {
                        one.back = true;
                        (one.id.clone(), one.comment)
                    }))
                })?;
                let Some((id, comment)) = noted else { return No::because("This computer has no advice on that question.") };
                self.github = true;
                // Gone from GitHub, so that no later session reads it. An edit would make the comment the person's own, which
                // would read as their answer. Where the runner was cut, the comment is found by its id.
                let gh = self.gh();
                let gone = comment.map_or_else(|| github::ask::advice_comment(&gh, number.get(), &id), |comment| Ok(Some(comment)));
                let gone = gone.and_then(|comment| {
                    let Some(comment) = comment else { return Ok(()) };
                    match gh.delete(&format!("/issues/comments/{comment}")) {
                        // The person deleted it on GitHub.
                        Err(fault) if !fault.to_string().contains("HTTP 404") => Err(fault),
                        _ => Ok(()),
                    }
                });
                if let Err(fault) = gone {
                    return No::because(format!(
                        "The advice is hidden on the page, but its comment on #{number} is still on GitHub. Send it again, or \
                         delete the comment there. {}",
                        fault.first_line()
                    ));
                }
                Ok("The advice is gone from the page and from the task. The question stays open.".into())
            }
            Act::AskAbout { item, text, at } => {
                let said = self.person(login).ask_about(item, text, *at)?;
                self.github = true;
                Ok(said)
            }
            // No agent takes part, so it works in a pause too.
            Act::JobStop { job } => {
                let found = self.job(job)?;
                Ok(format!("{}.", asked::stop(computer, &found, "the person stopped it on the page")?))
            }
            Act::JobAsk { job, text } => {
                let found = self.job(job)?;
                Ok(self.desk.talks.ask_about(&talk::Id::of(&found.id)?, text.trim())?)
            }
            Act::Messages { on, quiet } => {
                messages::change(computer, repo, Some(*on), Some(quiet))?;
                if *on {
                    page::connect::keep_looking(computer)?; // what looks for something to tell
                }
                Ok(if *on { "Pulsar tells your phone when it needs you." } else { "A question calls you itself." }.into())
            }
            // It starts nothing, so it works in a pause too.
            Act::NewsClose { news, since } => match trouble::close(computer, repo, news, since)? {
                trouble::Closed::Done | trouble::Closed::Gone => Ok("It is closed.".into()),
                trouble::Closed::Newer => No::because("That news changed after you saw it. Read it again."),
                trouble::Closed::Stop => No::because("That is not news: it goes when it works again."),
            },
            Act::TalkStart { talk, about, wish } => Ok(self.desk.talks.start(&talk::Id::of(talk)?, *about, wish.trim())?),
            Act::TalkAnswer { talk, count, value } => {
                let count = u32::try_from(*count).unwrap_or(u32::MAX);
                Ok(self.desk.talks.answer(&talk::Id::of(talk)?, count, value.trim())?)
            }
            Act::TalkCreate { talk } => {
                self.github = true;
                Ok(self.desk.talks.create(&talk::Id::of(talk)?)?)
            }
            Act::TalkCancel { talk } => Ok(self.desk.talks.cancel(&talk::Id::of(talk)?)?),
        }
    }

    /// What `pulsar told --back` or `pulsar order --undo` does, with the same words.
    fn line_back(&mut self, line: &str) -> Done {
        let (computer, repo) = (self.desk.computer, self.desk.repo);
        if line.starts_with(['s', 'f', 'm', 'a']) {
            let said = page::acted_back(computer, repo, line)?;
            self.github |= line.starts_with(['s', 'f']);
            return Ok(said);
        }
        let pair = line.strip_prefix('o').and_then(|pair| pair.split_once('-'));
        let Some((task, first)) = pair else {
            let task = told::take_back(computer, repo, line)?;
            return Ok(told::taken_back(line, task));
        };
        let (Ok(task), Ok(first)) = (task.parse::<u64>(), first.parse::<u64>()) else {
            return No::because("The request's line is not valid.");
        };
        // An order whose first task is closed ended by itself, after the page was drawn.
        if self.gh().get::<data::Issue>(&format!("/issues/{first}"))?.state != "open" {
            return No::because(format!("#{first} is closed, so this order ended by itself. Nothing changed"));
        }
        let said = page::order(computer, repo, task, first, true)?;
        self.github = true;
        Ok(said)
    }

    /// The job that a request names: one of this project, on this computer.
    fn job(&self, id: &str) -> Result<store::Job, No> {
        let found = store::of_repo(self.desk.computer, self.desk.repo, id)?;
        found.ok_or_else(|| No("This computer has no such job of this project.".into()))
    }

    fn person<'b>(&'b self, login: &'b str) -> Person<'b> {
        Person { computer: self.desk.computer, repo: self.desk.repo, policy: self.desk.policy, gh: self.gh(), login }
    }

    /// The login of the person on this computer, in the cache clone.
    fn gh(&self) -> Gh {
        Gh::at(self.base())
    }

    fn base(&self) -> std::path::PathBuf {
        self.desk.computer.state.join("repos").join(self.desk.repo).join("base")
    }

    /// The cache clone as the last fetch left it.
    fn clone(&self) -> Result<Cached> {
        Cached::of_checkout(self.desk.computer, &self.base())
    }

    fn constellation(&self, name: &Name) -> Result<Routine, No> {
        let id = format!("{}-{name}", self.desk.repo);
        let there = routines::of(self.desk.computer, self.desk.repo).into_iter().find(|routine| routine.id() == id);
        there.filter(|routine| routine.constellation().is_some()).ok_or_else(|| No(format!("There is no constellation {name} here.")))
    }

    /// Change the constellations of this computer, and say what the constellation is now.
    fn change(&self, name: &Name, action: &Action, now: &str) -> Done {
        constellations::change(self.desk.computer, self.desk.repo, name, action)?;
        Ok(format!("{name} {now}"))
    }

    /// The constellation, when nothing is against a start.
    fn startable(&self, name: &Name) -> Result<Routine, No> {
        let routine = self.constellation(name)?;
        if pause::on(self.desk.computer, self.desk.repo) {
            return No::because("Pulsar is paused here. Resume it first.");
        }
        if runs::active(self.desk.computer, &routine)?.is_some() {
            return No::because(format!("{name} runs already."));
        }
        Ok(routine)
    }

    fn restless(&self, name: &Name, until: Timestamp, prefer: &Prefer) -> Done {
        let routine = self.startable(name)?;
        let words = self.restless_words(name, until, prefer)?;
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        routines::start_apart(self.desk.computer, &format!("restless-{}", routine.id()), &words)?;
        Ok(format!("{name} runs until {}.", local(until)))
    }

    fn stay(&self, name: &Name, until: Timestamp, prefer: &Prefer) -> Done {
        let routine = self.startable(name)?;
        let mut words = self.restless_words(name, until, prefer)?;
        words.push("--stay".into());
        run::restless::refusal(self.desk.computer, self.desk.repo, name, &[], None)?;
        self.start_once(&format!("restless-{}", routine.id()), &words, name)?;
        Ok(format!("{name} stays until {}.", local(until)))
    }

    fn for_task(&self, name: &Name, task: Number, until: Timestamp) -> Done {
        let routine = self.startable(name)?;
        let mut words = self.restless_words(name, until, &Prefer::Ranking)?;
        words.push(format!("--task={task}"));
        run::restless::refusal(self.desk.computer, self.desk.repo, name, &[], Some(task.get()))?;
        self.start_once(&format!("restless-{}", routine.id()), &words, name)?;
        Ok(format!("{name} works on #{task} until {}.", local(until)))
    }

    fn team(&self, agents: &[Name], task: Number, until: Timestamp) -> Done {
        let (computer, repo) = (self.desk.computer, self.desk.repo);
        if pause::on(computer, repo) {
            return No::because("Pulsar is paused here. Resume it first.");
        }
        let agents = texts(agents);
        let ends = ends(until)?;
        let words = vec!["restless".into(), format!("--team={}", agents.join(",")), format!("--task={task}"), "--repo".into(), repo.into()];
        let words: Vec<String> = words.into_iter().chain(["--ends".into(), ends]).collect();
        run::restless::refusal(computer, repo, "", &agents, Some(task.get()))?;
        // One name for each task: a second tap finds it taken.
        self.start_once(&format!("team-{repo}-{task}"), &words, "A team for this task")?;
        Ok(format!("A team starts on #{task}, until {}.", local(until)))
    }

    /// Start a run apart under a name that systemd gives once, so that two taps start one run.
    fn start_once(&self, unit: &str, words: &[String], who: &str) -> Result<(), No> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        routines::start_apart(self.desk.computer, unit, &words).or_else(|fault| {
            // What systemd says of a unit that is there, newer and older. Each other fault keeps its own words.
            let there = ["was already loaded", "already exists"].iter().any(|said| fault.to_string().contains(said));
            if there { No::because(format!("{who} is starting already.")) } else { Err(fault.into()) }
        })
    }

    /// One more copy beside the runs that the person saw.
    fn another(&self, name: &Name, until: Timestamp, prefer: &Prefer, after: &str) -> Done {
        let (computer, repo) = (self.desk.computer, self.desk.repo);
        let routine = self.constellation(name)?;
        if routine.copy().is_some() {
            return No::because(format!("{name} is a copy. Start one more of its original."));
        }
        if pause::on(computer, repo) {
            return No::because("Pulsar is paused here. Resume it first.");
        }
        let mut starts = Vec::new();
        for id in copies::running(computer, &routine) {
            let Ok(one) = base::routines::load(computer, &id) else { continue };
            starts.extend(runs::active(computer, &one)?.and_then(|note| runs::began(&note)));
        }
        if starts.is_empty() {
            return No::because(format!("{name} does not run now. Switch on Restless to start it."));
        }
        if starts.iter().any(|start| start.as_str() > after) {
            return No::because(format!("A copy of {name} started meanwhile. Look at it, then tap again for one more."));
        }
        let most = copies::most(computer, repo)?;
        if starts.len() as u64 >= most {
            return No::because(format!("{most} of {name} run at once at most. You change that on your computer."));
        }
        let mut words = self.restless_words(name, until, prefer)?;
        words.push("--another".into());
        // Its name says what the person saw: two taps find it taken, and start one copy.
        let seen: String = after.chars().filter(char::is_ascii_digit).collect();
        self.start_once(&format!("another-{}-{seen}", routine.id()), &words, &format!("A copy of {name}"))?;
        Ok(format!("One more of {name} starts, until {}.", local(until)))
    }

    /// Stop the run that began at `started`, or take that stop back. Another run under the same name is left alone.
    fn copy_stop(&self, name: &Name, started: &str, undo: bool) -> Done {
        let computer = self.desk.computer;
        let gone = || No(format!("That run of {name} has ended, so nothing changed."));
        let routine = self.constellation(name).map_err(|_| gone())?;
        let began = runs::active(computer, &routine)?.and_then(|note| runs::began(&note));
        if began.as_deref() != Some(started) {
            return Err(gone());
        }
        Ok(if undo { stop::undo(computer, &routine)? } else { stop::plan(computer, &routine, After::Session)? })
    }

    /// What `pulsar restless` is called with, after a look at the end that the person chose.
    fn restless_words(&self, name: &Name, until: Timestamp, prefer: &Prefer) -> Result<Vec<String>, No> {
        let ends = ends(until)?;
        // In one word with its option, so that no title is taken for another option.
        let prefer = match prefer {
            Prefer::Ranking => None,
            Prefer::Order(order) => Some(format!("--prefer={order}")),
            Prefer::Milestone(number) => Some(format!("--prefer={}", self.title(*number)?)),
        };
        let words = ["restless", name, "--repo", self.desk.repo, "--ends", &ends];
        Ok(words.into_iter().map(String::from).chain(prefer).collect())
    }

    fn title(&self, milestone: Number) -> Result<String> {
        Ok(self.gh().get::<data::Milestone>(&format!("/milestones/{milestone}"))?.title)
    }

    fn set(&self, constellation: &Name, setting: &Setting) -> Done {
        self.constellation(constellation)?;
        match setting {
            Setting::On(on) => {
                let word = if *on { "on" } else { "off" };
                self.write(&format!("{constellation}.enabled"), word)?;
                Ok(format!("{constellation} is {word}."))
            }
            Setting::Schedule(schedule) => {
                self.write(&format!("{constellation}.schedule"), schedule)?;
                let now = if schedule.is_empty() { "empty: it starts by hand only" } else { schedule };
                Ok(format!("{constellation}.schedule is {now}."))
            }
            Setting::OfAgent(agent, setting) => self.set_agent(constellation, agent, setting),
        }
    }

    fn set_agent(&self, constellation: &Name, agent: &Name, setting: &AgentSetting) -> Done {
        let now = self.agent_now(constellation, agent)?;
        let offer = || {
            let harness = Some(now.text("harness")).filter(|id| !id.is_empty()).unwrap_or(claude_code::ID);
            (self.desk.offers)(harness)
        };
        let (key, value, is_offered) = match setting {
            AgentSetting::Harness(id) => ("harness", id.to_string(), (self.desk.offers)(id).map(|_| true)?),
            AgentSetting::Model(model) => ("model", model.clone(), offer()?.models.contains(model)),
            AgentSetting::Effort(effort) => ("effort", effort.clone(), offer()?.efforts.contains(effort)),
            AgentSetting::Method(method) => ("method", method.clone(), true),
            AgentSetting::MaxMinutes(minutes) => ("max_minutes", minutes.to_string(), true),
            AgentSetting::MaxTasks(tasks) => ("max_tasks", tasks.to_string(), true),
        };
        if !is_offered {
            return No::because(format!("This computer does not offer the {key} {value}."));
        }
        let name = format!("{constellation}.{agent}.{key}");
        // Another coding agent brings a model and an effort that it has, in the same step.
        let also = self.write(&name, &value)?;
        let also = also.iter().map(|(key, value)| format!("{key} {}", value.as_str().unwrap_or("as usual"))).collect::<Vec<_>>();
        let with = if also.is_empty() { String::new() } else { format!(", now with {}", also.join(" and ")) };
        Ok(format!("{name} is {value}{with}."))
    }

    /// The agent as this constellation runs it now.
    fn agent_now(&self, constellation: &Name, agent: &Name) -> Result<Routine, No> {
        let computer = self.desk.computer;
        let members = routines::members(computer, &self.constellation(constellation)?)?;
        let step = members.iter().find(|step| step.agent().is_some_and(|name| base::text::slug(name) == **agent));
        step.map(|step| routines::in_constellation(computer, step, constellation))
            .ok_or_else(|| No(format!("{constellation} does not run an agent {agent}.")))
    }

    /// `pulsar set`. The answer has what changed beside it.
    fn write(&self, setting: &str, value: &str) -> Result<base::Table> {
        let change = set::Change { repo: self.desk.repo, setting, value: Some(value), unset: false };
        let answer = set::set(self.desk.computer, &change, &Offered(self.desk))?;
        Ok(answer.as_object().map(|answer| tables::table(answer, "also").clone()).unwrap_or_default())
    }
}

/// The end that the person chose, as `--ends` takes it, after a look at it. A time of day, so the run gets no length.
fn ends(until: Timestamp) -> Result<String, No> {
    let left = until.duration_since(Timestamp::now());
    if left <= SignedDuration::ZERO {
        return No::because("That end is over already. Choose a later one.");
    }
    if left > SignedDuration::from_hours(24 * RESTLESS_DAYS) {
        return No::because(format!("A restless run ends within {RESTLESS_DAYS} days. Choose an earlier end."));
    }
    Ok(until.to_string())
}

fn local(moment: Timestamp) -> String {
    moment.to_zoned(TimeZone::system()).strftime("%d %B, %H:%M").to_string()
}

/// What `pulsar set` asks about a coding agent, from the offers of this computer.
struct Offered<'a>(&'a Desk<'a>);

impl set::CodingAgents for Offered<'_> {
    fn is_ready(&self, repo: &str, harness: &str) -> Result<()> {
        self.models(repo, harness).map(drop)
    }

    fn models(&self, _: &str, harness: &str) -> Result<Vec<String>> {
        (self.0.offers)(harness).map(|offer| offer.models)
    }
}

fn texts(names: &[Name]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}
