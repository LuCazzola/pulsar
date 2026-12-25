//! The default branch, after the fact: GitHub's own record says who pushed or merged there, and only people may, and the
//! programs that the person named. The author line of a commit proves nothing.
//!
//! The runner looks before each start and after each pass.
use std::path::Path;

use base::repository::Clone as Cached;
use base::text::{cut, plain_line};
use base::{Computer, Fault, Result, Table, consent, files, pause, routines, tables, trouble};
use github::api::Api;
use github::app::App;
use guard::trust::{Account, Changers};
use serde::Deserialize;
use serde_json::{Value, json};

/// Looks in a row without an answer, after which nothing starts.
const BLIND_MOST: i64 = 3;
/// Of GitHub's record, 100 entries each.
const PAGES_MOST: usize = 10;

/// What a look found.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum Look {
    Clean,
    /// GitHub gave no answer, and why.
    Unknown(String),
    /// It gave none for too many looks in a row. Nothing may start until it does.
    Blind(String),
    /// Somebody changed the branch who may not, or nobody can tell. The repository is paused.
    Broken(String),
}

impl Look {
    /// Why nothing may start, None when it may.
    pub fn refuses(&self) -> Option<&str> {
        match self {
            Look::Clean | Look::Unknown(_) => None,
            Look::Blind(why) | Look::Broken(why) => Some(why),
        }
    }
}

/// What pulsar saw last: `watch/<repo>.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Note {
    /// The last entry. None before the first answer.
    id: Option<i64>,
    /// Looks without an answer since.
    blind: i64,
}

/// One change of a branch, as GitHub recorded it.
#[derive(Debug, Deserialize)]
struct Entry {
    id: i64,
    actor: Option<Account>,
    activity_type: Option<String>,
    after: Option<String>,
    timestamp: Option<String>,
}

/// GitHub's answer to one look.
struct Record {
    branch: String,
    changers: Changers,
    /// The newest first.
    entries: Vec<Entry>,
    /// Whether they reach back to the last look.
    whole: bool,
}

/// Look at who changed the default branch since the last look. A fault says that the look itself broke, and then nothing may
/// start either.
pub fn look(computer: &Computer, repo: &str, url: &str) -> Result<Look> {
    let Some((owner, name)) = routines::github_name(url) else { return Ok(Look::Clean) }; // no record, and no app that writes there
    judge(computer, repo, |last| {
        let clone = Cached::open(computer, repo, url)?;
        let app = App::of(computer, repo)?.login(computer, repo, &Api::here())?;
        // Settings that cannot be read name nobody.
        let config = consent::accepted_config(computer, &clone).unwrap_or_default();
        let bots = tables::table(&config, "trust").get("bots").and_then(Value::as_array);
        let changers = Changers::new(&app, bots.into_iter().flatten().filter_map(Value::as_str));
        let of = format!("repos/{owner}/{name}/activity?ref=refs/heads/{}&per_page=100", in_address(&clone.default));
        let (entries, whole) = since(last, |next| {
            let path = next.map_or_else(|| of.clone(), |next| format!("{of}&{next}"));
            base::github::page(&clone.folder, &path)
        })?;
        Ok(Record { branch: clone.default, changers, entries, whole })
    })
}

/// The same with another way to ask, which gets the last entry that was seen.
fn judge(computer: &Computer, repo: &str, ask: impl FnOnce(Option<i64>) -> Result<Record>) -> Result<Look> {
    let file = computer.state.join("watch").join(format!("{repo}.json"));
    let (known, mut broken) = match kept(&file) {
        Ok(known) => (known, None),
        Err(_) => {
            let why = "where pulsar keeps what it saw last on the default branch, cannot be read. Look at who changed the branch since";
            (Note::default(), Some(format!("{}, {why}", file.display())))
        }
    };
    let (note, unknown) = match ask(known.id) {
        Ok(record) => {
            broken = broken.or_else(|| fault_in(&record, known.id));
            let newest = record.entries.iter().map(|entry| entry.id).chain(known.id).max();
            (Note { id: Some(newest.unwrap_or(0)), blind: 0 }, None)
        }
        Err(fault) => {
            let why = cut(&plain_line(fault.first_line()), 160);
            let blind = known.blind.saturating_add(1);
            (Note { blind, ..known }, Some(format!("It is not known who changed the default branch: {why}")))
        }
    };
    let broken = broken.map(|why| format!("{why}. Pulsar is paused. Then run `pulsar resume` in a terminal"));
    // The pause comes first. A stop between the two leaves the old note, and the next look tells it again.
    if let Some(why) = &broken {
        pause::stop(computer, repo, why)?;
    }
    keep(&file, note)?;
    trouble::note(computer, repo, "watch", unknown.as_deref().unwrap_or(""), None)?;
    Ok(match (broken, unknown) {
        (Some(why), _) => Look::Broken(why),
        (None, Some(why)) if note.blind >= BLIND_MOST => Look::Blind(format!(
            "GitHub did not say {} times in a row who changed the default branch: `gh auth status` and `pulsar doctor` tell more. {why}",
            note.blind
        )),
        (None, Some(why)) => Look::Unknown(why),
        (None, None) => Look::Clean,
    })
}

