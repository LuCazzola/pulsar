//! What a loop writes into the notebook, in the one form that software reads: the `## Loop` part of a plan, and the table of
//! its tries. Nothing here touches a file or GitHub.
use std::time::Duration;

use base::text::pattern;
use base::{Fault, Result, fail};

/// The fields of the part, with an example of each. A plan without one of them is refused with its name.
const FIELDS: [(&str, &str); 7] = [
    ("Number", "accuracy, higher is better"),
    ("Command", "python3 eval.py"),
    ("May change", "train.py, configs/"),
    ("Measured by", "eval.py, data/"),
    ("Longest try", "4 minutes"),
    ("Ends after", "20 tries, 3 hours"),
    ("Smallest gain", "0.002"),
];

/// The loop that a plan names.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub higher: bool,
    /// It prints the number, and nothing else.
    pub command: String,
    /// The files and folders that a try may change.
    pub change: Vec<String>,
    /// The files and folders that measure, with their data.
    pub measures: Vec<String>,
    /// Of one run of the command.
    pub longest: Duration,
    pub tries: Option<u32>,
    pub hours: Option<f64>,
    pub gain: f64,
    /// Each run is a job at a place, and `longest` is its estimate. None runs in the session.
    pub job: Option<Needs>,
}

/// What the job of a run needs, in the words of `pulsar job start`. The runner checks each value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Needs {
    pub gpus: u32,
    pub gpu_gb: f64,
    pub cpus: f64,
    pub memory_gb: f64,
    pub image: String,
    pub data: Vec<String>,
    pub place: String,
}

impl Needs {
    /// `yes`, or parts such as `gpus 1, gpu_gb 16, image small, data train+val, place far`.
    fn read(value: &str) -> Option<Needs> {
        let mut needs = Needs::default();
        if value.eq_ignore_ascii_case("yes") {
            return Some(needs);
        }
        let amount = |text: &str| number(text).filter(|one| *one >= 0.0);
        for part in value.split(',') {
            let (name, value) = part.trim().split_once(' ')?;
            let value = value.trim();
            match name {
                "gpus" => needs.gpus = value.parse().ok()?,
                "gpu_gb" => needs.gpu_gb = amount(value)?,
                "cpus" => needs.cpus = amount(value)?,
                "memory_gb" => needs.memory_gb = amount(value)?,
                "image" => needs.image = value.into(),
                "data" => needs.data = value.split('+').map(|one| one.trim().to_string()).collect(),
                "place" => needs.place = value.into(),
                _ => return None,
            }
        }
        Some(needs)
    }
}

fn example() -> String {
    FIELDS.iter().fold("## Loop".to_string(), |text, (name, value)| format!("{text}\n- {name}: {value}"))
}

/// The lines of the `## Loop` part, or None when the text has none.
fn part(text: &str) -> Option<Vec<&str>> {
    let mut lines = text.lines();
    lines.find(|line| pattern(r"(?i)^#{2,3}\s*Loop\s*$").is_match(line))?;
    Some(lines.take_while(|line| !line.starts_with('#')).collect())
}

/// A path as the plan may name it: below the repository, written out, and no file of git or of the session.
fn paths(name: &str, value: &str) -> Result<Vec<String>> {
    let one = |word: &str| {
        let path = word.trim().trim_matches('`').trim_end_matches('/');
        let odd = |part: &str| ["", ".", "..", ".git", ".pulsar-run"].contains(&part);
        if path.split('/').any(odd) || path.starts_with(['-', ':']) || path.contains(['*', '?', '[', '\\']) {
            return fail(format!("`{name}` takes files and folders of the repository, each written out, not `{path}`"));
        }
        Ok(path.to_string())
    };
    value.split(',').map(one).collect()
}

