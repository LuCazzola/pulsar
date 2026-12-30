//! The owner's milestones, each written from a file. A gap in one is a question at night, so it is refused here.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use base::text::{pattern, slug};
use base::{Computer, Fault, Result, fail, files};
use guard::strict;
use jiff::Zoned;
use jiff::civil::Date;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::branches::carried_on;
use crate::way::{self, Ask, Collection, Way};
use crate::{Gh, data};

/// Pulsar's own milestone. It holds each open issue that no other one claims.
pub const BUCKET: &str = "Issueless";
/// Its text, for a person and for the planner.
pub const ISSUELESS: &str = "Every open issue that no other milestone claims. Its goal is its name: no open issue left. Always open; the \
                         runner fills it, the planner questions its oldest issues against the code, and moves an issue out when another \
                         milestone needs it.";
const SHORT_WORDS: usize = 6;
const SHORT_CHARS: usize = 45;
const PLAIN_WORDS: usize = 20;

pub fn today() -> Date {
    Zoned::now().date()
}

pub fn is_bucket(title: &str) -> bool {
    title.eq_ignore_ascii_case(BUCKET)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// The file has no such line: an edit leaves the day as it is.
    Unsaid,
    Never,
    On(Date),
}

/// A whole milestone, as its file says it.
#[derive(Debug, PartialEq, Eq)]
pub struct Milestone {
    pub title: String,
    description: String,
    pub due: Due,
}

impl Milestone {
    /// `# title`, the lines `Short:` and `Plain:`, an optional `Due: YYYY-MM-DD` or `Due: none`, then the description.
    pub fn read(text: &str, today: Date) -> Result<Milestone> {
        Milestone::check(text, today).map_err(|faults| {
            let all: String = faults.iter().map(|fault| format!("\n- {fault}")).collect();
            Fault::new(format!("nothing was written. The milestone needs:{all}"))
        })
    }

    pub fn names_next(&self) -> bool {
        self.way().is_ok_and(|way| way.next.is_some())
    }

    /// Refuse a `Next:` that the runner would never follow. The page and `milestone way` refuse it too.
    pub fn next_takes_effect(&self, usual: &str) -> Result<()> {
        let way = self.way()?;
        let branch = way.collect.as_ref().map_or("", Collection::branch);
        if way.next.is_none() || carried_on(branch, usual) {
            return Ok(());
        }
        fail(format!(
            "nothing was written: `Next:` does nothing on the usual branch `{usual}`. Name another branch with `Branch:`, or take \
             `Next:` out"
        ))
    }

    /// The choices of a new text. The default branch is not known here: `check` refused a choice that no branch can be.
    fn way(&self) -> Result<Way> {
        Way::of_text(&self.description, "main")
    }

