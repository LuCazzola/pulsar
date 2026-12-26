//! The first words of a session: what it is, what it works on, and when it ends.
use std::path::Path;

use base::lines::Line;
use base::routines::{self, agent_in};
use base::tables;
use base::{Computer, Routine, Table};
use jiff::Zoned;
use serde_json::Value;
use session::briefing::Briefing;
use session::reach::mark_of;

/// Shorter checks need no word in a prompt, in minutes.
const SHORT: f64 = 2.0;

/// The first words to a session that goes on.
const CUT: &str = "This session was cut off before it finished, and it now continues in the same working copy. Run `git status` and check \
                   what is already pushed, then go on from where you stopped. Do not start the task again.";

pub struct Prompt<'a> {
    /// The session was cut, and knows its task from the start of its conversation.
    pub goes_on: bool,
    pub routine: &'a Routine,
    pub briefing: &'a Briefing,
    /// What a run adds, such as the milestones that the person prefers.
    pub extra: &'a str,
    /// The project's own instructions and skills.
    pub project: &'a str,
    /// The account of the app.
    pub identity: &'a str,
    pub tag: &'a str,
    pub program: &'a Path,
    pub settings: &'a Table,
    /// The issues about which the person asked something, for the planner alone.
    pub questions: &'a [u64],
    /// How long one shell command may take.
    pub command_minutes: u64,
    pub ends: &'a Zoned,
    /// The owner's order of the milestones.
    pub ranking: &'a str,
}

impl Prompt<'_> {
    pub fn text(&self, computer: &Computer) -> String {
        let texts = self.briefing.folder().display();
        let mut out = if self.goes_on { CUT.to_string() } else { self.task(computer) };
        if !self.extra.is_empty() {
            out += &format!("\n\n{}", self.extra);
        }
        let project = if self.goes_on { "" } else { self.project };
        out += &format!(
            "{project}\n\n{} Your GitHub identity is `{}`. This session is `{}`: write it in the header line of each record (`{texts}/RECORD.md`). \
             The command `pulsar` is {}, when the shell does not find it.",
            asked(self.questions),
            self.identity,
            self.tag,
            self.program.display()
        );
        let checks = tables::table(self.settings, "ci").get("check_minutes").and_then(Value::as_f64).unwrap_or(0.0);
        if checks > SHORT {
            out += &format!(
                " The full checks take about {checks} minutes, and a shell command may run {} minutes: run them in the foreground, and only \
                 where the protocol asks for them.",
                self.command_minutes
            );
        }
        let tasks = self.routine.0.get("max_tasks").and_then(Value::as_i64).unwrap_or(1);
        let next = match self.routine.text("can") {
            "plan" | "review" | "challenge" => format!("Take {tasks} task(s) at most."),
            can => {
                let pull = if can == "research" { "" } else { ", once the one before has its pull request" };
                format!(
                    "Take a next task while more than half of your time is left{pull}. In the second half, take one only while you have \
                     fewer than {tasks} task(s)."
                )
            }
        };
        out += &format!("\n\n{next} This session is stopped at {}; finish and record before then.", self.ends.strftime("%H:%M"));
        if !self.ranking.is_empty() && !self.goes_on {
            out += &format!("\n\n{}", self.ranking);
        }
        out
    }

    /// Who a new session is, and which work is its own.
    fn task(&self, computer: &Computer) -> String {
        let target = self.routine.text("target");
        let mut out = self.briefing.opening(self.routine);
        if !target.is_empty() {
            out += &format!(" Your target branch is {target}.");
        }
        out + &of_lines(self.routine, &routines::of(computer, self.routine.repo()))
    }
}

/// The sentence about the questions of the person, "" without one.
fn asked(questions: &[u64]) -> String {
    if questions.is_empty() {
        return String::new();
    }
    let numbers: Vec<String> = questions.iter().map(|number| format!("#{number}")).collect();
    format!(
        " First of all: the human asked something about {}. Read it with `pulsar issue <n>`, look at the work it is about, and answer \
         with `pulsar reply <n> --text \"...\"`.",
        numbers.join(", ")
    )
}

/// What a session hears of the lines of its repository. Without a mark there is nothing to say.
fn of_lines(routine: &Routine, all: &[Routine]) -> String {
    let of = |on: bool| -> Vec<Line> { all.iter().filter(|one| !on || one.enabled()).flat_map(Routine::lines).collect() };
    let lines = of(false);
    if routine.text("can") == "plan" {
        let on = of(true);
        let mut said: Vec<String> = Vec::new();
        for line in &on {
            let agents: Vec<&str> = line.agents.iter().map(|member| agent_in(member)).collect();
            let label = if line.mark.is_empty() { "without such a label".into() } else { format!("with the label `{}`", line.mark) };
            let words = format!("`{}` ({}) takes the tasks {label}", line.name, agents.join(", "));
            if !said.contains(&words) {
                said.push(words);
            }
        }
        let marked = on.iter().any(|line| !line.mark.is_empty());
        return if marked { format!(" You choose the line of each task: {}.", said.join("; ")) } else { String::new() };
    }
    let own = mark_of(routine, &lines);
    if !own.is_empty() {
        return format!(" You take only tasks with the label `{own}`.");
    }
    let mut marks: Vec<String> = lines.iter().filter(|line| !line.mark.is_empty()).map(|line| format!("`{}`", line.mark)).collect();
    marks.sort();
    marks.dedup();
    if marks.is_empty() {
        return String::new();
    }
    format!(" Leave the tasks with the label {}: another line takes them.", marks.join(" or "))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_session_hears_which_tasks_are_its_own() {
        let routine = |about: Value| Routine(about.as_object().cloned().expect("a table"));
        let lines = json!([{"name": "build", "mark": "", "agents": ["max:lion"]}, {"name": "ask", "mark": "explore", "agents": ["ann"]}]);
        let all = [routine(json!({"id": "demo-squad", "lines": lines}))];
        let hears = |agent: &str, can: &str| of_lines(&routine(json!({"id": agent, "agent": agent, "can": can})), &all);
        assert_eq!(hears("max", "code"), " Leave the tasks with the label `explore`: another line takes them.");
        assert_eq!(hears("ann", "research"), " You take only tasks with the label `explore`.");
        let planner = " You choose the line of each task: `build` (max) takes the tasks without such a label; `ask` (ann) takes the tasks \
                       with the label `explore`.";
        assert_eq!(hears("zoe", "plan"), planner);
        assert_eq!(of_lines(&all[0], &[]), "");
    }
}
