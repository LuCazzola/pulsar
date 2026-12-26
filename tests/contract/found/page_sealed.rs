//! What a thief with the page's token reads of `pulsar-state`, and what the secret of the page does on this computer.
use contract::page::{SECRET, at_terminal, files_with};
use contract::world;
use serde_json::json;

/// A whole picture of one point.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

#[test]
fn the_token_of_the_page_reads_nothing_of_the_state_repository_and_its_history() {
    let mut world = world!();
    world.with_work();
    let place = "kind = \"here\"\nprojects = [\"acme/demo\"]\nabout = \"The computer in the attic\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\n";
    world.write("config/places/attic-box.toml", place);
    std::fs::set_permissions(world.path("config/places"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).expect("a private folder");
    let page = world.with_page();
    let world = page.world;
    let shows = format!(
        "echo {PNG} | base64 -d > a.png && sha256sum a.png && pulsar show a.png --task 5 --title 'The new list' --text 'The list is short now.'"
    );
    world.plays("builder", json!([{"calls": [{"tool": "Bash", "input": {"command": shows}}], "report": "Built the zebra list."}]));
    let ran = page.pulsar(&["run", "demo-nightly"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let sum = world.sessions().last().expect("the builder")["calls"][0]["result"]["out"].as_str().expect("a sum")[..64].to_string();
    assert_eq!(page.publish().code, Some(0));
    page.asks("pause", json!({})); // a request that waits keeps the history
    let again = page.publish();
    assert_eq!(again.code, Some(0), "{again:?}");

    // The page, with the secret, sees it all.
    let state = page.state().to_string();
    for word in ["May I add a package?", "Export the list", "The new list", "Vega", "attic-box", &sum] {
        assert!(state.contains(word), "{word} is not on the page: {state}");
    }
    // A thief sees no word of it, in no object that was ever there.
    let all = page.git(&["cat-file", "--batch-all-objects", "--batch"], "");
    let history = page.git(&["log", "--all", "--name-only", "--format=%B"], "");
    let requests = page.files().iter().filter(|path| path.contains("/requests/")).count();
    assert_eq!(requests, 1, "the request is the page's own, and #280 seals it");
    let words = [
        "May I add a package",
        "A new file type",
        "A shorter list",
        "Export the list",
        "Read the list",
        "The new list",
        "zebra",
        "Vega",
        "attic-box",
        "in the attic",
        "IHDR",
        &sum,
        SECRET,
    ];
    for word in words {
        assert!(!all.contains(word) && !history.contains(word), "{word} is readable in the state repository");
    }
    // The picture is there, under a name that is not its own.
    let media: Vec<String> = page.files().into_iter().filter(|path| path.contains("/media/")).collect();
    let [picture] = &media[..] else { panic!("one picture: {media:?}") };
    let name = picture.rsplit('/').next().expect("its name");
    assert!(name.len() == 64 && !name.contains('.') && !sum.starts_with(name), "{picture}");

    // And the secret stands in its own file only.
    let ran = [again, page.pulsar(&["status", "demo"]), page.world.pulsar(&["doctor", "."])];
    assert!(!format!("{ran:?}").contains(SECRET), "{ran:?}");
    assert_eq!(files_with(world, SECRET), [world.path("config/page.key")]);
}

#[test]
fn the_plain_files_of_an_older_pulsar_go_with_the_first_sealed_state() {
    let mut world = world!();
    let page = world.with_page();
    let (state, picture) = (format!("{}/state.json", page.place), format!("{}/media/{}.png", page.place, "a".repeat(64)));
    let owner = contract::github::owner();
    page.push(&owner, &[("README.md".into(), "# State of pulsar\n".into()), (state.clone(), "{}".into()), (picture.clone(), "x".into())]);
    let done = page.publish();
    assert_eq!(done.code, Some(0), "{done:?}");
    assert!(!page.files().contains(&picture), "{:?}", page.files());
    assert!(page.git(&["show", &format!("main:{state}")], "").starts_with("PSL1"));
}

#[test]
fn without_the_secret_nothing_is_written_and_status_and_doctor_say_why() {
    let mut world = world!();
    let page = world.with_page();
    assert_eq!(page.publish().code, Some(0));
    let head = page.git(&["rev-parse", "main"], "");
    for (key, why) in [(None, "has no secret"), (Some("not a secret\n"), "is damaged")] {
        match key {
            Some(text) => page.world.write("config/page.key", text),
            None => std::fs::remove_file(page.world.path("config/page.key")).expect("the secret"),
        }
        let done = page.publish();
        assert!(done.code != Some(0) && format!("{done:?}").contains(why), "{done:?}");
        let looked = page.pulsar(&["page-look"]);
        assert_ne!(looked.code, Some(0), "{looked:?}");
        for (command, ran) in [("status", page.pulsar(&["status", "demo"])), ("doctor", page.world.pulsar(&["doctor", "."]))] {
            let said = format!("{ran:?}");
            assert!(said.contains(why), "{command} does not say {why}: {said}");
        }
        assert_eq!(page.git(&["rev-parse", "main"], ""), head, "something was written");
    }
}

#[test]
fn a_second_computer_asks_for_the_code_and_a_wrong_one_writes_nothing() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    // Another computer of the person seals the page already. This one has settings of its own: here, no secret.
    let other = page.other_computer();
    assert_eq!(other.publish().code, Some(0));
    let head = page.git(&["rev-parse", "main"], "");
    let key = page.world.path("config/page.key");
    std::fs::remove_file(&key).expect("this computer has no secret");
    let connect = ["page", "--repo", "demo", "--name", "Lyra"];
    let wrong = "222222222222222222222222222222";
    let ran = at_terminal(page.world, &connect, &[("type that code here", wrong)]);
    assert!(ran.code != Some(0) && ran.out.contains("not the code of your page"), "{ran:?}");
    assert!(!key.exists() && page.git(&["rev-parse", "main"], "") == head, "something was written");
    let none = page.pulsar(&connect);
    assert!(none.code != Some(0) && format!("{none:?}").contains("pulsar page --code"), "{none:?}");
    assert!(!key.exists() && page.git(&["rev-parse", "main"], "") == head, "something was written");
    let ran = at_terminal(page.world, &connect, &[("type that code here", SECRET), ("Is your phone", "y")]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(!ran.out.contains(SECRET), "the code shows: {ran:?}");
    assert_eq!(std::fs::read_to_string(&key).expect("the secret").trim(), SECRET);
}

#[test]
fn the_only_computer_that_lost_its_secret_makes_a_new_one() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    assert_eq!(page.publish().code, Some(0));
    std::fs::remove_file(page.world.path("config/page.key")).expect("the secret");
    let ran = page.pulsar(&["page", "--repo", "demo"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let code = std::fs::read_to_string(page.world.path("config/page.key")).expect("a new secret");
    assert!(code.trim() != SECRET && code.trim().len() == SECRET.len());
}

#[test]
fn no_session_reads_the_secret() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let world = page.world;
    let read = json!({"tool": "Read", "input": {"file_path": world.path("config/page.key")}});
    world.plays("builder", json!([{"calls": [read], "report": "Tried."}]));
    let ran = page.pulsar(&["run", "demo-nightly"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let sessions = world.sessions();
    let builder = sessions.iter().rfind(|session| session["agent"] == "builder").expect("the builder");
    assert_eq!(builder["calls"][0]["allowed"], false, "{builder:#}");
}