/// The note. A fault when pulsar did not write it so: what happened since the last look is then not known.
fn kept(file: &Path) -> Result<Note> {
    let Some(found) = files::object(file)? else { return Ok(Note::default()) };
    let strange = || Fault::at(file, "is not what pulsar wrote");
    let number = |key: &str| found.get(key).map(|value| value.as_i64().ok_or_else(strange)).transpose();
    let note = Note { id: number("id")?, blind: number("blind")?.unwrap_or(0) };
    let before_the_first_answer = found.len() == 1 && found.contains_key("blind");
    if note.id.is_some() || before_the_first_answer { Ok(note) } else { Err(strange()) }
}

fn keep(file: &Path, note: Note) -> Result<()> {
    let mut said = Table::new();
    if let Some(id) = note.id {
        said.insert("id".into(), json!(id));
    }
    if note.blind > 0 {
        said.insert("blind".into(), json!(note.blind));
    }
    files::write_whole(file, &base::text::json(&said))
}

/// What GitHub recorded after the entry `last`, and whether that is all of it. Without a last one, its newest page. `ask` gives
/// one page and the cursor of the next, and gets the cursor of the page before.
fn since(last: Option<i64>, ask: impl Fn(Option<&str>) -> Result<(Value, Option<String>)>) -> Result<(Vec<Entry>, bool)> {
    let (mut found, mut next): (Vec<Entry>, _) = (Vec::new(), None);
    for _ in 0..PAGES_MOST {
        let (page, more) = ask(next.as_deref())?;
        let entries: Vec<Entry> = github::data::read(page, "the record of the default branch")?;
        let end = more.is_none() || last.is_none_or(|last| entries.iter().any(|entry| entry.id <= last));
        found.extend(entries);
        if end {
            return Ok((found, true));
        }
        next = more;
    }
    Ok((found, false))
}

/// What is wrong in the record after the entry `last`. The first look only learns where the branch stands.
fn fault_in(record: &Record, last: Option<i64>) -> Option<String> {
    let last = last?;
    let who = |entry: &Entry| entry.actor.clone().unwrap_or_default();
    let Some(entry) = record.entries.iter().find(|entry| entry.id > last && !record.changers.may(&who(entry))) else {
        let much = format!("`{}` changed more often since the last look than pulsar can read back. Look at who changed it", record.branch);
        return (!record.whole).then_some(much);
    };
    let account = who(entry);
    let name = match account.login.as_str() {
        _ if record.changers.is_app(&account) => "the agents' app".into(),
        "" => "somebody whom GitHub does not name".into(),
        login => format!("the program {}", cut(&plain_line(login), 60)),
    };
    let word = |text: &Option<String>, most: usize| plain_line(text.as_deref().unwrap_or("?")).chars().take(most).collect::<String>();
    Some(format!(
        "{name} changed `{}` itself ({}, commit {}, {}). Only people may do that, and the programs in `[trust] bots`. Look at the commit",
        record.branch,
        word(&entry.activity_type, 40),
        word(&entry.after, 10),
        word(&entry.timestamp, 40)
    ))
}

