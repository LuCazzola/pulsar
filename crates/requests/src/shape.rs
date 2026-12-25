//! The fixed list of requests, one type for each. [`Request::read`] checks the bytes key by key, and nothing else makes a [`Name`],
//! a [`Number`] or a [`Words`]. So an [`Act`] that exists has passed.
use std::fmt;
use std::ops::Deref;
use std::sync::LazyLock;

use base::Table;
use base::text::pattern;
use github::milestones;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use regex::Regex;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use crate::No;

/// Of one request.
pub const BYTES_MOST: usize = 20_000;
pub(crate) const VALID: SignedDuration = SignedDuration::from_hours(24);
/// How far the clock of a phone may be ahead.
pub(crate) const AHEAD: SignedDuration = SignedDuration::from_mins(15);

/// The name of a constellation, an agent, a mark or a coding agent: small letters, digits and `-`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(String);

/// The number of an issue, a pull request or a milestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Number(u64);

/// What a person wrote, in the length that its place takes, and without control characters but the tab and the new line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words(String);

/// The id of a request or a talk. The page makes it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Id(String);

impl Number {
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for Number {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(to)
    }
}

macro_rules! reads_as_text {
    ($($type:ident)*) => {$(
        impl Deref for $type {
            type Target = str;
            fn deref(&self) -> &str {
                &self.0
            }
        }
        impl fmt::Display for $type {
            fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str(&self.0)
            }
        }
    )*};
}
reads_as_text!(Name Words Id);

impl Id {
    pub fn of(text: &str) -> Option<Id> {
        static ID: LazyLock<Regex> = LazyLock::new(|| pattern("^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$"));
        ID.is_match(text).then(|| Id(text.into()))
    }
}

/// The question that an answer goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    Issue(Number),
    Merge(Number),
}

/// A thing in the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Issue(Number),
    Pull(Number),
}

/// What an interview is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    NewMilestone,
    Milestone(Number),
}

/// What a restless run goes for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prefer {
    Ranking,
    /// One of the orders that take the place of the ranking, such as `*fast`.
    Order(&'static str),
    Milestone(Number),
}

/// A setting with its new value. There is no other one that the page can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    On(bool),
    Schedule(String),
    OfAgent(Name, AgentSetting),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSetting {
    Harness(Name),
    Model(String),
    Effort(String),
    Method(String),
    MaxMinutes(u64),
    MaxTasks(u64),
}

/// All that the page can ask for.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Pause,
    Resume,
    /// `head` is what the person saw: the sum of the question, or the commit.
    Answer {
        ask: Question,
        value: Words,
        head: String,
    },
    Set {
        constellation: Name,
        setting: Setting,
    },
    RunOnce {
        constellation: Name,
    },
    Restless {
        constellation: Name,
        until: Timestamp,
        prefer: Prefer,
    },
    Stop {
        constellation: Name,
    },
    StopRound {
        constellation: Name,
    },
    StopUndo {
        constellation: Name,
    },
    ConstellationAdd {
        constellation: Name,
        does: Words,
        schedule: String,
        agents: Vec<Name>,
    },
    /// None: the usual ones again.
    ConstellationAgents {
        constellation: Name,
        agents: Vec<Name>,
    },
    ConstellationRemove {
        constellation: Name,
    },
    ConstellationBack {
        constellation: Name,
    },
    /// No mark: the line that takes every other task.
    TaskLine {
        number: Number,
        mark: Option<Name>,
    },
    /// Groups of milestones, the first group first.
    Rank {
        order: Vec<Vec<Number>>,
    },
    MilestoneClose {
        number: Number,
    },
    MilestoneDue {
        number: Number,
        due: Option<Date>,
    },
    TalkStart {
        talk: Id,
        about: About,
        wish: Words,
    },
    TalkAnswer {
        talk: Id,
        count: u64,
        value: Words,
    },
    TalkCreate {
        talk: Id,
    },
    TalkCancel {
        talk: Id,
    },
    /// `at` is a second of a clip.
    AskAbout {
        item: Item,
        text: Words,
        at: Option<f64>,
    },
    JobStop {
        job: String,
    },
    JobAsk {
        job: String,
        text: Words,
    },
}

