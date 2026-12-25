//! The files that a setup writes, and the protections that it sends to GitHub, are those of the Python program.
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use setup::answers::Answers;
use setup::files::{changes, write};
use setup::protection::{App, Body, Branch};

const CONFIG: &str = ".skills/pulsar/config.toml";
/// A text, because Python must get the checks in this order, which is not the one of the alphabet.
const ANSWERS: &str = r#"{
    "checks": {"test": "make \"test\" --é", "lint": "ruff check ."},
    "environment": {"setup": "uv sync", "setup_roles": ["code", "review"]},
    "sandbox": {"allowed_domains": ["github.com", "api.github.com", "pypi.org"], "deny_read": ["~"], "allow_read": ["~/.cache/uv"], "allow_write": []},
    "protect": {"paths": ["docs/", "CODEOWNERS"]}, "review": {"scope": "all"}, "trust": {"people": ["bob:2"], "control": []},
    "ci": {"runs_checks": true}, "second_person": false, "timezone": "Europe/Rome", "schedules": {"squad": ""}, "account": "/home/me/.claude"
}"#;

fn answers() -> Answers {
    serde_json::from_str(ANSWERS).expect("answers")
}

fn python(mut given: Value) -> Value {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("crates/setup is two folders down");
    given["repository"] = json!(repository);
    let mut child = Command::new("python3")
        .args(["-B", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/like_python.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Python starts");
    child.stdin.take().expect("its input").write_all(given.to_string().as_bytes()).expect("it reads");
    let done = child.wait_with_output().expect("it ends");
    assert!(done.status.success(), "Python failed");
    serde_json::from_slice(&done.stdout).expect("JSON")
}

#[test]
fn a_repository_gets_the_same_files_from_both_programs() {
    let person = "[checks]\nold = \"true\" # mine\ntest = \"make test\"\n\n# a note\n[sandbox]\n\
                  allowed_domains = [\"github.com\"] # with a note\n[mine]\nx = 1\n";
    let cases: [(&str, &[(&str, &str)]); 6] = [
        ("an empty one", &[]),
        ("a text of the person", &[("CLAUDE.md", "# Mine\n\nRead this.\n\n\n"), ("PROJECT_RULES.md", "ours\n")]),
        ("a file with no text", &[("CLAUDE.md", " \n")]),
        ("a section that is there", &[("CLAUDE.md", "# Mine\n\n## pulsar\n\nmy own words\n")]),
        ("settings of the person", &[(CONFIG, person)]),
        ("empty settings", &[(CONFIG, "")]),
    ];
    let ours = answers();
    for (case, there) in cases {
        for app in ["", "pulsar-acme-demo"] {
            let folder = tempfile::tempdir().expect("a folder");
            let root = folder.path();
            for (path, text) in there {
                let path = root.join(path);
                std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
                std::fs::write(path, text).expect("a file");
            }
            let theirs = python(json!({"part": "files", "root": root, "app": app, "answers": ANSWERS}));
            let theirs: BTreeMap<String, String> = serde_json::from_value(theirs).expect("texts");
            let app = Some(app).filter(|app| !app.is_empty());
            let found = changes(root, &ours, app).expect("changes");
            let mine: BTreeMap<String, String> = found.iter().map(|change| (change.path.to_string(), change.text.clone())).collect();
            assert_eq!(mine, theirs, "{case}, app {app:?}");
            write(root, &found).expect("they are written");
            assert!(theirs.iter().all(|(path, text)| std::fs::read_to_string(root.join(path)).ok().as_ref() == Some(text)), "{case}");
            assert_eq!(changes(root, &ours, app).expect("changes"), [], "{case}: a second time changes more");
        }
    }
}

#[test]
fn a_line_that_no_program_can_set_is_named_by_both() {
    let folder = tempfile::tempdir().expect("a folder");
    let config = folder.path().join(CONFIG);
    std::fs::create_dir_all(config.parent().expect("a folder")).expect("a folder");
    std::fs::write(config, "[sandbox]\nallowed_domains = [\n  \"github.com\", # with a note\n]\n").expect("a file");
    let theirs = python(json!({"part": "files", "root": folder.path(), "app": "", "answers": ANSWERS}));
    let ours = changes(folder.path(), &answers(), None).expect_err("a list on more than one line").to_string();
    for said in [theirs.as_str().expect("a refusal"), &ours] {
        assert!(
            said.starts_with("`allowed_domains` under `[sandbox]` ") && said.contains("Write by hand: allowed_domains = [\"github.com\", "),
            "{said}"
        );
    }
}

#[test]
fn a_link_leads_no_write_out_of_the_repository() {
    let folder = tempfile::tempdir().expect("a folder");
    let (root, outside) = (folder.path().join("demo"), folder.path().join("outside"));
    std::fs::create_dir_all(root.join(".git/hooks")).expect("a folder");
    std::fs::create_dir(&outside).expect("a folder");
    std::fs::write(outside.join("notes.md"), "mine\n").expect("a file");
    let ours = answers();
    let good = changes(&root, &ours, None).expect("changes");
    let links: [(&str, &Path); 6] = [
        ("CLAUDE.md", &outside.join("notes.md")),
        ("CLAUDE.md", &outside.join("new.md")),
        ("CLAUDE.md", Path::new(".git/hooks/pre-commit")),
        ("CLAUDE.md", Path::new("CLAUDE.md")),
        (".skills", &outside),
        (".github", Path::new("../outside")),
    ];
    for (link, to) in links {
        symlink(to, root.join(link)).expect("a link");
        let fault = changes(&root, &ours, None).expect_err(&format!("{link} to {}", to.display())).to_string();
        assert!(fault.contains("a link to a place outside the repository's files"), "{fault}");
        // The same for a link that comes after the changes were made up. Then not one of the files is written.
        assert!(write(&root, &good).is_err(), "{link} to {}", to.display());
        std::fs::remove_file(root.join(link)).expect("the link");
        assert_eq!(std::fs::read_dir(&root).expect("it is there").count(), 1, "{link}: a part was written");
    }
    assert_eq!(std::fs::read_to_string(outside.join("notes.md")).ok().as_deref(), Some("mine\n"));
    assert_eq!(std::fs::read_dir(&outside).expect("it is there").count(), 1);
    assert_eq!(std::fs::read_dir(root.join(".git/hooks")).expect("it is there").count(), 0);

    // One to another file of the repository stays a link.
    std::fs::write(root.join("AGENTS.md"), "ours\n").expect("a file");
    symlink("AGENTS.md", root.join("CLAUDE.md")).expect("a link");
    write(&root, &changes(&root, &ours, None).expect("changes")).expect("they are written");
    assert!(root.join("CLAUDE.md").is_symlink());
    assert!(std::fs::read_to_string(root.join("AGENTS.md")).is_ok_and(|text| text.starts_with("ours\n\n## pulsar")));
}

#[test]
fn github_gets_the_same_protection_from_both_programs() {
    let on = json!({"enabled": true, "url": "x"});
    let now = [
        Value::Null,
        json!({}),
        json!({"required_status_checks": {"strict": true, "contexts": ["b", "a"], "checks": []}, "enforce_admins": on}),
        json!({
            "required_status_checks": {"strict": true, "checks": [
                {"context": "test", "app_id": 5}, {"context": "é", "app_id": null}, {"context": "pulsar/review", "app_id": 3},
            ]},
            "required_pull_request_reviews": {
                "url": "x", "required_approving_review_count": 2, "require_code_owner_reviews": true, "dismiss_stale_reviews": false,
                "dismissal_restrictions": {"users": [{"login": "bob"}], "teams": [{"slug": "core"}]},
                "bypass_pull_request_allowances": {"apps": [{"slug": "bot"}]},
            },
            "restrictions": {"users": [{"login": "bob"}], "teams": [], "apps": []},
            "required_linear_history": on, "allow_force_pushes": {"enabled": false}, "required_signatures": on,
        }),
        json!({"required_pull_request_reviews": {"required_approving_review_count": 0}, "required_conversation_resolution": on}),
    ];
    let theirs = python(json!({"part": "bodies", "now": now}));
    for (now, theirs) in now.iter().zip(theirs.as_array().expect("a list")) {
        let default = |second_person| Body::as_needed(now, Branch::Default { second_person });
        let ours = [Body::as_it_is(now), default(false), default(true), Body::as_needed(now, Branch::Agents(App::Id(7)))];
        assert_eq!(&json!(ours), theirs, "{now}");
    }
}