/// A branch in the address of a question. With a sign such as `&` as it is, GitHub would answer about another branch.
fn in_address(branch: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte);
    branch.bytes().map(|byte| if plain(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use base::fail;
    use base::systemd::Systemd;

    use super::*;

    struct Place {
        folder: tempfile::TempDir,
        computer: Computer,
    }

    impl Place {
        fn new() -> Place {
            let folder = tempfile::tempdir().expect("a folder");
            let (at, timer) = (folder.path(), Systemd { units: folder.path().join("units"), live: false });
            let computer = Computer::at(at, at.join("state"), at.join("config"), timer, vec![]);
            Place { folder, computer }
        }

        /// A look, when GitHub records these entries, the newest first.
        fn look(&self, entries: Value) -> Result<Look> {
            self.look_with(&["queue[bot]", "robot[bot]:9"], entries)
        }

        fn look_with(&self, bots: &[&str], entries: Value) -> Result<Look> {
            judge(&self.computer, "demo", |last| {
                let (entries, whole) = since(last, |_| Ok((entries.clone(), None)))?;
                Ok(Record { branch: "main".into(), changers: Changers::new("pulsar-x[bot]", bots.iter().copied()), entries, whole })
            })
        }

        fn silent(&self) -> Look {
            judge(&self.computer, "demo", |_| fail("HTTP 403\nmore")).expect("a look")
        }

        fn note(&self) -> Value {
            serde_json::from_str(&fs::read_to_string(self.file()).expect("the note")).expect("JSON")
        }

        fn file(&self) -> std::path::PathBuf {
            self.folder.path().join("state/watch/demo.json")
        }

        fn write(&self, text: &str) {
            files::write_whole(&self.file(), text).expect("the note");
        }

        fn paused(&self) -> bool {
            pause::on(&self.computer, "demo")
        }

        fn resume(&self) {
            pause::lift(&self.computer, "demo", true).expect("the pause ends");
        }
    }

    fn entry(id: i64, login: &str, kind: &str) -> Value {
        json!({"id": id, "activity_type": "push", "actor": {"login": login, "id": 9, "type": kind}, "after": "0123456789abcdef",
               "timestamp": "2026-12-22T01:00:00Z"})
    }

    fn broken(look: Result<Look>) -> String {
        match look {
            Ok(Look::Broken(why)) => why,
            other => panic!("no alarm: {other:?}"),
        }
    }

    #[test]
    fn the_first_look_learns_and_each_later_one_judges_what_is_new() {
        let place = Place::new();
        assert_eq!(place.look(json!([entry(1, "pulsar-x[bot]", "Bot")])), Ok(Look::Clean));
        assert_eq!(place.look(json!([entry(2, "own", "User"), entry(1, "pulsar-x[bot]", "Bot")])), Ok(Look::Clean));
        assert_eq!(place.note(), json!({"id": 2}));
        let why = broken(place.look(json!([entry(4, "own", "User"), entry(3, "Pulsar-X[bot]", "Bot"), entry(2, "own", "User")])));
        assert!(why.starts_with("the agents' app changed `main` itself (push, commit 0123456789, 2026-12-22T01:00:00Z)"), "{why}");
        let told = pause::lift(&place.computer, "demo", false).expect_err("only a person ends it").to_string();
        assert!(place.paused() && told.contains("the agents' app changed `main`"), "{told}");
        place.resume();
        assert_eq!(place.look(json!([entry(4, "own", "User"), entry(3, "pulsar-x[bot]", "Bot")])), Ok(Look::Clean), "told once");
    }

    #[test]
    fn an_alarm_is_for_each_program_that_nobody_named() {
        for (login, kind, alarm) in [
            ("own", "User", false),
            ("eve", "User", false),
            ("Queue[bot]", "Bot", false),
            ("robot[bot]", "Bot", false),
            ("github-actions[bot]", "Bot", true),
            ("pulsar-x[bot]", "Bot", true),
            ("somebody", "", true),
        ] {
            let place = Place::new();
            place.write(r#"{"id": 1}"#);
            let look = place.look(json!([entry(2, login, kind)])).expect("a look");
            assert_eq!((matches!(look, Look::Broken(_)), look.refuses().is_some(), place.paused()), (alarm, alarm, alarm), "{login}");
        }
        let place = Place::new();
        place.write(r#"{"id": 1}"#);
        let why = broken(place.look_with(&["pulsar-x[bot]"], json!([entry(2, "pulsar-x[bot]", "Bot")])));
        assert!(why.contains("the agents' app"), "{why}");
        place.resume();
        let why = broken(place.look(json!([{"id": 3, "actor": null}])));
        assert!(why.contains("somebody whom GitHub does not name"), "{why}");
        place.resume();
        let why = broken(place.look(json!([entry(4, &format!("a\u{1b}[2K\u{202e}{}", "x".repeat(500)), "Bot")])));
        assert!(!why.contains(['\u{1b}', '\u{202e}']) && why.len() < 500, "{why}");
    }

    #[test]
    fn a_stop_between_the_pause_and_the_note_tells_it_again() {
        let place = Place::new();
        place.write(r#"{"id": 1}"#);
        let folder = place.file().parent().expect("a folder").to_path_buf();
        let may_write = |mode: u32| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).expect("a folder of this user");
        let entries = json!([entry(2, "pulsar-x[bot]", "Bot"), entry(1, "own", "User")]);
        may_write(0o500);
        assert!(place.look(entries.clone()).is_err(), "the note cannot be written");
        may_write(0o700);
        assert_eq!((place.paused(), place.note()), (true, json!({"id": 1})), "the pause is there, and the note is the old one");
        place.resume();
        assert!(broken(place.look(entries)).contains("the agents' app"));
        assert_eq!((place.paused(), place.note()), (true, json!({"id": 2})));
    }

    #[test]
    fn without_a_pause_nothing_is_noted() {
        let place = Place::new();
        place.write(r#"{"id": 1}"#);
        fs::write(place.computer.state.join("paused"), "no folder").expect("a file");
        assert!(place.look(json!([entry(2, "pulsar-x[bot]", "Bot")])).is_err());
        assert_eq!(place.note(), json!({"id": 1}));
    }

    #[test]
    fn three_looks_without_an_answer_stop_each_start() {
        let place = Place::new();
        assert_eq!(place.look(json!([entry(5, "own", "User")])), Ok(Look::Clean));
        let looks = [place.silent(), place.silent(), place.silent(), place.silent()];
        assert_eq!(looks.each_ref().map(|look| look.refuses().is_some()), [false, false, true, true], "{looks:?}");
        assert!(matches!(&looks[2], Look::Blind(why) if why.contains("3 times in a row") && why.contains("HTTP 403")), "{looks:?}");
        let trouble = || files::note(&place.computer.state.join("page/demo/trouble.json"));
        assert!(trouble()["watch"]["text"].as_str().is_some_and(|text| text.contains("not known who changed")));
        assert!(!place.paused(), "no answer is no alarm");
        // What happened meanwhile is not lost.
        assert!(broken(place.look(json!([entry(6, "pulsar-x[bot]", "Bot"), entry(5, "own", "User")]))).contains("the agents' app"));
        assert_eq!((place.note(), trouble().contains_key("watch")), (json!({"id": 6}), false));
    }

    #[test]
    fn an_answer_in_another_form_is_none() {
        for answer in [Value::Null, json!({"message": "x"}), json!(["x"]), json!([{"actor": null}]), json!([{"id": "7"}])] {
            let place = Place::new();
            assert!(matches!(place.look(answer.clone()), Ok(Look::Unknown(_))), "{answer}");
            assert_eq!(place.note(), json!({"blind": 1}));
        }
    }

    #[test]
    fn a_note_that_cannot_be_read_is_an_alarm_once() {
        for text in ["", "{", "[]", r#"{"id": "x"}"#, r#"{"id": null}"#, r#"{"id": 1.5}"#, "{}", r#"{"a": 1}"#, r#"{"blind": 1, "a": 1}"#] {
            let place = Place::new();
            place.write(text);
            let why = broken(place.look(json!([entry(5, "pulsar-x[bot]", "Bot")])));
            assert!(why.contains("cannot be read") && place.paused(), "{text}: {why}");
            place.resume();
            assert_eq!(place.look(json!([entry(5, "pulsar-x[bot]", "Bot")])), Ok(Look::Clean), "{text}");
            place.write(text);
            assert!(broken(Ok(place.silent())).contains("cannot be read"), "{text}");
        }
    }

    #[test]
    fn the_record_is_read_back_to_the_last_look() {
        let page = |newest: i64| -> Value { (0..100).map(|at| entry(newest - at, "own", "User")).collect() };
        // The cursor is the newest entry of its page.
        let answer = |next: Option<&str>| {
            let newest = next.map_or(5000, |next| next.parse().expect("a cursor of this test"));
            Ok((page(newest), Some((newest - 100).to_string())))
        };
        let read = |last: Option<i64>| since(last, answer).expect("an answer");
        let (found, whole) = read(Some(4750));
        assert_eq!((found.len(), whole), (300, true));
        assert_eq!(read(None).0.len(), 100, "the first look needs no more");
        let (found, whole) = read(Some(1));
        assert_eq!((found.len(), whole), (1000, false));
        let record = Record { branch: "main".into(), changers: Changers::new("pulsar-x[bot]", []), entries: found, whole };
        assert!(fault_in(&record, Some(1)).is_some_and(|why| why.contains("more often")));
    }

    #[test]
    fn a_branch_with_signs_is_asked_for_by_its_name() {
        assert_eq!(in_address("release/1.0_a-b"), "release/1.0_a-b");
        assert_eq!(in_address("a&ref=x#%é"), "a%26ref%3Dx%23%25%C3%A9");
    }
}