/// A request that passed. Who may send it is a question of [`crate::inbox`].
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Its word in the page's list, for the log and the results.
    pub kind: &'static str,
    pub act: Act,
}

/// Each request with its own keys, beside `v`, `id`, `made` and `do`, which all have.
const KINDS: [(&str, &[&str]); 24] = [
    ("pause", &[]),
    ("resume", &[]),
    ("answer", &["ask", "value", "head"]),
    ("set", &["constellation", "agent", "key", "value"]),
    ("run-once", &["constellation"]),
    ("restless", &["constellation", "until", "prefer"]),
    ("stop", &["constellation"]),
    ("stop-round", &["constellation"]),
    ("stop-undo", &["constellation"]),
    ("constellation-add", &["constellation", "does", "schedule", "agents"]),
    ("constellation-agents", &["constellation", "agents"]),
    ("constellation-remove", &["constellation"]),
    ("constellation-back", &["constellation"]),
    ("task-line", &["number", "mark"]),
    ("rank", &["order"]),
    ("milestone-close", &["number"]),
    ("milestone-due", &["number", "due"]),
    ("talk-start", &["talk", "about", "wish"]),
    ("talk-answer", &["talk", "count", "value"]),
    ("talk-create", &["talk"]),
    ("talk-cancel", &["talk"]),
    ("ask-about", &["item", "text", "at"]),
    ("job-stop", &["job"]),
    ("job-ask", &["job", "text"]),
];

impl Request {
    /// The request in these bytes, or what is wrong with it. `pushed` is GitHub's time of the push. Both times count, that and the
    /// page's own, so an old request that somebody sends again stays old.
    pub fn read(data: &[u8], id: &Id, pushed: Timestamp, now: Timestamp) -> Result<Request, No> {
        if data.len() > BYTES_MOST {
            return No::because("The request is too long.");
        }
        let given = match serde_json::from_slice(data).map(|Once(value)| value) {
            Err(_) => return No::because("The request is not readable JSON."),
            Ok(Value::Object(given)) if given.get("v").and_then(Value::as_u64) == Some(1) => given,
            Ok(_) => return No::because("The request is not of version 1."),
        };
        if given.get("id").and_then(Value::as_str) != Some(id) {
            return No::because("The request's id is not the name of its file.");
        }
        let kind = given.get("do").and_then(Value::as_str);
        let Some((kind, own)) = KINDS.iter().find(|(one, _)| Some(*one) == kind) else {
            return No::because("Pulsar does not know this request.");
        };
        let wanted: Vec<&str> = ["v", "id", "made", "do"].iter().chain(*own).copied().collect();
        let missing = || wanted.iter().copied().filter(|key| !given.contains_key(*key));
        match given.keys().map(String::as_str).filter(|key| !wanted.contains(key)).min() {
            Some(odd) => {
                let first = missing().chain([odd]).min().unwrap_or(odd);
                return No::because(format!("The request has the wrong keys: {}.", first.chars().take(40).collect::<String>()));
            }
            None if missing().next().is_some() => {
                return No::because("The page is older than pulsar on this computer. Load the page again, then send it once more.");
            }
            None => {}
        }
        let act = act(kind, &Keys(&given)).map_err(|Wrong(key)| No(format!("The request's {key} is not valid.")))?;
        let Some(made) = made(&given) else { return No::because("The request has no valid time.") };
        if now.duration_since(made.min(pushed)) > VALID {
            return No::because("The request is older than 24 hours, so it was dropped. Send it again.");
        }
        if made.duration_since(now) > AHEAD {
            return No::because("The request comes from the future: check the clock of the phone or of the computer.");
        }
        Ok(Request { kind, act })
    }
}

