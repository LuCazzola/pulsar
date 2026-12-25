//! What the policy of a session closes to its commands.
mod helpers;

use std::fs;

use base::Routine;
use helpers::Place;
use serde_json::json;
use session::claude_code::ClaudeCode;
use session::reach::Reach;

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