/// Whether `path` is `place` or lies in it.
pub fn covers(place: &str, path: &str) -> bool {
    path.strip_prefix(place).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Form {
    /// The loop of this plan. None for a plan of a single question.
    pub fn in_plan(text: &str) -> Result<Option<Form>> {
        let Some(lines) = part(text) else { return Ok(None) };
        let field = |name: &str| {
            let found = lines.iter().find_map(|line| {
                let (key, value) = line.trim_start_matches(['-', '*', ' ']).split_once(':')?;
                key.trim().trim_matches('*').eq_ignore_ascii_case(name).then(|| value.trim().trim_matches('`').trim())
            });
            found.filter(|value| !value.is_empty())
        };
        let missing: Vec<&str> = FIELDS.iter().map(|(name, _)| *name).filter(|name| field(name).is_none()).collect();
        if !missing.is_empty() {
            return fail(format!("the loop of the plan lacks {}. It reads:\n{}", missing.join(", "), example()));
        }
        let given = |name: &str| field(name).unwrap_or("");
        let wrong = |name: &str| Fault::new(format!("`{name}: {}` of the loop is not understood. It reads:\n{}", given(name), example()));

        let better = pattern(r"(?i)\b(higher|more|lower|less) is better\b").captures(given("Number")).ok_or_else(|| wrong("Number"))?;
        let higher = ["higher", "more"].contains(&better[1].to_lowercase().as_str());
        let time = pattern(r"(?i)^([0-9]+) *(second|minute|hour)s?$").captures(given("Longest try")).ok_or_else(|| wrong("Longest try"))?;
        let unit = match time[2].to_lowercase().as_str() {
            "hour" => 3600,
            "minute" => 60,
            _ => 1,
        };
        let seconds = time[1].parse::<u64>().ok().and_then(|count| count.checked_mul(unit)).filter(|seconds| *seconds > 0);
        let longest = Duration::from_secs(seconds.ok_or_else(|| wrong("Longest try"))?);
        let ends = given("Ends after");
        let count =
            |unit: &str| pattern(&format!(r"(?i)\b([0-9]+(?:\.[0-9]+)?) *{unit}s?\b")).captures(ends).map(|found| found[1].to_string());
        let tries = count("tr(?:y|ie)").map(|one| one.parse::<u32>().ok().filter(|tries| *tries > 0).ok_or_else(|| wrong("Ends after")));
        let hours = count("hour").map(|one| one.parse::<f64>().ok().filter(|hours| *hours > 0.0).ok_or_else(|| wrong("Ends after")));
        let (tries, hours) = (tries.transpose()?, hours.transpose()?);
        if tries.is_none() && hours.is_none() {
            return Err(wrong("Ends after"));
        }
        let gain = number(given("Smallest gain")).filter(|gain| *gain > 0.0).ok_or_else(|| wrong("Smallest gain"))?;
        let change = paths("May change", given("May change"))?;
        let measures = paths("Measured by", given("Measured by"))?;
        if let Some(both) = change.iter().find(|one| measures.iter().any(|other| covers(one, other) || covers(other, one))) {
            return fail(format!("a try may not change what measures it, and `{both}` is in both lists"));
        }
        let command = given("Command").to_string();
        let job = field("Job")
            .map(|value| {
                Needs::read(value).ok_or_else(|| {
                    Fault::new(format!(
                        "`Job: {value}` of the loop is not understood. It is `yes`, or parts such as `gpus 1, gpu_gb 16, cpus 4, \
                         memory_gb 32, image small, data train+val, place far`"
                    ))
                })
            })
            .transpose()?;
        Ok(Some(Form { higher, command, change, measures, longest, tries, hours, gain, job }))
    }

    /// How much better `new` is than `old`; negative when it is worse.
    pub fn gain(&self, old: f64, new: f64) -> f64 {
        if self.higher { new - old } else { old - new }
    }

    /// Whether this gain counts. The allowance is for how a computer writes such a number as 0.002.
    pub fn counts(&self, gain: f64) -> bool {
        gain >= self.gain * (1.0 - 1e-9)
    }
}

/// One finite number and nothing else. Two numbers, a word or nothing is none.
pub fn number(text: &str) -> Option<f64> {
    text.trim().parse().ok().filter(|number: &f64| number.is_finite())
}

/// What came of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The number before any change.
    Start,
    Kept,
    Worse,
    /// It looked better, and the repeat did not.
    NotRepeated,
    Crashed,
    OutOfTime,
    /// The command runs now, or ran when the session ended.
    Running,
    /// The session ended during the try, or a pause came.
    Cut,
}

const OUTCOMES: [(Outcome, &str); 8] = [
    (Outcome::Start, "start"),
    (Outcome::Kept, "kept"),
    (Outcome::Worse, "worse"),
    (Outcome::NotRepeated, "not repeated"),
    (Outcome::Crashed, "crashed"),
    (Outcome::OutOfTime, "out of time"),
    (Outcome::Running, "running"),
    (Outcome::Cut, "cut"),
];

impl Outcome {
    pub fn said(self) -> &'static str {
        OUTCOMES.iter().find(|(one, _)| *one == self).map_or("", |(_, said)| said)
    }
}

/// A line of the table. Try 0 is the start.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub count: u32,
    pub outcome: Outcome,
    pub number: Option<f64>,
    pub repeat: Option<f64>,
    /// The whole id, "" for a try that left no commit. A running try has the tree that it measures.
    pub commit: String,
    pub note: String,
    /// The job that measures a running row. "" for a run in the session.
    pub job: String,
}

impl Row {
    fn line(&self) -> String {
        let shown = |number: Option<f64>| number.map_or("-".to_string(), |number| number.to_string());
        let commit = if self.commit.is_empty() { "-" } else { &self.commit };
        let (number, repeat) = (shown(self.number), shown(self.repeat));
        let job = if self.job.is_empty() { String::new() } else { format!(" job {}", self.job) };
        format!("| {} | {}{job} | {number} | {repeat} | {commit} | {} |", self.count, self.outcome.said(), self.note)
    }

