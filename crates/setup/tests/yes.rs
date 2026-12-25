//! A yes counts once, for one hour, and only for the text that was shown.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use base::Computer;
use base::systemd::Systemd;
use serde_json::{Value, json};
use setup::plan::Number;
use setup::yes::{answered, ask};

const PLAN: &str = "0123456789";

struct Place {
    folder: tempfile::TempDir,
    computer: Computer,
    number: Number,
}

impl Place {
    fn new() -> Place {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let timer = Systemd { units: at.join("units"), live: false };
        let computer = Computer::at(at, at.join("state"), at.join("config"), timer, Vec::new());
        let place = Place { computer, number: Number::of(PLAN).expect("a number"), folder };
        fs::create_dir_all(place.plans()).expect("a folder");
        fs::write(place.plans().join(format!("{PLAN}.json")), json!({"text": "the plan"}).to_string()).expect("a plan");
        place
    }

    fn plans(&self) -> PathBuf {
        self.folder.path().join("state/setup/plans")
    }

    fn asked(&self) -> PathBuf {
        self.plans().join(format!("{PLAN}.asked"))
    }

    fn word(&self) -> String {
        let question = ask(&self.computer, &self.number).expect("no fault").expect("a plan");
        assert_eq!(question.text, "the plan");
        question.word
    }

    fn says(&self, word: &str, text: &str) -> bool {
        answered(&self.computer, &self.number, word, text)
    }
}

fn change(file: &Path, change: impl Fn(&mut Value)) {
    let mut note: Value = serde_json::from_slice(&fs::read(file).expect("a note")).expect("JSON");
    change(&mut note);
    fs::write(file, note.to_string()).expect("the note");
}

#[test]
fn a_yes_counts_once() {
    let place = Place::new();
    assert!(!place.says("", "the plan"), "nobody was asked");
    let word = place.word();
    assert!(!fs::read_to_string(place.asked()).expect("a note").contains(&word), "the note tells the word");
    assert!(place.says(&word, "the plan"));
    assert!(!place.says(&word, "the plan"), "the second time");
    assert_eq!(fs::read_dir(place.plans()).expect("it is there").count(), 1, "a note stays");
}

#[test]
fn a_yes_counts_for_its_own_question_and_text_only() {
    let place = Place::new();
    let word = place.word();
    assert!(!place.says(&word, "another plan"));
    assert!(!place.says(&word, "the plan"), "a wrong answer leaves the question open");
    let (first, second) = (place.word(), place.word());
    assert!(first != second && !place.says(&first, "the plan"), "an earlier question counts");
    place.word();
    assert!(!place.says("", "the plan"));
}

#[test]
fn a_yes_counts_for_one_hour() {
    for (shift, good) in [(0.0, true), (-3590.0, true), (-3601.0, false), (60.0, false)] {
        let place = Place::new();
        let word = place.word();
        change(&place.asked(), |note| note["at"] = json!(note["at"].as_f64().expect("a time") + shift));
        assert_eq!(place.says(&word, "the plan"), good, "{shift}");
    }
    let place = Place::new();
    let word = place.word();
    fs::write(place.asked(), "{").expect("a damaged note");
    assert!(!place.says(&word, "the plan"));
}

#[test]
fn a_number_is_no_path_and_a_missing_plan_is_no_question() {
    for wrong in ["", "012345678", "01234567890", "../../0123", "ABCDEF0123", "012345678\n"] {
        assert_eq!(Number::of(wrong), None, "{wrong:?}");
    }
    let place = Place::new();
    let other = Number::of("abcdef0123").expect("a number");
    assert!(ask(&place.computer, &other).expect("no fault").is_none());
    assert_eq!(fs::read_dir(place.plans()).expect("it is there").count(), 1);
}

#[test]
fn only_this_person_reads_a_question() {
    let place = Place::new();
    place.computer.keep_private();
    place.word();
    assert_eq!(fs::metadata(place.asked()).expect("a note").permissions().mode() & 0o777, 0o600);
}
