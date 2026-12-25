//! The owner's milestones, each written from a file. A gap in one is a question at night, so it is refused here.
use std::collections::BTreeMap;
use std::sync::LazyLock;

use base::text::{pattern, slug};
use base::{Computer, Fault, Result, fail, files};
use jiff::Zoned;
use jiff::civil::Date;
use regex::Regex;
use serde_json::{Value, json};

use crate::{Gh, data};

/// Pulsar's own milestone. It holds each open issue that no other one claims.
pub const BUCKET: &str = "Issueless";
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

/// What a run goes for in place of the ranking, by the word in the list of preferred milestones.
const ORDERS: [(&str, &str); 3] = [
    ("*any", "Choose what you think helps the project most now, from any open milestone, and say in your report why you chose it."),
    (
        "*fast",
        "Go for the most merged work in the time there is: small tasks first that depend on nothing and touch different files, and cut a \
         large one into such parts. The checks and the review stay as strict as always.",
    ),
    (
        "*even",
        "Bring all open milestones forward evenly: take the next task from the milestone with the smallest part of its issues done, and \
         give the next task to another milestone.",
    ),
];

/// What the person would like to see move in a run, in the words of a prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preference {
    pub words: String,
    /// It takes the place of the owner's ranking.
    pub instead: bool,
}

impl Preference {
    /// Of a constellation's list `prefer`. It changes which task is taken first, never whether one is taken.
    pub fn of(names: &[String]) -> Preference {
        let names: Vec<&str> = names.iter().map(|name| name.trim()).filter(|name| !name.is_empty()).collect();
        let Some(first) = names.first() else { return Preference::default() };
        if let Some((_, order)) = ORDERS.iter().find(|(word, _)| word == first) {
            let words = format!(
                "In this run the ranks and due dates of milestones and the numbers of issues set no order. {order} A red branch, review \
                 rounds, a cut session and `Prio:CRITICAL` keep their place."
            );
            return Preference { words, instead: true };
        }
        let words = format!(
            "The owner prefers progress on these milestones in this run: {}. This is a preference, not a rule (see \"Preferences\" in the \
             protocol): where the order of work leaves you a choice, take what serves one of them first. When they have nothing ready, or \
             they are done, take other work as usual.",
            names.join("; ")
        );
        Preference { words, instead: false }
    }
}

fn with_rank(description: &str, rank: Option<u32>) -> String {
    let text = rank_line().replace_all(description, "").trim_end().to_string();
    rank.map_or(text.clone(), |rank| format!("{text}\n\nRank: {rank}"))
}

/// Title, text, day and state, in the form that the runner compares after a session.
fn words_in(milestone: &data::Milestone) -> [String; 4] {
    let day: String = milestone.due_on.as_deref().unwrap_or("").chars().take(10).collect();
    let text = milestone.description.as_deref().unwrap_or("").replace("\r\n", "\n");
    [milestone.title.clone(), text, day, milestone.state.clone().filter(|state| !state.is_empty()).unwrap_or_else(|| "open".into())]
}

/// Create a milestone, or put this one in the place of milestone `number`. The answer is its address.
pub fn write(computer: &Computer, gh: &Gh, milestone: &Milestone, number: Option<u64>) -> Result<String> {
    let refused = |fault: Fault| fault.after("GitHub did not take the milestone");
    let mut sent = json!({"title": milestone.title, "description": milestone.description});
    match milestone.due {
        Due::On(day) => sent["due_on"] = format!("{day}T12:00:00Z").into(), // noon: GitHub stores midnight as the day before
        Due::Never if number.is_some() => sent["due_on"] = Value::Null,
        _ => {}
    }
    let made = match number {
        None => gh.post("/milestones", &sent).map_err(refused)?,
        Some(number) => {
            let path = format!("/milestones/{number}");
            let before: data::Milestone = gh.get(&path).map_err(refused)?;
            keep(computer, number, &before)?;
            sent["description"] = with_rank(&milestone.description, rank_of(&before)).into();
            gh.patch(&path, &sent).map_err(refused)?
        }
    };
    let made: data::Milestone = data::read(made, "the milestone, which it took,").map_err(refused)?;
    if let Some(id) = made.id {
        // The runner does not take it for a session's change then.
        let note = computer.state.join("milestones").join(format!("{id}.json"));
        files::write_whole(&note, &json!(words_in(&made)).to_string())?;
    }
    Ok(made.html_url)
}

/// Keep the milestone as it is in a file, before pulsar changes it: `pulsar milestone edit <n> <file>` puts the text back.
fn keep(computer: &Computer, number: u64, milestone: &data::Milestone) -> Result<()> {
    if is_bucket(&milestone.title) {
        return fail(format!("milestone {number} is `{BUCKET}`, pulsar's own: it is never edited"));
    }
    let [title, text, due, _] = words_in(milestone);
    let short: String = slug(&title).chars().take(40).collect();
    let name = format!("{number}-{short}-{}.md", Zoned::now().strftime("%Y%m%d-%H%M%S-%6f"));
    let kept = computer.state.join("milestones/before").join(name);
    let due = if due.is_empty() { "none" } else { &due };
    files::write_whole(&kept, &format!("# {title}\n\nDue: {due}\n\n{text}\n"))?;
    computer.tell(format!("the milestone as it was: {}", kept.display()));
    Ok(())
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
            ("- CSV", "- <each behaviour>", "`## In scope`"),
            ("2099-03-01", "2099-3-1", "the due date is a day"),
            ("# Export", "Export", "the title"),
        ];
        for (whole, gap, named) in gaps {
            assert!(read(&WHOLE.replacen(whole, gap, 1)).is_err_and(|fault| fault.to_string().contains(named)), "{gap}");
        }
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
        assert!(named.words.contains("in this run: Export; Import. This is a preference") && !named.instead);
        let fast = of(&["*fast"]);
        assert!(fast.words.contains("set no order. Go for the most merged work") && fast.instead);
    }

    #[test]
    fn an_edit_keeps_the_rank() {
        let ranked = data::Milestone { description: Some("Text.\r\n\r\nRank: 2\r\n".into()), ..data::Milestone::default() };
        assert_eq!(rank_of(&ranked), Some(2));
        assert_eq!(with_rank("New.\n\nRank: 7", rank_of(&ranked)), "New.\n\nRank: 2");
        assert_eq!(with_rank("New.", None), "New.");
    }
}