    /// The same, with each gap as a line of its own.
    pub fn check(text: &str, today: Date) -> Result<Milestone, Vec<String>> {
        static TITLE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*# +(.+)\n?"));
        static SECTION: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^## +"));
        let text = text.replace("\r\n", "\n");
        let mut faults: Vec<String> = Vec::new();
        let head = TITLE.captures(&text);
        let title = head.as_ref().map_or("", |head| head[1].trim()).to_string();
        let mut rest = text[head.map_or(0, |head| head[0].len())..].to_string();
        if title.is_empty() {
            faults.push("the first line is the title: `# <the outcome in a few words>`".into());
        }
        let due = match take(&mut rest, "Due").map(|day| (day_of(&day), day)) {
            None => Due::Unsaid,
            Some((_, day)) if day.eq_ignore_ascii_case("none") => Due::Never,
            Some((Some(day), _)) => {
                if day < today {
                    faults.push(format!("the due date {day} is in the past"));
                }
                Due::On(day)
            }
            Some((None, day)) => {
                faults.push(format!("the due date is a day, `Due: YYYY-MM-DD`, not `{day}`"));
                Due::Never
            }
        };
        let [short, plain] = ["Short", "Plain"].map(|key| take(&mut rest, key).unwrap_or_default());
        faults.extend(words_faults(&short, &plain));
        let mut parts = SECTION.split(&rest);
        let outcome = parts.next().unwrap_or("").trim();
        if outcome.is_empty() || outcome.starts_with('<') {
            faults.push("the outcome is missing: one sentence after the title says what is true when it is done".into());
        }
        let sections: Vec<(&str, &str)> = parts.map(|part| part.split_once('\n').unwrap_or((part, ""))).collect();
        let needed =
            [("Done when", "a command or a result that a person can see, for each proof"), ("In scope", "each behaviour it delivers")];
        for (name, why) in needed {
            if !sections.iter().any(|(title, text)| title.trim().eq_ignore_ascii_case(name) && has_items(text)) {
                faults.push(format!("`## {name}` is missing or empty: list {why}"));
            }
        }
        if is_bucket(&title) {
            faults.push(format!("`{BUCKET}` is pulsar's own milestone: it is never written here"));
        }
        faults.extend(strict::of_milestone(&rest).err().map(|fault| format!("`## How to work`: {fault}")));
        // The default branch is not known here. A choice of it is refused anyway: it is not under `agents/pulsar/`.
        faults.extend(Way::of_text(&rest, "main").err().map(|fault| fault.to_string()));
        if !faults.is_empty() {
            return Err(faults);
        }
        // The two lines stand first, so that a person reads them on GitHub too.
        let description = format!("**Short name:** {short}\n\n**In plain words:** {plain}\n\n{}", without_words(&rest));
        Ok(Milestone { title, description, due })
    }
}

/// The value of the first line `<key>: ...`, which is taken out of the text.
fn take(text: &mut String, key: &str) -> Option<String> {
    let found = pattern(&format!(r"(?m)^{key}:[ \t]*(.*)\n?")).captures(text)?;
    let (range, value) = (found.get(0)?.range(), found[1].trim().to_string());
    text.replace_range(range, "");
    Some(value)
}

fn day_of(text: &str) -> Option<Date> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$"));
    text.parse().ok().filter(|_| DAY.is_match(text))
}

/// Whether a section lists something besides the places that the template leaves open, such as `- <a result>`.
fn has_items(text: &str) -> bool {
    let mut items = text.lines().filter_map(|line| line.strip_prefix(['-', '*'])?.strip_prefix(' ')).map(str::trim);
    items.any(|item| !item.is_empty() && !(item.starts_with('<') && item.ends_with('>')))
}

/// What is wrong with the short name and the plain sentence.
fn words_faults(short: &str, plain: &str) -> Vec<String> {
    static SECOND: LazyLock<Regex> = LazyLock::new(|| pattern(r"[.!?]\s+\S"));
    let (mut out, words) = (Vec::new(), |text: &str| text.split_whitespace().count());
    if short.is_empty() {
        out.push(format!("the short name is missing: a line `Short: <{SHORT_WORDS} words at most>` after the title"));
    } else if words(short) > SHORT_WORDS || short.chars().count() > SHORT_CHARS {
        out.push(format!("the short name is {SHORT_WORDS} words and {SHORT_CHARS} characters at most, not `{short}`"));
    }
    if plain.is_empty() {
        out.push(
            "the plain sentence is missing: a line `Plain: <one sentence that a person outside the project understands>` after the title"
                .into(),
        );
    } else if words(plain) > PLAIN_WORDS || SECOND.is_match(plain) {
        out.push(format!("the plain sentence is one sentence of {PLAIN_WORDS} words at most"));
    }
    out
}

fn without_words(description: &str) -> String {
    static LINES: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\*\*(Short name|In plain words):\*\*[ \t]*\S.*$"));
    LINES.replace_all(description, "").trim().to_string()
}

fn rank_line() -> &'static Regex {
    static RANK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)\n*^Rank:[ \t]*(\d{1,3})[ \t]*$"));
    &RANK
}

/// The owner's ranking, the last line of a milestone's text: 1 goes first, and equal ranks are equally important. None: it
/// comes after them, by its due date.
pub fn rank_of(milestone: &data::Milestone) -> Option<u32> {
    let text = milestone.description.as_deref().unwrap_or("").replace("\r\n", "\n");
    rank_line().captures(&text)?[1].parse().ok().filter(|rank| *rank > 0)
}