/// The page's own time of a request, which puts its requests in their order before they are read.
pub(crate) fn made_in(data: &[u8]) -> Option<Timestamp> {
    made(&serde_json::from_slice(data).ok()?)
}

fn made(given: &Table) -> Option<Timestamp> {
    moment(given.get("made")?)
}

/// The key whose value does not fit.
struct Wrong(&'static str);

struct Keys<'a>(&'a Table);

impl Keys<'_> {
    fn take<T>(&self, key: &'static str, check: impl Fn(&Value) -> Option<T>) -> Result<T, Wrong> {
        self.0.get(key).and_then(check).ok_or(Wrong(key))
    }
}

/// The values are looked at in the order of the request's keys, so the first wrong one is named.
fn act(kind: &str, keys: &Keys) -> Result<Act, Wrong> {
    let constellation = || keys.take("constellation", name);
    let talk = || keys.take("talk", |value| Id::of(value.as_str()?));
    let job = || keys.take("job", matching(&JOB));
    Ok(match kind {
        "pause" => Act::Pause,
        "resume" => Act::Resume,
        "answer" => Act::Answer {
            ask: keys.take("ask", |value| one_of(value, [("issue-", Question::Issue), ("merge-", Question::Merge)]))?,
            value: keys.take("value", words(1, 4000))?,
            head: keys.take("head", matching(&HEAD))?,
        },
        "set" => {
            let constellation = constellation()?;
            let agent = keys.take("agent", |value| if value.is_null() { Some(None) } else { name(value).map(Some) })?;
            Act::Set { constellation, setting: setting(agent, keys)? }
        }
        "run-once" => Act::RunOnce { constellation: constellation()? },
        "restless" => {
            Act::Restless { constellation: constellation()?, until: keys.take("until", moment)?, prefer: keys.take("prefer", prefer)? }
        }
        "stop" => Act::Stop { constellation: constellation()? },
        "stop-round" => Act::StopRound { constellation: constellation()? },
        "stop-undo" => Act::StopUndo { constellation: constellation()? },
        "constellation-add" => Act::ConstellationAdd {
            constellation: keys.take("constellation", |value| name(value).filter(|name| name.len() <= SHORT))?,
            does: keys.take("does", words(0, 200))?,
            schedule: keys.take("schedule", schedule)?,
            agents: keys.take("agents", |value| agents(value).filter(|agents| !agents.is_empty()))?,
        },
        "constellation-agents" => Act::ConstellationAgents { constellation: constellation()?, agents: keys.take("agents", agents)? },
        "constellation-remove" => Act::ConstellationRemove { constellation: constellation()? },
        "constellation-back" => Act::ConstellationBack { constellation: constellation()? },
        "task-line" => {
            let mark = |value: &Value| if value == "" { Some(None) } else { name(value).filter(|mark| mark.len() <= SHORT).map(Some) };
            Act::TaskLine { number: keys.take("number", number)?, mark: keys.take("mark", mark)? }
        }
        "rank" => Act::Rank { order: keys.take("order", order)? },
        "milestone-close" => Act::MilestoneClose { number: keys.take("number", number)? },
        "milestone-due" => Act::MilestoneDue { number: keys.take("number", number)?, due: keys.take("due", day)? },
        "talk-start" => Act::TalkStart {
            talk: talk()?,
            about: keys.take("about", |value| match value.as_str() {
                Some("new") => Some(About::NewMilestone),
                Some(text) => numbered(text).map(About::Milestone),
                None => number(value).map(About::Milestone),
            })?,
            wish: keys.take("wish", words(1, 2000))?,
        },
        "talk-answer" => {
            Act::TalkAnswer { talk: talk()?, count: keys.take("count", within(0, 1000))?, value: keys.take("value", words(1, 4000))? }
        }
        "talk-create" => Act::TalkCreate { talk: talk()? },
        "talk-cancel" => Act::TalkCancel { talk: talk()? },
        "ask-about" => Act::AskAbout {
            item: keys.take("item", |value| one_of(value, [("issue-", Item::Issue), ("pull-", Item::Pull)]))?,
            text: keys.take("text", words(1, 4000))?,
            at: keys.take("at", |value| match value {
                Value::Null => Some(None),
                _ => value.as_f64().filter(|second| (0.0..=86400.0).contains(second)).map(Some),
            })?,
        },
        "job-stop" => Act::JobStop { job: job()? },
        "job-ask" => Act::JobAsk { job: job()?, text: keys.take("text", words(1, 2000))? },
        _ => return Err(Wrong("do")),
    })
}

