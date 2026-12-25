//! What the policy of a session closes to its commands.
mod helpers;

use std::fs;
use std::path::Path;
use std::process::Command;

use base::Routine;
use helpers::Place;
use serde_json::{Value, json};
use session::claude_code::ClaudeCode;
use session::reach::{NOTE, Reach};

#[test]
fn the_named_folders_and_the_package_caches_of_the_person_are_not_writable() {
    let place = Place::new();
    for name in ["home/.cache/uv", "home/data", "state/runs/work/rules"] {
        fs::create_dir_all(place.path(name)).expect("a folder");
    }
    let settings = json!({"sandbox": {"allow_write": ["~/data", "~/.cache/uv"]}});
    let routine = json!({"id": "demo-ann", "repo": "demo", "agent": "ann", "url": "https://github.com/acme/demo"});
    let routine = Routine(routine.as_object().expect("a table").clone());
    let protected = ["rules/".to_string()];
    let agent = ClaudeCode::at(&place.path("temp"));
    let program = place.path("bin/pulsar");
    let reach = Reach {
        agent: &agent,
        settings: settings.as_object().expect("a table"),
        protected: &protected,
        program: &program,
        routine: &routine,
        tag: "t",
        me: 1,
        questions: &[],
    };
    let policy = reach.grant(&place.computer, &place.work).expect("a policy");
    let work = place.work.folder();
    let (rules, src) = (work.join("rules").display().to_string(), work.join("src").display().to_string());
    let cache = place.path("home/.cache/uv").display().to_string();
    assert!(policy.deny_write.contains(&rules) && !policy.deny_write.contains(&src), "{:?}", policy.deny_write);
    assert!(policy.deny_write.contains(&cache), "{:?}", policy.deny_write);
    assert!(policy.allow_write.contains(&"~/data".to_string()), "{:?}", policy.allow_write);
    assert!(!policy.allow_write.contains(&"~/.cache/uv".to_string()), "{:?}", policy.allow_write);
}

/// What the guards of a session get as `[trust]`: an entry that is no login trusts nobody, and a text in place of a list too.
#[test]
fn an_entry_of_trust_of_another_form_gets_into_no_note_of_a_session() {
    let noted = |people: Value| {
        let place = Place::new();
        let settings = json!({"trust": {"people": people, "control": people}});
        let routine = json!({"id": "demo-ann", "repo": "demo", "agent": "ann", "url": "https://github.com/acme/demo"});
        let routine = Routine(routine.as_object().expect("a table").clone());
        let agent = ClaudeCode::at(&place.path("temp"));
        let program = place.path("bin/pulsar");
        let reach = Reach {
            agent: &agent,
            settings: settings.as_object().expect("a table"),
            protected: &[],
            program: &program,
            routine: &routine,
            tag: "t",
            me: 1,
            questions: &[],
        };
        reach.grant(&place.computer, &place.work).expect("a policy");
        let note = fs::read(place.work.folder().with_file_name(NOTE)).expect("the note");
        let note: Value = serde_json::from_slice(&note).expect("JSON");
        (note["people"].clone(), note["control"].clone())
    };
    let entries = json!(["alice:", "alice:x", "alice:02", "alice:2:3", ":2", "ali ce", "", 2, ["alice"], "Bob:3"]);
    assert_eq!(noted(entries), (json!(["bob:3"]), json!(["bob:3"])));
    assert_eq!(noted(json!("alice")), (json!([]), json!([])));
}

/// A repository inside the working copy has settings of its own, and they can name programs. The runner's questions about the
/// copy start none of them, also with that repository on the copy's list of files.
#[test]
fn a_repository_on_the_list_of_files_of_a_copy_starts_no_program() {
    let place = Place::new();
    let work = place.work.folder();
    let ran = place.path("ran");
    place.program("trap", &format!("echo \"$0 $*\" >> {}", ran.display()));
    let trap = place.path("bin/trap").display().to_string();
    // Plain git: the settings of a session that runs this test could switch the trap off.
    let plain = |at: &Path, args: &[&str]| {
        let mut git = Command::new("git");
        git.env_clear().env("PATH", std::env::var_os("PATH").expect("a PATH")).env("GIT_CONFIG_NOSYSTEM", "1");
        git.args(["-c", "user.name=x", "-c", "user.email=x@example.com"]).args(args).current_dir(at).output().expect("git starts")
    };
    let git = |at: &Path, args: &[&str]| {
        let done = plain(at, args);
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    };
    let inner = work.join("inner");
    fs::create_dir(&inner).expect("a folder");
    fs::write(inner.join("a"), "a").expect("a file");
    fs::write(inner.join(".gitattributes"), "* filter=x diff=x\n").expect("a file");
    git(&inner, &["init", "-q"]);
    git(&inner, &["add", "-A"]);
    git(&inner, &["commit", "-q", "-m", "x"]);
    git(work, &["add", "inner"]);
    for at in [work, &inner] {
        for key in ["core.fsmonitor", "diff.external", "core.pager", "filter.x.clean", "filter.x.smudge", "diff.x.textconv"] {
            git(at, &["config", key, &trap]);
        }
    }
    fs::write(inner.join("a"), "b").expect("a change");
    let _ = fs::remove_file(&ran);
    for question in [&["status", "--porcelain", "-z", "--ignored"][..], &["diff", "--name-only", "HEAD"]] {
        let said = place.work.git(question);
        assert!(said.ok, "{question:?}: {}", said.err);
    }
    assert!(!ran.exists(), "{:?}", fs::read_to_string(&ran));
    plain(work, &["status"]);
    assert!(ran.exists(), "plain git starts what the settings name");
}