/// The owner's ranking in the words of a prompt, "" when there is none.
pub fn ranking(milestones: &[data::Milestone]) -> String {
    let mut ranked: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for one in milestones.iter().filter(|one| one.state.as_deref() != Some("closed") && !is_bucket(&one.title)) {
        if let Some(rank) = rank_of(one) {
            ranked.entry(rank).or_default().push(format!("#{} \"{}\"", one.number, one.title));
        }
    }
    if ranked.is_empty() {
        return String::new();
    }
    let order: Vec<String> = ranked.values().zip(1..).map(|(names, at)| format!("{at}. {}", names.join(" and "))).collect();
    format!(
        "The owner ranks the milestones, and this takes the place of their due dates: {}. Those that share a number are equally important, \
         so bring them forward evenly. One that is not named comes after them, by its due date.",
        order.join("; ")
    )
}

/// What a run goes for in place of the ranking, by the word in the list of preferred milestones: the word, the order for that
/// run, and the same as a wish for the planner of another one.
const ORDERS: [(&str, &str, &str); 3] = [
    (
        "*any",
        "Choose what you think helps the project most now, from any open milestone, and say in your report why you chose it.",
        "what helps the project most now",
    ),
    (
        "*fast",
        "Go for the most merged work in the time there is: small tasks first that depend on nothing and touch different files, and cut a \
         large one into such parts. The checks and the review stay as strict as always.",
        "the most merged work: small tasks that depend on nothing and touch different files",
    ),
    (
        "*even",
        "Bring all open milestones forward evenly: take the next task from the milestone with the smallest part of its issues done, and \
         give the next task to another milestone.",
        "all open milestones forward evenly",
    ),
];

/// The word of such an order, when there is one of this name.
pub fn order_named(name: &str) -> Option<&'static str> {
    ORDERS.iter().map(|(word, ..)| *word).find(|word| *word == name)
}

/// What a run with this order wants, in words for another one.
pub fn wish_of(order: &str) -> Option<&'static str> {
    ORDERS.iter().find(|(word, ..)| *word == order).map(|(.., wish)| *wish)
}

/// What the person would like to see move in a run, in the words of a prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preference {
    pub words: String,
    /// The order, by its word, that takes the place of the owner's ranking.
    pub order: Option<&'static str>,
    /// The preferred milestones, by title. `pulsar issues` lists their tasks first.
    pub names: Vec<String>,
    /// What a run is for alone. The runner refuses each other task to its sessions.
    pub only: Option<Only>,
}

/// What a run for one thing alone is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Only {
    /// A task, by the number of its issue.
    Task(u64),
    /// A goal, by the number of its milestone. Its `Prio:CRITICAL` issues are left to the other runs.
    Goal(u64),
}

impl Only {
    /// The task of a run for one task alone.
    pub fn task(self) -> Option<u64> {
        match self {
            Only::Task(task) => Some(task),
            Only::Goal(_) => None,
        }
    }
}

/// Whether a run for one goal alone may work on this issue.
pub fn of_goal(issue: &data::Issue, goal: u64) -> bool {
    issue.milestone.as_ref().is_some_and(|one| one.number == goal) && !issue.label_names().contains(&CRITICAL)
}

/// The label of an issue that comes before all milestone work.
pub const CRITICAL: &str = "Prio:CRITICAL";