/// The most signs in the name of a new constellation, and in a mark.
const SHORT: usize = 40;

fn setting(agent: Option<Name>, keys: &Keys) -> Result<Setting, Wrong> {
    const OF_AGENT: [&str; 6] = ["harness", "model", "effort", "method", "max_minutes", "max_tasks"];
    let key = keys.take("key", |value| {
        let known = |key: &&str| OF_AGENT.contains(key) == agent.is_some() && (agent.is_some() || ["on", "schedule"].contains(key));
        value.as_str().filter(known).map(str::to_string)
    })?;
    let Some(agent) = agent else {
        return keys
            .take("value", |value| if key == "on" { value.as_bool().map(Setting::On) } else { schedule(value).map(Setting::Schedule) });
    };
    let of_agent = keys.take("value", |value| match key.as_str() {
        "harness" => name(value).map(AgentSetting::Harness),
        "model" => matching(&MODEL)(value).map(AgentSetting::Model),
        "effort" => matching(&EFFORT)(value).map(AgentSetting::Effort),
        "method" => matching(&METHOD)(value).map(AgentSetting::Method),
        "max_minutes" => within(5, 24 * 60)(value).map(AgentSetting::MaxMinutes),
        "max_tasks" => within(1, 100)(value).map(AgentSetting::MaxTasks),
        _ => None,
    })?;
    Ok(Setting::OfAgent(agent, of_agent))
}

// --- the values ---------------------------------------------------------------

fn name(value: &Value) -> Option<Name> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern("^[a-z0-9][a-z0-9-]{0,80}$"));
    value.as_str().filter(|text| NAME.is_match(text)).map(|text| Name(text.into()))
}

// `$` of a pattern is the end of the text here, and not also the place before a last new line.
static JOB: LazyLock<Regex> = LazyLock::new(|| pattern("^j[0-9a-f]{8}$"));
static HEAD: LazyLock<Regex> = LazyLock::new(|| pattern("^[0-9a-f]{40,64}$"));
static MODEL: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9][\w.:/\[\]-]{0,80}$"));
static EFFORT: LazyLock<Regex> = LazyLock::new(|| pattern("^[a-z]{1,12}$"));
static METHOD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9][\w-]{0,60}$"));

fn matching(form: &'static Regex) -> impl Fn(&Value) -> Option<String> {
    move |value| value.as_str().filter(|text| form.is_match(text)).map(str::to_string)
}

fn within(low: u64, high: u64) -> impl Fn(&Value) -> Option<u64> {
    move |value| value.as_u64().filter(|number| (low..=high).contains(number))
}

fn number(value: &Value) -> Option<Number> {
    within(1, 1_000_000_000)(value).map(Number)
}

/// A number in a text, such as that of `issue-5`.
fn numbered(text: &str) -> Option<Number> {
    let plain = (1..=9).contains(&text.len()) && text.bytes().all(|sign| sign.is_ascii_digit()) && !text.starts_with('0');
    if plain { text.parse().ok().map(Number) } else { None }
}

