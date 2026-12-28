//! The fixed list of requests, one type for each. [`Request::read`] checks the bytes key by key, and nothing else makes a [`Name`],
//! a [`Number`] or a [`Words`]. So an [`Act`] that exists has passed.
use std::fmt;
use std::ops::Deref;
use std::sync::LazyLock;

use base::Table;
use base::text::pattern;
use github::milestones;
use github::way::{Ask, Collection};
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use page::seal::Mark;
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

/// A request that passed. Who may send it is a question of [`crate::inbox`].
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Its word in the page's list, for the log and the results.
    pub kind: &'static str,
    pub act: Act,
    /// The device that says it sent this. A request with none is done the same way.
    pub device: Option<Mark>,
}

/// Declares [`Act`], the list of requests and their reading. Each request stands here once: its word in the page's list, what it
/// asks for, and each of its keys with the check that the value must pass. A key has the name of its field; a field that is made
/// of other keys names them in brackets. The values are checked in this order, so the first wrong one is named.
macro_rules! requests {
    ($($(#[$about:meta])* $kind:literal => $act:ident $({
        $($(#[$of:meta])* $field:ident $([$($key:ident)+])?: $type:ty = $check:expr),+ $(,)?
    })?;)+) => {
        /// All that the page can ask for.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Act {
            $($(#[$about])* $act $({ $($(#[$of])* $field: $type),+ })?,)+
        }

        /// Each request with its own keys, beside `v`, `id`, `made` and `do`, which all have.
        const KINDS: &[(&str, &[&[&str]])] = &[$(($kind, &[$($(&keys_of!($field $($($key)+)?)),+)?])),+];

        fn act(kind: &str, keys: &Keys) -> Result<Act, Wrong> {
            Ok(match kind {
                $($kind => Act::$act { $($($field: value_of!(keys, $field, $check $(, $($key)+)?)),+)? },)+
                _ => return Err(Wrong("do")),
            })
        }
    };
}

macro_rules! keys_of {
    ($field:ident) => {
        [stringify!($field)]
    };
    ($field:ident $($key:ident)+) => {
        [$(stringify!($key)),+]
    };
}

macro_rules! value_of {
    ($keys:ident, $field:ident, $check:expr) => {
        $keys.take(stringify!($field), $check)?
    };
    ($keys:ident, $field:ident, $check:expr, $($key:ident)+) => {
        $check($keys)?
    };
}

requests! {
    "pause" => Pause;
    "resume" => Resume;
    /// `head` is what the person saw: the sum of the question, or the commit.
    "answer" => Answer { ask: Question = question, value: Words = words(1, 4000), head: String = matching(&HEAD) };
    "set" => Set { constellation: Name = name, setting[agent key value]: Setting = setting };
    "run-once" => RunOnce { constellation: Name = name };
    "restless" => Restless { constellation: Name = name, until: Timestamp = moment, prefer: Prefer = prefer };
    /// As `restless`, and it waits where another run ends for lack of work.
    "restless-stay" => RestlessStay { constellation: Name = name, until: Timestamp = moment, prefer: Prefer = prefer };
    /// One squad for one task alone.
    "restless-task" => RestlessTask { constellation: Name = name, task: Number = number, until: Timestamp = moment };
    /// A team of single agents of this repository, in this order, for one task.
    "team" => Team {
        agents: Vec<Name> = |value| agents(value).filter(|agents| !agents.is_empty()),
        task: Number = number,
        until: Timestamp = moment,
    };
    "stop" => Stop { constellation: Name = name };
    "stop-round" => StopRound { constellation: Name = name };
    "stop-undo" => StopUndo { constellation: Name = name };
    /// One more copy beside the runs that go on. `after` is the start of the newest of them that the person saw.
    "another" => Another { constellation: Name = name, until: Timestamp = moment, prefer: Prefer = prefer, after: String = matching(&SINCE) };
    /// A stop of the one run that began at `started`, or its undo: a letter is used again.
    "copy-stop" => CopyStop { constellation: Name = name, started: String = matching(&SINCE), undo: bool = Value::as_bool };
    "constellation-add" => ConstellationAdd {
        constellation: Name = short_name,
        does: Words = words(0, 200),
        schedule: String = schedule,
        agents: Vec<Name> = |value| agents(value).filter(|agents| !agents.is_empty()),
    };
    /// None: the usual ones again.
    "constellation-agents" => ConstellationAgents { constellation: Name = name, agents: Vec<Name> = agents };
    "constellation-remove" => ConstellationRemove { constellation: Name = name };
    "constellation-back" => ConstellationBack { constellation: Name = name };
    /// No mark: the line that takes every other task.
    "task-line" => TaskLine { number: Number = number, mark: Option<Name> = mark };
    /// Groups of milestones, the first group first.
    "rank" => Rank { order: Vec<Vec<Number>> = order };
    "milestone-close" => MilestoneClose { number: Number = number };
    "milestone-due" => MilestoneDue { number: Number = number, due: Option<Date> = day };
    /// An empty branch is the usual one.
    "milestone-way" => MilestoneWay { number: Number = number, branch: String = branch, next: String = branch, ask: Ask = ask };
    "talk-start" => TalkStart { talk: Id = id, about: talk::About = about, wish: Words = words(1, 2000) };
    "talk-answer" => TalkAnswer { talk: Id = id, count: u64 = within(0, 1000), value: Words = words(1, 4000) };
    "talk-create" => TalkCreate { talk: Id = id };
    "talk-cancel" => TalkCancel { talk: Id = id };
    /// `at` is a second of a clip.
    "ask-about" => AskAbout { item: Item = item, text: Words = words(1, 4000), at: Option<f64> = second };
    "job-stop" => JobStop { job: String = matching(&JOB) };
    "job-ask" => JobAsk { job: String = matching(&JOB), text: Words = words(1, 2000) };
    /// The switch for pulsar's own message to the phone, and its quiet hours, "" for none.
    "messages" => Messages { on: bool = Value::as_bool, quiet: String = quiet };
    /// `since` is the time of the news as the person saw it, so that newer news under that name stays.
    "news-close" => NewsClose { news: Name = name, since: String = matching(&SINCE) };
    /// Undo one merged change of the agents, and open its task again with the reason.
    "take-back" => TakeBack { number: Number = number, reason: Words = words(1, 2000) };
    /// Take back one line of the list: a text of `pulsar tell`, or an order of two tasks.
    "line-back" => LineBack { line: String = matching(&LINE_ID) };
    /// A message to the supervisor, while one is on. It switches nothing.
    "write-to-watch" => WriteToWatch { text: Words = words(1, 1000) };
    /// `started` is that of the time which the person saw. There is no request that switches a supervisor on.
    "supervisor-off" => SupervisorOff { started: String = matching(&SINCE) };
    /// Take the supervisor's advice on a question away. `head` is the question that the person saw it under.
    "advice-back" => AdviceBack { number: Number = number, head: String = matching(&HEAD) };
}

/// The word of each request that there is.
pub fn kinds() -> impl Iterator<Item = &'static str> {
    KINDS.iter().map(|(kind, _)| *kind)
}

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
        let Some(&(kind, own)) = KINDS.iter().find(|(one, _)| Some(*one) == kind) else {
            return No::because("Pulsar does not know this request.");
        };
        let wanted: Vec<&str> = ["v", "id", "made", "do"].into_iter().chain(own.concat()).collect();
        let missing = || wanted.iter().copied().filter(|key| !given.contains_key(*key));
        // `device` is the one key that a request may have or not: an older page sends none.
        match given.keys().map(String::as_str).filter(|key| !wanted.contains(key) && *key != "device").min() {
            Some(odd) => {
                let first = missing().chain([odd]).min().unwrap_or(odd);
                return No::because(format!("The request has the wrong keys: {}.", first.chars().take(40).collect::<String>()));
            }
            None if missing().next().is_some() => {
                return No::because("The page is older than pulsar on this computer. Load the page again, then send it once more.");
            }
            None => {}
        }
        let act = act(kind, &Keys(&given)).map_err(|Wrong(key)| {
            let why = if ["branch", "next"].contains(&key)
                && given.get(key).and_then(Value::as_str).is_some_and(|text| text.len() > Collection::LONGEST)
            {
                format!(" A branch name has at most {} signs.", Collection::LONGEST)
            } else {
                String::new()
            };
            No(format!("The request's {key} is not valid.{why}"))
        })?;
        let device = given.get("device").map(|value| value.as_str().and_then(Mark::read));
        if device == Some(None) {
            return No::because("The request's device is not valid.");
        }
        let Some(made) = made(&given) else { return No::because("The request has no valid time.") };
        if now.duration_since(made.min(pushed)) > VALID {
            return No::because("The request is older than 24 hours, so it was dropped. Send it again.");
        }
        if made.duration_since(now) > AHEAD {
            return No::because("The request comes from the future: check the clock of the phone or of the computer.");
        }
        Ok(Request { kind, act, device: device.flatten() })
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

fn setting(keys: &Keys) -> Result<Setting, Wrong> {
    let agent = keys.take("agent", |value| if value.is_null() { Some(None) } else { name(value).map(Some) })?;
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

/// The most signs in the name of a new constellation, and in a mark.
const SHORT: usize = 40;

fn short_name(value: &Value) -> Option<Name> {
    name(value).filter(|name| name.len() <= SHORT)
}

fn id(value: &Value) -> Option<Id> {
    Id::of(value.as_str()?)
}

/// A branch that can collect work, or "" for the usual one. The default branch of the repository is checked again where it
/// is known.
fn branch(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (text.is_empty() || Collection::of(text, "main").is_ok()).then(|| text.into())
}

fn ask(value: &Value) -> Option<Ask> {
    Ask::of_word(value.as_str()?)
}

fn mark(value: &Value) -> Option<Option<Name>> {
    if value == "" { Some(None) } else { short_name(value).map(Some) }
}

fn question(value: &Value) -> Option<Question> {
    one_of(value, [("issue-", Question::Issue), ("merge-", Question::Merge)])
}

fn item(value: &Value) -> Option<Item> {
    one_of(value, [("issue-", Item::Issue), ("pull-", Item::Pull)])
}

fn about(value: &Value) -> Option<talk::About> {
    let of = |number: Number| talk::About::Milestone(number.get());
    match value.as_str() {
        Some("new") => Some(talk::About::New),
        Some(text) => numbered(text).map(of),
        None => number(value).map(of),
    }
}

fn quiet(value: &Value) -> Option<String> {
    value.as_str().filter(|text| text.is_empty() || base::messages::Quiet::read(text).is_some()).map(str::to_string)
}

/// None: no place in a clip.
fn second(value: &Value) -> Option<Option<f64>> {
    match value {
        Value::Null => Some(None),
        _ => value.as_f64().filter(|second| (0.0..=86400.0).contains(second)).map(Some),
    }
}

// `$` of a pattern is the end of the text here, and not also the place before a last new line.
static LINE_ID: LazyLock<Regex> = LazyLock::new(|| pattern("^([tfma][1-9][0-9]{0,8}|[os][1-9][0-9]{0,8}-[1-9][0-9]{0,8})$"));
static JOB: LazyLock<Regex> = LazyLock::new(|| pattern("^j[0-9a-f]{8}$"));
static SINCE: LazyLock<Regex> = LazyLock::new(|| pattern("^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"));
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
            let listed = KINDS.iter().find(|(one, _)| one == kind).map(|(_, own)| own.concat().iter().map(ToString::to_string).collect());
            assert_eq!(listed.as_ref(), Some(keys), "tests/page/requests.json: {kind}");
        }
    }

    /// The local app links, takes off and accepts. The phone page does not: each such request is refused.
    #[test]
    fn the_phone_page_has_no_request_for_an_act_of_the_local_app() {
        let now = Timestamp::UNIX_EPOCH;
        let id = Id::of("00000000-0000-0000-0000-000000000000").expect("an id");
        for kind in ["link", "link-start", "link-answer", "remove", "setup-remove", "take-off", "accept", "settings-accept"] {
            let data = format!(r#"{{"v":1,"id":"00000000-0000-0000-0000-000000000000","made":"1970-01-01T00:00:00Z","do":"{kind}"}}"#);
            let refused = Request::read(data.as_bytes(), &id, now, now).err().map(|no| no.0);
            assert_eq!(refused.as_deref(), Some("Pulsar does not know this request."), "{kind}");
        }
    }

    /// The account of a repository and the end of a wait are the person's to change at this computer alone: the page of a
    /// phone has no request for them.
    #[test]
    fn the_page_has_no_request_that_changes_an_account_or_ends_a_wait() {
        let of_accounts: Vec<&str> =
            KINDS.iter().map(|(kind, _)| *kind).filter(|kind| kind.contains("account") || kind.contains("wait")).collect();
        assert_eq!(of_accounts, Vec::<&str>::new());
        let id = Id::of("01234567-89ab-cdef-0123-456789abcdef").expect("an id");
        let now = Timestamp::now();
        for kind in ["account", "wait", "resume-account", "lift"] {
            let asked = serde_json::json!({"v": 1, "id": "01234567-89ab-cdef-0123-456789abcdef", "made": now.to_string(), "do": kind, "repo": "demo"});
            assert!(Request::read(asked.to_string().as_bytes(), &id, now, now).is_err(), "{kind}");
        }
    }

    #[test]
    fn the_phone_cannot_switch_it_on() {
        let of_supervisor: Vec<&str> = kinds().filter(|kind| kind.contains("supervis")).collect();
        assert_eq!(of_supervisor, ["supervisor-off"]);
        let id = Id::of("01234567-89ab-cdef-0123-456789abcdef").expect("an id");
        let now = Timestamp::UNIX_EPOCH;
        let read = |kind: &str, keys: serde_json::Value| {
            let mut asked = serde_json::json!({"v": 1, "id": "01234567-89ab-cdef-0123-456789abcdef", "made": now.to_string(), "do": kind});
            asked.as_object_mut().expect("an object").extend(keys.as_object().expect("an object").clone());
            Request::read(asked.to_string().as_bytes(), &id, now, now)
        };
        let started = serde_json::json!({"started": "2026-12-28T06:00:00Z"});
        assert!(read("supervisor-off", started.clone()).is_ok());
        for kind in ["supervisor", "supervisor-on", "supervise"] {
            assert!(read(kind, started.clone()).is_err(), "{kind}");
        }
        for keys in [
            serde_json::json!({}),
            serde_json::json!({"started": "2026-12-28T06:00:00Z", "hours": 4}),
            serde_json::json!({"started": "2026-12-28T06:00:00Z", "on": true}),
            serde_json::json!({"started": "now"}),
        ] {
            assert!(read("supervisor-off", keys.clone()).is_err(), "{keys}");
        }
    }

    /// A place is the person's to change at this computer alone: the page of a phone has no request for it. It can stop a job.
    #[test]
    fn the_page_has_no_request_that_changes_a_place() {
        let of_places: Vec<&str> = KINDS.iter().map(|(kind, _)| *kind).filter(|kind| kind.contains("place")).collect();
        assert_eq!(of_places, Vec::<&str>::new());
        let id = Id::of("01234567-89ab-cdef-0123-456789abcdef").expect("an id");
        let now = Timestamp::now();
        for kind in ["add", "test", "limit", "share", "remove"] {
            let asked = serde_json::json!({"v": 1, "id": "01234567-89ab-cdef-0123-456789abcdef", "made": now.to_string(), "do": kind, "name": "far"});
            assert!(Request::read(asked.to_string().as_bytes(), &id, now, now).is_err(), "{kind}");
        }
    }
}