/// The open goal that a person or a supervisor named, by the number of its milestone or by its title. A run can be for a
/// goal of the person alone: not for one that an app made, and not for `Issueless`.
pub fn goal_named(gh: &Gh, name: &str) -> Result<data::Milestone> {
    let all: Vec<data::Milestone> = gh.all("/milestones?state=all")?;
    let number = name.strip_prefix('#').unwrap_or(name).parse::<u64>().ok();
    let found = all.iter().find(|one| Some(one.number) == number).or_else(|| all.iter().find(|one| one.title.eq_ignore_ascii_case(name)));
    let Some(goal) = found else {
        return fail("there is no such goal here: name an open milestone by its number or its title");
    };
    let number = goal.number;
    if goal.state.as_deref() == Some("closed") {
        return fail(format!("goal #{number} is closed: open its milestone again on GitHub, or name another one"));
    }
    if is_bucket(&goal.title) {
        return fail(format!("`{BUCKET}` is pulsar's own milestone, and no goal to run for: name one of yours"));
    }
    if goal.creator.as_ref().is_some_and(|by| by.kind == "Bot" || by.login.ends_with("[bot]")) {
        return fail(format!("an app made milestone #{number}, so it is no goal of yours: name one of your own"));
    }
    Ok(goal.clone())
}

impl Preference {
    /// Of a constellation's list `prefer`. It changes which task is taken first, never whether one is taken.
    pub fn of(names: &[String]) -> Preference {
        let names: Vec<&str> = names.iter().map(|name| name.trim()).filter(|name| !name.is_empty()).collect();
        let Some(first) = names.first() else { return Preference::default() };
        if let Some((word, order, _)) = ORDERS.iter().find(|(word, ..)| word == first) {
            let words = format!(
                "In this run the ranks and due dates of milestones and the numbers of issues set no order. {order} A red branch, review \
                 rounds, a cut session and `Prio:CRITICAL` keep their place."
            );
            return Preference { words, order: Some(word), ..Preference::default() };
        }
        let words = format!(
            "The owner prefers progress on these milestones in this run: {}. They go before the ranking, and `pulsar issues` lists their \
             tasks first (see \"Preferences\" in the protocol). When they have nothing ready, take other work.",
            names.join("; ")
        );
        Preference { words, names: names.iter().map(ToString::to_string).collect(), ..Preference::default() }
    }
}

/// The lines of `pulsar issues` for a run that prefers these milestones: `Prio:CRITICAL`, then their tasks in the order of the
/// names, then the rest as it was. With no task of these names, nothing moves.
pub fn preferred_first(mut lines: Vec<String>, names: &[String]) -> Vec<String> {
    // A task is `#<number> [<milestone>] [<labels>] <title>`. The title is last, so what a title says moves nothing.
    let task = |line: &str| line.strip_prefix('#').and_then(|line| line.split_once('[')).map(|(_, of)| of.to_string());
    let named = |of: &str| {
        let is = |name: &String| {
            let (title, rest) = of.split_at_checked(name.len()).unwrap_or_default();
            title.eq_ignore_ascii_case(name) && rest.starts_with("] [")
        };
        names.iter().position(is)
    };
    let critical = |of: &str| {
        let labels = of.split_once("] [").and_then(|(_, rest)| rest.split_once("] "));
        labels.is_some_and(|(labels, _)| labels.split(", ").any(|label| label == CRITICAL))
    };
    if lines.iter().any(|line| task(line).is_some_and(|of| named(&of).is_some())) {
        // The sort keeps the order among equals. A line that is no task, such as what is left out, stays last.
        lines.sort_by_cached_key(|line| match task(line) {
            Some(of) if critical(&of) => (0, 0),
            Some(of) => named(&of).map_or((2, 0), |at| (1, at)),
            None => (3, 0),
        });
    }
    lines
}

fn with_rank(description: &str, rank: Option<u32>) -> String {
    let text = rank_line().replace_all(description, "").trim_end().to_string();
    rank.map_or(text.clone(), |rank| format!("{text}\n\nRank: {rank}"))
}

/// Title, text, day and state, in the form that the runner compares after a session.
pub fn words_in(milestone: &data::Milestone) -> [String; 4] {
    let day: String = milestone.due_on.as_deref().unwrap_or("").chars().take(10).collect();
    let text = milestone.description.as_deref().unwrap_or("").replace("\r\n", "\n");
    [milestone.title.clone(), text, day, milestone.state.clone().filter(|state| !state.is_empty()).unwrap_or_else(|| "open".into())]
}

