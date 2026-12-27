//! A person's stop: its plan, its undo, and the moment when the run takes it. And the files of a run with a wrong form.
mod helpers;

use std::fs::File;
use std::sync::Barrier;

use base::runs::{self, After, AtWork, Note, Outcome, Way};
use base::{Result, files};
use helpers::{ID, Place};
use run::stop::{ends, forget, plan, undo};

/// The run holds the lock of its constellation as long as this is there.
fn running(place: &Place) -> File {
    let held = files::lock(&place.computer, &format!("{ID}.lock"), false).expect("a lock").expect("it is free");
    runs::write_note(&place.computer, ID, &note(false)).expect("it is written");
    held
}

/// The run died: nobody holds its lock, and its process is gone. The test wrote the note, so it names the test itself,
/// and becomes that of an earlier process with the same number.
fn die(place: &Place, held: File) {
    drop(held);
    let path = place.computer.state.join(format!("active/{ID}.json"));
    let mut note = files::object(&path).expect("it reads").expect("a note");
    assert!(note.insert("born".into(), 0.into()).is_some(), "the note names its process");
    place.write(&format!("state/active/{ID}.json"), &serde_json::to_string(&note).expect("json"));
}

fn note(waits: bool) -> Note {
    let started = "2026-12-24T23:00:00".to_string();
    let way = Way::Restless { run: 1, until: "2026-12-25T07:30:00".into(), goal: String::new(), since: String::new(), prefer: vec![] };
    Note { way, started: started.clone(), held: None, at_work: Some(AtWork { agent: "zoe".into(), since: started, waits }), waiting: None }
}

fn fault<T>(result: Result<T>) -> String {
    result.err().expect("a fault").to_string()
}

#[test]
fn a_stop_is_planned_taken_back_and_taken_by_the_run() {
    let place = Place::new();
    let (computer, squad) = (&place.computer, place.squad());
    let ends = |border| ends(computer, ID, border).expect("an answer");
    assert_eq!(fault(plan(computer, &squad, After::Session)), "squad does not run now.");
    assert!(!runs::wish_path(computer, ID).exists());

    let held = running(&place);
    assert!(fault(undo(computer, &squad)).contains("nothing to undo"));
    assert_eq!(plan(computer, &squad, After::Round).expect("planned"), "squad ends after this round.");
    assert!(!ends(After::Session), "the round is not over");
    assert_eq!(plan(computer, &squad, After::Session).expect("planned"), "squad stops after the zoe's session.");
    assert_eq!(undo(computer, &squad).expect("taken back"), "squad goes on until 25 December, 07:30.");
    assert!(!ends(After::Round), "it was taken back");

    runs::write_note(computer, ID, &note(true)).expect("it is written");
    assert_eq!(plan(computer, &squad, After::Session).expect("planned"), "squad ends now.");
    plan(computer, &squad, After::Round).expect("planned");
    assert!(ends(After::Round) && ends(After::Session), "a run that took the stop ends at each border");
    assert!(!runs::wish_path(computer, ID).exists(), "an undo still finds what the run took");
    assert!(fault(undo(computer, &squad)).starts_with("It is too late: squad ends now."));
    forget(computer, ID).expect("a new run begins");
    assert!(!ends(After::Round));

    die(&place, held);
    assert!(fault(undo(computer, &squad)).starts_with("It is too late: the run of squad has ended."));
}

/// The run and the person come at the same moment, each time as close as two threads can.
#[test]
fn only_one_of_the_run_and_the_undo_finds_the_stop() {
    let place = Place::new();
    let _held = running(&place);
    let squad = place.squad();
    let (mut taken, mut undone) = (0, 0);
    for round in 0..1000 {
        plan(&place.computer, &squad, After::Session).expect("planned");
        let (mine, theirs, together) = (place.again(), place.again(), Barrier::new(2));
        let (together, squad) = (&together, &squad);
        let (ended, back) = std::thread::scope(|both| {
            let run = both.spawn(move || {
                together.wait();
                ends(&mine, ID, After::Session).expect("an answer")
            });
            let person = both.spawn(move || {
                together.wait();
                undo(&theirs, squad)
            });
            (run.join().expect("no panic"), person.join().expect("no panic"))
        });
        assert_ne!(ended, back.is_ok(), "round {round}: the run ends: {ended}, and the person hears {back:?}");
        assert_eq!(ends(&place.computer, ID, After::Session), Ok(ended), "round {round}: the run hears another answer later");
        if ended {
            taken += 1
        } else {
            undone += 1
        }
        forget(&place.computer, ID).expect("the next one");
    }
    println!("the run was first {taken} times, the person {undone} times");
}

#[test]
fn a_wish_a_note_and_a_record_with_a_wrong_form_are_named() {
    let place = Place::new();
    let (computer, squad) = (&place.computer, place.squad());
    let _held = running(&place);
    for text in ["", "{", "[]", "null", r#"{"after": 3}"#, r#"{"after": "never"}"#] {
        place.write("state/stop/demo-squad.json", text);
        assert!(fault(ends(computer, ID, After::Session)).contains("stop/demo-squad.json"), "{text}");
        let active = runs::active(computer, &squad).expect("a note").expect("it runs");
        assert!(fault(runs::planned_end(computer, ID, &active)).contains("stop/demo-squad.json"), "{text}");
    }
    assert!(plan(computer, &squad, After::Session).is_ok(), "a new stop takes the place of a damaged one");
    for text in ["", "{", "[1]"] {
        place.write("state/active/demo-squad.json", text);
        for said in [plan(computer, &squad, After::Session), undo(computer, &squad)] {
            assert!(fault(said).contains("active/demo-squad.json"), "{text}");
        }
    }
    for text in ["", "{", "[1]", r#"{"outcome": 3}"#] {
        place.write("state/runs/demo-squad/20261224-230000/meta.json", text);
        assert!(fault(runs::last(computer, ID)).contains("20261224-230000/meta.json"), "{text}");
    }
}

/// Two runs can end in one second, and a run that died is recorded once.
#[test]
fn no_record_takes_the_place_of_another() {
    let place = Place::new();
    let computer = &place.computer;
    std::thread::scope(|all| {
        for _ in 0..8 {
            let here = place.again();
            let write = move || runs::write_stop(&here, ID, &["no `gh`".into()], Outcome::PreflightFailed).expect("written");
            all.spawn(write);
        }
    });
    assert_eq!(runs::of(computer, ID).len(), 8);
    assert_eq!(runs::last(computer, ID).expect("whole").expect("one").text("outcome"), "preflight-failed");

    die(&place, running(&place)); // it left its note
    assert!(runs::active(computer, &place.squad()).expect("an answer").is_none());
    assert!(runs::active(computer, &place.squad()).expect("an answer").is_none());
    let all = runs::of(computer, ID);
    assert_eq!(all.len(), 9);
    let died = |run: &std::path::PathBuf| {
        runs::record(run).expect("whole").expect("one").text("summary").starts_with("the run ended in the middle")
    };
    assert_eq!(all.iter().filter(|run| died(run)).count(), 1);
}
