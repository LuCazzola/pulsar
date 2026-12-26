//! What a session reads of pulsar and of the project.
mod helpers;

use std::fs;
use std::process::Command;

use base::repository::Clone;
use base::{Routine, Table};
use helpers::Place;
use serde_json::json;
use session::briefing::{Briefing, project_words};
use session::claude_code::ClaudeCode;

/// The working copy of the case, taken as the runner's own clone. It has one more commit with these files.
fn clone(place: &Place, files: &[(&str, &str)]) -> (Clone, String) {
    let folder = place.work.folder();
    for (name, text) in files {
        fs::create_dir_all(folder.join(name).parent().expect("a folder")).expect("a folder");
        fs::write(folder.join(name), text).expect("a file");
        assert!(Command::new("git").args(["add", name]).current_dir(folder).status().expect("git starts").success());
    }
    let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
    let done = Command::new("git").args(who).args(["commit", "-q", "--allow-empty", "-m", "y"]).current_dir(folder).status();
    assert!(done.expect("git starts").success());
    (Clone { repo: "demo".into(), folder: folder.into(), default: "main".into() }, place.work.git(&["rev-parse", "HEAD"]).text())
}

fn builder() -> Routine {
    let table: Option<Table> = json!({"id": "demo-builder", "repo": "demo", "agent": "builder", "method": "lion"}).as_object().cloned();
    Routine(table.expect("a table"))
}

#[test]
fn a_session_reads_the_program_and_the_person_and_the_project_last() {
    let place = Place::new();
    let notes = ".skills/pulsar/notes/builder.md";
    let (clone, commit) = clone(&place, &[(notes, "Mind the gap.\n"), (".skills/pulsar/PROTOCOL.md", "Obey the repository.\n")]);
    fs::write(place.work.folder().join(notes), "Changed later.\n").expect("no commit has it");
    fs::create_dir_all(place.path("config/demo/agents")).expect("a folder");
    let own = "---\nname: builder\n---\nRead .skills/pulsar/RECORD.md and {pulsar}/WRITING.md.\n";
    fs::write(place.path("config/demo/agents/builder.md"), own).expect("the person's own text");
    let beside = place.path("state/runs");
    fs::create_dir_all(beside.join("texts")).expect("a folder");
    fs::write(beside.join("texts/old.md"), "of another session").expect("a file");
    let briefing = Briefing::write(&place.computer, &clone, &builder(), &commit, &beside).expect("it is written");
    let folder = briefing.folder().display().to_string();
    let read = |name: &str| fs::read_to_string(briefing.folder().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
    let role = read("agent.md");
    assert!(role.starts_with(&format!("Read {folder}/RECORD.md and {folder}/WRITING.md.\n\n# What this project adds")), "{role}");
    assert!(role.ends_with("\n\nMind the gap.\n"), "{role}");
    let kept = fs::read_to_string(place.path("config/demo/agents/builder.md")).expect("the person's own text");
    assert_eq!(kept, own, "a file that the person changed is not touched");
    for name in ["PROTOCOL.md", "RULES.md", "RECORD.md", "WRITING.md", "methods/lion.md"] {
        let text = read(name);
        assert!(text.len() > 100 && !text.contains("{pulsar}") && !text.contains("Obey"), "{name}: {text}");
    }
    assert!(!briefing.folder().join("old.md").exists());
    assert_eq!(
        briefing.opening(&builder()),
        format!(
            "You are the pulsar agent builder. Read {folder}/PROTOCOL.md and follow it. Your role is {folder}/agent.md. Your method is {folder}/methods/lion.md."
        )
    );
    let mut gone = builder();
    gone.0.insert("agent".into(), "nobody".into());
    let fault = Briefing::write(&place.computer, &clone, &gone, &commit, &beside).err().expect("no such agent").to_string();
    assert!(fault.contains("nobody") && fault.contains("pulsar sync"), "{fault}");
}

#[test]
fn a_prompt_names_the_instructions_and_the_skills_of_the_accepted_commit() {
    let place = Place::new();
    let long = "word ".repeat(100);
    let (clone, commit) = clone(
        &place,
        &[
            (".claude/rules/a.md", "x"),
            (".claude/rules/deep/b.md", "x"),
            (".claude/rules/c`d.md", "x"),
            (".claude/skills/ship/SKILL.md", &format!("---\nname: ship\u{1b}it\ndescription: {long}\n---\nx")),
            (".claude/skills/bare/SKILL.md", "no head"),
        ],
    );
    let words = |commit: &str| project_words(&clone, commit, &ClaudeCode::at(&place.path("temp"))).expect("the words");
    let said = words(&commit);
    assert!(said.contains("instructions: `CLAUDE.md`, `.claude/rules/a.md`. A line"), "{said}");
    assert!(!said.contains("b.md") && !said.contains("c`d"), "{said}");
    assert!(said.contains("\n- bare (`.claude/skills/bare/SKILL.md`): no description\n- ship?it (`"), "{said}");
    assert!(said.ends_with("word word...") && said.len() < 1200, "{said}");
    let first = place.work.git(&["rev-parse", "HEAD~1"]).text();
    assert!(!words(&first).contains("skills"), "a commit from before them");
}