/// Create a milestone, or put this one in the place of milestone `number`. The answer is its address.
pub fn write(computer: &Computer, gh: &Gh, milestone: &Milestone, number: Option<u64>) -> Result<String> {
    let refused = |fault: Fault| fault.after("GitHub did not take the milestone");
    let mut sent = json!({"title": milestone.title, "description": milestone.description});
    match milestone.due {
        Due::On(day) => sent["due_on"] = noon(day),
        Due::Never if number.is_some() => sent["due_on"] = Value::Null,
        _ => {}
    }
    let made = match number {
        None => gh.post("/milestones", &sent).map_err(refused)?,
        Some(number) => {
            let path = format!("/milestones/{number}");
            let before: data::Milestone = gh.get(&path).map_err(refused)?;
            keep(computer, number, &before)?;
            let text = way::rewritten(computer, &before, &milestone.description)?;
            sent["description"] = with_rank(&text, rank_of(&before)).into();
            gh.patch(&path, &sent).map_err(refused)?
        }
    };
    let made = note(computer, made).map_err(refused)?;
    way::vouch(computer, &made)?;
    Ok(made.html_url)
}

/// GitHub stores midnight as the day before.
fn noon(day: Date) -> Value {
    format!("{day}T12:00:00Z").into()
}

/// Note GitHub's answer to a change that the person made with pulsar: the runner does not take it for a session's change then.
fn note(computer: &Computer, answer: Value) -> Result<data::Milestone> {
    let made: data::Milestone = data::read(answer, "the milestone, which it took,")?;
    if let Some(id) = made.id {
        files::write_whole(&noted(computer, id), &json!(words_in(&made)).to_string())?;
    }
    Ok(made)
}

/// The [`words_in`] a milestone as the person left it with pulsar the last time, None when they never changed it so.
pub fn left_by_the_person(computer: &Computer, milestone: &data::Milestone) -> Option<[String; 4]> {
    let text = files::text(&noted(computer, milestone.id?)).ok()??;
    serde_json::from_str(&text).ok()
}

fn noted(computer: &Computer, id: u64) -> PathBuf {
    computer.state.join("milestones").join(format!("{id}.json"))
}

/// Write the owner's ranking: groups of milestones, the first group first. One that is not open, and `Issueless`, get no rank.
pub fn set_ranks(computer: &Computer, gh: &Gh, order: &[Vec<u64>]) -> Result<()> {
    let open: Vec<data::Milestone> = gh.all("/milestones?state=open")?;
    for (rank, group) in (1..).zip(order) {
        for one in open.iter().filter(|one| group.contains(&one.number) && !is_bucket(&one.title) && rank_of(one) != Some(rank)) {
            let text = with_rank(&one.description.as_deref().unwrap_or("").replace("\r\n", "\n"), Some(rank));
            note(computer, gh.patch(&format!("/milestones/{}", one.number), &json!({"description": text}))?)?;
        }
    }
    Ok(())
}

/// The person puts the question off until the goal is done. The choice is kept in the milestone, so it holds on each computer.
pub fn ask_when_done(computer: &Computer, gh: &Gh, number: u64) -> Result<()> {
    let path = format!("/milestones/{number}");
    let before: data::Milestone = gh.get(&path)?;
    if before.state.as_deref() == Some("closed") {
        return fail(format!("milestone {number} is closed"));
    }
    let text = way::when_done(computer, &before)?;
    keep(computer, number, &before)?;
    let text = with_rank(&text, rank_of(&before));
    let made = note(computer, gh.patch(&path, &json!({"description": text}))?)?;
    way::vouch(computer, &made)
}

/// The three choices that a person changes. None: as it is. An empty branch: the usual one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub branch: Option<String>,
    pub next: Option<String>,
    pub ask: Option<Ask>,
}