    fn read(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.strip_prefix('|')?.strip_suffix('|')?.split('|').map(str::trim).collect();
        let [count, outcome, value, repeat, commit, note] = cells[..] else { return None };
        let (outcome, job) = outcome.split_once(" job ").unwrap_or((outcome, ""));
        let outcome = OUTCOMES.iter().find(|(_, said)| *said == outcome)?.0;
        let commit = if commit == "-" { "" } else { commit };
        let row = Row {
            count: count.parse().ok()?,
            outcome,
            number: number(value),
            repeat: number(repeat),
            commit: commit.into(),
            note: note.into(),
            job: job.into(),
        };
        Some(row)
    }
}

/// One comment of the notebook: some rows, and in the last one how the loop ended.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub rows: Vec<Row>,
    pub ended: Option<String>,
    /// Why the job of the running row has not started yet.
    pub waits: Option<String>,
}

pub const TITLE: &str = "### Loop tries";

impl Table {
    pub fn text(&self) -> String {
        let head = "| Try | Result | Number | Repeat | Commit | What changed |\n|---|---|---|---|---|---|";
        let rows = self.rows.iter().fold(head.to_string(), |text, row| format!("{text}\n{}", row.line()));
        let ended = self.ended.as_ref().map_or(String::new(), |why| format!("\n\nEnded: {why}"));
        let waits = self.waits.as_ref().map_or(String::new(), |why| format!("\n\nWaits: {why}"));
        format!("{TITLE}\n\n{rows}{waits}{ended}")
    }

    pub fn read(text: &str) -> Table {
        let ended = text.lines().find_map(|line| line.strip_prefix("Ended: ")).map(str::to_string);
        let waits = text.lines().find_map(|line| line.strip_prefix("Waits: ")).map(str::to_string);
        Table { rows: text.lines().filter_map(Row::read).collect(), ended, waits }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_names_all_its_parts() {
        assert_eq!(Form::in_plan("## Question\nx\n").expect("a question"), None);
        let form = Form::in_plan(&example()).expect("the example").expect("a loop");
        assert_eq!((form.higher, form.longest.as_secs(), form.tries, form.hours, form.gain), (true, 240, Some(20), Some(3.0), 0.002));
        assert_eq!(form.change, ["train.py", "configs"]);
        for (name, value) in FIELDS {
            let without = example().replace(&format!("- {name}: {value}"), "");
            let said = Form::in_plan(&without).expect_err("a part is missing").to_string();
            assert!(said.contains(&format!("lacks {name}.")), "{said}");
        }
        for (from, to) in [
            ("higher is better", "good"),
            ("4 minutes", "soon"),
            ("20 tries, 3 hours", "a while"),
            ("0.002", "0"),
            ("train.py, configs/", "train.py, *.py"),
            ("train.py, configs/", "train.py, data/val"),
            ("eval.py, data/", "../eval.py"),
        ] {
            assert!(Form::in_plan(&example().replace(from, to)).is_err(), "{to}");
        }
        let lower = Form::in_plan(&example().replace("higher", "lower")).expect("a loop").expect("a loop");
        assert!(lower.counts(lower.gain(0.5, 0.498)) && !lower.counts(lower.gain(0.5, 0.499)));
    }

    #[test]
    fn a_job_of_a_loop_names_what_it_needs() {
        let with = |job: &str| Form::in_plan(&format!("{}\n- Job: {job}", example().replace("4 minutes", "3 hours")));
        let form = with("yes").expect("a plan").expect("a loop");
        assert_eq!((form.job, form.longest.as_secs()), (Some(Needs::default()), 10_800));
        let needs = with("gpus 2, gpu_gb 16, cpus 4, memory_gb 32, image small, data train+val, place far").expect("a plan");
        let needs = needs.expect("a loop").job.expect("a job");
        assert_eq!((needs.gpus, needs.gpu_gb, needs.cpus, needs.memory_gb), (2, 16.0, 4.0, 32.0));
        assert_eq!((needs.image.as_str(), needs.place.as_str()), ("small", "far"));
        assert_eq!(needs.data, ["train", "val"]);
        for wrong in ["no", "gpus", "gpus two", "cpus -1", "ssh host"] {
            assert!(with(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_number_is_one_finite_number() {
        assert_eq!(number(" 0.5\n"), Some(0.5));
        for none in ["", "nan", "inf", "0.5 0.6", "0.5\n0.6", "accuracy 0.5"] {
            assert_eq!(number(none), None, "{none}");
        }
    }

    #[test]
    fn a_table_is_read_as_it_was_written() {
        let row = |count, outcome, number, commit: &str| {
            let (commit, job) = (commit.into(), if outcome == Outcome::Running { "j0000abcd".into() } else { String::new() });
            Row { count, outcome, number, repeat: None, commit, note: "x".into(), job }
        };
        let table = Table {
            rows: vec![
                row(0, Outcome::Start, Some(0.1), "abc"),
                row(1, Outcome::NotRepeated, Some(-2e-7), ""),
                row(2, Outcome::Running, None, "def"),
            ],
            ended: Some("number of tries".into()),
            waits: Some("far runs 1 jobs, its limit".into()),
        };
        assert_eq!(Table::read(&format!("**a** · b · c\n\n{}", table.text())), table);
    }
}