/// The word before a number, and what the two are together.
type Before<T> = (&'static str, fn(Number) -> T);

fn one_of<T>(value: &Value, kinds: [Before<T>; 2]) -> Option<T> {
    let text = value.as_str()?;
    kinds.into_iter().find_map(|(before, of)| numbered(text.strip_prefix(before)?).map(of))
}

fn words(least: usize, most: usize) -> impl Fn(&Value) -> Option<Words> {
    let control = |sign: char| sign < ' ' && !matches!(sign, '\t' | '\n') || sign == '\x7f';
    move |value| {
        let text = value.as_str().filter(|text| text.chars().count() <= most && !text.contains(control))?;
        (text.trim().chars().count() >= least).then(|| Words(text.trim().into()))
    }
}

/// The form of a schedule. Whether the timer takes it is asked before it is set.
fn schedule(value: &Value) -> Option<String> {
    static SCHEDULE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^([\w*][\w*:,.~/ -]{0,79})?$"));
    value.as_str().filter(|text| SCHEDULE.is_match(text)).map(str::to_string)
}

fn agents(value: &Value) -> Option<Vec<Name>> {
    let agents: Vec<Name> = value.as_array().filter(|all| all.len() <= 12)?.iter().map(name).collect::<Option<_>>()?;
    each_once(&agents).then_some(agents)
}

fn order(value: &Value) -> Option<Vec<Vec<Number>>> {
    let group = |group: &Value| group.as_array().filter(|group| !group.is_empty())?.iter().map(number).collect::<Option<Vec<_>>>();
    let order: Vec<Vec<Number>> =
        value.as_array().filter(|all| (1..=100).contains(&all.len()))?.iter().map(group).collect::<Option<_>>()?;
    each_once(&order.concat()).then_some(order)
}

fn each_once<T: PartialEq>(all: &[T]) -> bool {
    all.iter().enumerate().all(|(at, one)| !all[..at].contains(one))
}

fn prefer(value: &Value) -> Option<Prefer> {
    match value {
        Value::Null => Some(Prefer::Ranking),
        Value::String(word) => milestones::order_named(&format!("*{word}")).map(Prefer::Order),
        _ => number(value).map(Prefer::Milestone),
    }
}

/// A moment with its zone. Without one, nobody knows which moment it is.
fn moment(value: &Value) -> Option<Timestamp> {
    static MOMENT: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-5][0-9](\.[0-9]{1,6})?(Z|[+-][0-9]{2}:[0-9]{2})$"));
    value.as_str().filter(|text| MOMENT.is_match(text))?.parse().ok()
}

fn day(value: &Value) -> Option<Option<Date>> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| pattern("^[0-9]{4}-[0-9]{2}-[0-9]{2}$"));
    match value.as_str()? {
        "" => Some(None),
        text => text.parse().ok().filter(|_| DAY.is_match(text)).map(Some),
    }
}

/// JSON in which no key is there twice, at any depth: two readers could take two different ones.
struct Once(Value);

impl<'de> Deserialize<'de> for Once {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Once, D::Error> {
        struct Each;
        impl<'de> Visitor<'de> for Each {
            type Value = Value;

            fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_str<E>(self, value: &str) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
                let mut all = Vec::new();
                while let Some(Once(one)) = from.next_element()? {
                    all.push(one);
                }
                Ok(all.into())
            }
            fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
                let mut all = Map::new();
                while let Some((key, Once(value))) = from.next_entry::<String, Once>()? {
                    if all.insert(key, value).is_some() {
                        return Err(de::Error::custom("a key is there twice"));
                    }
                }
                Ok(all.into())
            }
        }
        from.deserialize_any(Each).map(Once)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    /// The page's suite checks each request that the page sends against this file. So the file must say what `KINDS` says.
    #[test]
    fn the_requests_of_the_pages_suite_are_those_of_the_list() {
        let file: BTreeMap<String, BTreeSet<String>> =
            serde_json::from_str(include_str!("../../../tests/page/requests.json")).expect("the file of the page's suite");
        assert!(!file.is_empty());
        for (kind, keys) in &file {
            let listed = KINDS.iter().find(|(one, _)| one == kind).map(|(_, own)| own.iter().map(ToString::to_string).collect());
            assert_eq!(listed.as_ref(), Some(keys), "tests/page/requests.json: {kind}");
        }
    }
}