/// Write the choices of a goal's way, for the person. `default` is the default branch, and `usual` the one of a goal that
/// chooses none. Each branch is checked before anything is read or written, so a refused one changes nothing.
pub fn set_way(computer: &Computer, gh: &Gh, number: u64, choices: &Choices, default: &str, usual: &str) -> Result<()> {
    for branch in [&choices.branch, &choices.next].into_iter().flatten().filter(|branch| !branch.is_empty()) {
        Collection::of(branch, default)?;
    }
    let path = format!("/milestones/{number}");
    let before: data::Milestone = gh.get(&path)?;
    if before.state.as_deref() == Some("closed") {
        return fail(format!("milestone {number} is closed, so nothing was written"));
    }
    if is_bucket(&before.title) {
        return fail(format!("`{BUCKET}` is pulsar's own milestone: it chooses no branch"));
    }
    if before.creator.as_ref().is_some_and(|by| by.kind == "Bot" || by.login.ends_with("[bot]")) {
        return fail(format!("an app made milestone {number}, so its choices count for nothing. Make one of your own"));
    }
    let lines = lines_of(&way::counted(computer, None, &before)?, choices, default, usual)?;
    keep(computer, number, &before)?;
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let text = with_rank(&way::with_choices(before.description.as_deref().unwrap_or(""), &lines), rank_of(&before));
    let made = note(computer, gh.patch(&path, &json!({"description": text}))?)?;
    way::vouch(computer, &made)
}

/// The lines at the end of the text, from those that count now and what the person chose. The usual choice writes none.
fn lines_of(counted: &str, choices: &Choices, default: &str, usual: &str) -> Result<Vec<String>> {
    // A line that cannot be read is repaired by naming all three.
    let all = choices.branch.is_some() && choices.next.is_some() && choices.ask.is_some();
    let now = if all { Way::default() } else { Way::of_text(counted, default)? };
    let of = |chosen: &Option<String>, now: Option<Collection>| match chosen {
        Some(branch) => branch.clone(),
        None => now.map_or_else(String::new, |branch| branch.branch().to_string()),
    };
    let (branch, mut next) = (of(&choices.branch, now.collect), of(&choices.next, now.next));
    // The runner carries on only a branch of the goal's own. A `Next:` without one would promise what never happens.
    if !carried_on(&branch, usual) {
        if choices.next.as_ref().is_some_and(|chosen| !chosen.is_empty()) {
            return fail(format!(
                "nothing was written: the usual branch `{usual}` goes into `{default}` only. Give the goal a branch of its own \
                 to choose where its work goes next"
            ));
        }
        next = String::new();
    }
    let ask = choices.ask.unwrap_or(now.ask);
    let mut lines: Vec<String> = [("Branch", &branch), ("Next", &next)]
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| format!("{key}: {value}"))
        .collect();
    if ask != Ask::default() {
        lines.push(format!("Ask: {}", ask.word()));
    }
    Way::of_text(&lines.join("\n"), default)?;
    Ok(lines)
}

/// Change the due date alone. None: it has none any more.
pub fn set_due(computer: &Computer, gh: &Gh, number: u64, day: Option<Date>) -> Result<()> {
    if let Some(day) = day.filter(|day| *day < today()) {
        return fail(format!("the due date {day} is in the past"));
    }
    let path = format!("/milestones/{number}");
    keep(computer, number, &gh.get(&path)?)?;
    note(computer, gh.patch(&path, &json!({"due_on": day.map(noon)}))?)?;
    Ok(())
}

/// An issue in a list, or a pull request, which GitHub lists among them.
#[derive(Deserialize)]
struct Listed {
    number: u64,
    pull_request: Option<Value>,
}

fn open_issues_of(gh: &Gh, milestone: &str) -> Result<Vec<u64>> {
    let all: Vec<Listed> = gh.all(&format!("/issues?state=open&milestone={milestone}"))?;
    Ok(all.into_iter().filter(|one| one.pull_request.is_none()).map(|one| one.number).collect())
}

/// The owner closes a milestone. The answer is how many open issues went to `Issueless`.
pub fn close(computer: &Computer, gh: &Gh, number: u64) -> Result<usize> {
    let path = format!("/milestones/{number}");
    let kept = keep(computer, number, &gh.get(&path)?)?;
    let issues = open_issues_of(gh, &number.to_string())?;
    if !issues.is_empty() {
        let list: String = issues.iter().map(|issue| format!("{issue}\n")).collect();
        files::write_whole(&kept.with_extension("issues"), &list)?;
    }
    note(computer, gh.patch(&path, &json!({"state": "closed"}))?)?;
    fill_the_bucket(gh)
}

