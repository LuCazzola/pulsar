//! The files that a setup writes, and the protections that it sends to GitHub, are those of the version before. Its answers, from
//! the Python program at commit 76a505a, are in `fixed/`.
use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::Path;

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

/// The settings of a repository that has none yet, as they were in the version before. Version 0.3.22 reads each file that
/// comes out of them.
const BEFORE: &str = include_str!("fixed/config-before.toml");
const SECTION: &str = include_str!("../../../templates/CLAUDE.section.md");

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    std::fs::write(path, text).expect("a file");
}

fn texts(root: &Path, app: Option<&str>) -> BTreeMap<String, String> {
    let found = changes(root, &answers(), app).expect("changes");
    found.iter().map(|change| (change.path.to_string(), change.text.clone())).collect()
}

#[test]
fn a_repository_gets_the_same_files_as_from_the_version_before() {
    let person = "[checks]\nold = \"true\" # mine\ntest = \"make test\"\n\n# a note\n[sandbox]\n\
                  allowed_domains = [\"github.com\"] # with a note\n[mine]\nx = 1\n";
    let new = [include_str!("fixed/config-new.toml"), include_str!("fixed/config-new-app.toml")];
    let theirs = [include_str!("fixed/config-person.toml"), include_str!("fixed/config-person-app.toml")];
    let empty = [include_str!("fixed/config-empty.toml"), include_str!("fixed/config-empty-app.toml")];
    let mine = "# Mine\n\nRead this.\n\n\n";
    // Each case: the settings and `CLAUDE.md` that are there, the settings that come, and the `CLAUDE.md` that comes.
    let cases = [
        ("an empty one", BEFORE, None, new, Some(SECTION.to_string())),
        ("a text of the person", BEFORE, Some(mine), new, Some(format!("{}\n\n{SECTION}", mine.trim_end()))),
        ("a file with no text", BEFORE, Some(" \n"), new, Some(SECTION.to_string())),
        ("a section that is there", BEFORE, Some("# Mine\n\n## pulsar\n\nmy own words\n"), new, None),
        ("settings of the person", person, None, theirs, Some(SECTION.to_string())),
        ("empty settings", "", None, empty, Some(SECTION.to_string())),
    ];
    for (case, config, claude, configs, section) in cases {
        for (app, expected) in [None, Some("pulsar-acme-demo")].into_iter().zip(configs) {
            let folder = tempfile::tempdir().expect("a folder");
            let root = folder.path();
            put(root, CONFIG, config);
            if let Some(text) = claude {
                put(root, "CLAUDE.md", text);
                put(root, "PROJECT_RULES.md", "ours\n");
            }
            let mut fixed = BTreeMap::from([
                (CONFIG.to_string(), expected.to_string()),
                (".github/workflows/pulsar-owner.yml".into(), include_str!("../../../templates/github/workflows/pulsar-owner.yml").into()),
                (".skills/pulsar/RULES.md".into(), include_str!("../../../templates/PROJECT_RULES.md").into()),
            ]);
            fixed.extend(section.clone().map(|text| ("CLAUDE.md".to_string(), text)));
            assert_eq!(texts(root, app), fixed, "{case}, app {app:?}");
            write(root, &changes(root, &answers(), app).expect("changes")).expect("they are written");
            assert_eq!(changes(root, &answers(), app).expect("changes"), [], "{case}: a second time changes more");
        }
    }
    // With no settings at all, those of this version's template are filled in.
    let (bare, template) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    put(template.path(), CONFIG, include_str!("../../../templates/pulsar/config.toml"));
    assert_eq!(texts(bare.path(), None)[CONFIG], texts(template.path(), None)[CONFIG]);
}

#[test]
fn a_line_that_no_program_can_set_is_named() {
    let folder = tempfile::tempdir().expect("a folder");
    put(folder.path(), CONFIG, "[sandbox]\nallowed_domains = [\n  \"github.com\", # with a note\n]\n");
    let ours = changes(folder.path(), &answers(), None).expect_err("a list on more than one line").to_string();
    assert!(
        ours.starts_with("`allowed_domains` under `[sandbox]` ") && ours.contains("Write by hand: allowed_domains = [\"github.com\", "),
        "{ours}"
    );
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
fn github_gets_the_same_protection_as_from_the_version_before() {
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
    let fixed: Value = serde_json::from_str(include_str!("fixed/protection.json")).expect("JSON");
    let fixed = fixed.as_array().expect("a list");
    assert_eq!(fixed.len(), now.len());
    for (now, fixed) in now.iter().zip(fixed) {
        let default = |second_person| Body::as_needed(now, Branch::Default { second_person });
        let ours = [Body::as_it_is(now), default(false), default(true), Body::as_needed(now, Branch::Agents(App::Id(7)))];
        assert_eq!(&json!(ours), fixed, "{now}");
    }
}