/// Each open issue with no open milestone goes to `Issueless`, also after its own was closed or deleted. `Issueless` is always
/// there: it is opened or made again. The answer is how many issues moved.
pub fn fill_the_bucket(gh: &Gh) -> Result<usize> {
    let all: Vec<data::Milestone> = gh.all("/milestones?state=all")?;
    let closed = |one: &data::Milestone| one.state.as_deref() == Some("closed");
    let mut left = open_issues_of(gh, "none")?;
    for one in all.iter().filter(|one| closed(one) && !is_bucket(&one.title) && one.open_issues > 0) {
        left.extend(open_issues_of(gh, &one.number.to_string())?);
    }
    let bucket = match all.iter().find(|one| is_bucket(&one.title)) {
        Some(bucket) => {
            if closed(bucket) {
                gh.patch(&format!("/milestones/{}", bucket.number), &json!({"state": "open"}))?;
            }
            bucket.number
        }
        None => {
            let made = gh.post("/milestones", &json!({"title": BUCKET, "description": ISSUELESS}))?;
            made["number"].as_u64().ok_or_else(|| Fault::new(format!("GitHub did not say the number of the new milestone `{BUCKET}`")))?
        }
    };
    for issue in &left {
        gh.patch(&format!("/issues/{issue}"), &json!({"milestone": bucket}))?;
    }
    Ok(left.len())
}

/// A milestone as `pulsar milestone edit` reads it: the two lines that GitHub has in bold get their keys back.
pub fn file_of(milestone: &data::Milestone) -> String {
    let [title, mut text, due, _] = words_in(milestone);
    for (shown, key) in [("**Short name:**", "Short:"), ("**In plain words:**", "Plain:")] {
        text = text.replacen(shown, key, 1);
    }
    format!("# {title}\n\nDue: {}\n\n{text}\n", if due.is_empty() { "none" } else { &due })
}

/// Keep the milestone as it is in a file, before pulsar changes it: `pulsar milestone edit <n> <file>` puts the text back.
/// The answer is that file.
fn keep(computer: &Computer, number: u64, milestone: &data::Milestone) -> Result<PathBuf> {
    if is_bucket(&milestone.title) {
        return fail(format!("milestone {number} is `{BUCKET}`, pulsar's own: it is never edited"));
    }
    let short: String = slug(&milestone.title).chars().take(40).collect();
    let name = format!("{number}-{short}-{}.md", Zoned::now().strftime("%Y%m%d-%H%M%S-%6f"));
    let kept = computer.state.join("milestones/before").join(name);
    files::write_whole(&kept, &file_of(milestone))?;
    computer.tell(format!("the milestone as it was: {}", kept.display()));
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = "# Export works\nShort: Export the list\nPlain: A user can save the list.\nDue: 2099-03-01\n\nA user can save it.\n\n\
                         ## Done when\n- `app export` writes a file\n\n## In scope\n- CSV\n";

    fn read(text: &str) -> Result<Milestone> {
        Milestone::read(text, jiff::civil::date(2026, 12, 24))
    }

    #[test]
    fn a_whole_file_is_read_and_each_gap_is_named() {
        let milestone = read(WHOLE).expect("a milestone");
        assert_eq!((milestone.title.as_str(), milestone.due), ("Export works", Due::On(jiff::civil::date(2099, 3, 1))));
        assert!(
            milestone.description.starts_with("**Short name:** Export the list\n\n**In plain words:** A user can save the list.\n\nA user")
        );
        assert!(!milestone.description.contains("Due:"));
        assert_eq!(read(&WHOLE.replace('\n', "\r\n")), Ok(milestone));
        assert_eq!(read(&WHOLE.replace("2099-03-01", "none")).map(|one| one.due), Ok(Due::Never));
        assert_eq!(read(&WHOLE.replace("Due: 2099-03-01\n", "")).map(|one| one.due), Ok(Due::Unsaid));
        let gaps = [
            ("- CSV", "- CSV\n\n## How to work\n- Finish line: ajar", "`closed` or `open`"),
            ("- CSV", "- <each behaviour>", "`## In scope`"),
            ("2099-03-01", "2099-3-1", "the due date is a day"),
            ("# Export", "Export", "the title"),
            ("- CSV\n", "- CSV\n\nBranch: main\n", "can collect no work"),
        ];
        for (whole, gap, named) in gaps {
            assert!(read(&WHOLE.replacen(whole, gap, 1)).is_err_and(|fault| fault.to_string().contains(named)), "{gap}");
        }
    }

    #[test]
    fn a_plain_sentence_of_two_is_refused() {
        let said = read(&WHOLE.replace("A user can save the list.", "A user can save the list. And more."));
        assert!(said.as_ref().is_err_and(|fault| fault.to_string().contains("plain sentence is one sentence")), "{said:?}");
    }

    #[test]
    fn the_ranking_names_open_milestones_in_the_owners_order() {
        let one = |number: u64, title: &str, rank: u32, state: &str| data::Milestone {
            number,
            title: title.into(),
            description: Some(if rank == 0 { "Text.".into() } else { format!("Text.\n\nRank: {rank}") }),
            state: Some(state.into()),
            ..data::Milestone::default()
        };
        let all = [
            one(1, "Old", 1, "closed"),
            one(2, "Later", 7, "open"),
            one(3, "Now", 2, "open"),
            one(4, "Also now", 2, "open"),
            one(5, "None", 0, "open"),
            one(6, BUCKET, 1, "open"),
        ];
        let words = ranking(&all);
        assert!(words.contains(r##"due dates: 1. #3 "Now" and #4 "Also now"; 2. #2 "Later". Those"##), "{words}");
        assert_eq!(ranking(&all[4..]), "");
    }

    #[test]
    fn a_preference_is_words_and_one_of_the_orders_replaces_the_ranking() {
        let of = |names: &[&str]| Preference::of(&names.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(of(&[""]), Preference::default());
        let named = of(&["Export", "Import"]);
        assert!(named.words.contains("in this run: Export; Import. They go before the ranking") && named.order.is_none());
        let fast = of(&["*fast"]);
        assert!(fast.words.contains("set no order. Go for the most merged work") && fast.order == Some("*fast"));
    }

    #[test]
    fn preferred_milestones_go_first_after_what_is_critical() {
        let lines: Vec<String> = [
            "#1     [Alpha] [ready-for-agent] One",
            "#2     [Beta] [ready-for-agent] Two [Gamma] [Prio:CRITICAL] ",
            "#3     [Gamma] [ready-for-agent] Three",
            "#4     [Issueless] [bug, Prio:CRITICAL] Four",
            "#5     [Gamma] [ready-for-agent] Five",
            "left out, another agent works on them: #6",
        ]
        .map(String::from)
        .into();
        let order = |names: &[&str]| {
            let names = Preference::of(&names.iter().map(ToString::to_string).collect::<Vec<_>>()).names;
            let sorted = preferred_first(lines.clone(), &names);
            sorted.iter().map(|line| line[..2].to_string()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(order(&["Gamma", "beta"]), "#4 #3 #5 #2 #1 le");
        for none in [&[][..], &["*any"], &["*fast"], &["*even"], &["Bet"], &["no open one"]] {
            assert_eq!(order(none), "#1 #2 #3 #4 #5 le", "{none:?}");
        }
    }

    #[test]
    fn an_edit_keeps_the_rank() {
        let ranked = data::Milestone { description: Some("Text.\r\n\r\nRank: 2\r\n".into()), ..data::Milestone::default() };
        assert_eq!(rank_of(&ranked), Some(2));
        assert_eq!(with_rank("New.\n\nRank: 7", rank_of(&ranked)), "New.\n\nRank: 2");
        assert_eq!(with_rank("New.", None), "New.");
    }
}
