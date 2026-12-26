//! What a thief with the page's token orders: nothing. A computer does a request only when it is sealed with the secret of
//! the page, for this computer and this id.
use std::collections::BTreeSet;

use contract::github::owner;
use contract::page::{Page, SECRET, at_terminal, files_with, hours, written};
use contract::{program, world};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use serde_json::{Value, json};

/// Each kind of `shape.rs`, with keys that pass its checks.
fn each_kind() -> Vec<(&'static str, Value)> {
    let nightly = |more: Value| {
        let mut keys = json!({"constellation": "nightly"});
        keys.as_object_mut().expect("an object").extend(more.as_object().expect("keys").clone());
        keys
    };
    let talk = "00000000-7777-4000-8000-000000000000";
    vec![
        ("pause", json!({})),
        ("resume", json!({})),
        ("answer", json!({"ask": "issue-5", "value": "yes", "head": "a".repeat(40)})),
        ("set", nightly(json!({"agent": null, "key": "on", "value": false}))),
        ("run-once", nightly(json!({}))),
        ("restless", nightly(json!({"until": hours(8.0), "prefer": null}))),
        ("stop", nightly(json!({}))),
        ("stop-round", nightly(json!({}))),
        ("stop-undo", nightly(json!({}))),
        ("constellation-add", json!({"constellation": "mine", "does": "", "agents": ["builder"], "schedule": ""})),
        ("constellation-agents", nightly(json!({"agents": ["builder"]}))),
        ("constellation-remove", json!({"constellation": "spare"})),
        ("constellation-back", json!({"constellation": "gone"})),
        ("task-line", json!({"number": 7, "mark": ""})),
        ("rank", json!({"order": [[4], [3]]})),
        ("milestone-close", json!({"number": 3})),
        ("milestone-due", json!({"number": 3, "due": "2099-03-01"})),
        ("talk-start", json!({"talk": talk, "about": "new", "wish": "words-of-a-thief"})),
        ("talk-answer", json!({"talk": talk, "count": 0, "value": "words-of-a-thief"})),
        ("talk-create", json!({"talk": talk})),
        ("talk-cancel", json!({"talk": talk})),
        ("ask-about", json!({"item": "pull-30", "text": "words-of-a-thief", "at": null})),
        ("job-stop", json!({"job": "j0123abcd"})),
        ("job-ask", json!({"job": "j0123abcd", "text": "words-of-a-thief"})),
    ]
}

/// The kinds that `shape.rs` lists, so that a new one without its row fails here.
fn listed() -> BTreeSet<String> {
    let source = include_str!("../../../crates/requests/src/shape.rs");
    let list = source.split_once("\nrequests! {\n").expect("the list").1.split_once("\n}\n").expect("its end").0;
    let kind = |line: &str| line.strip_prefix("    \"")?.split_once("\" => ").map(|(kind, _)| kind.to_string());
    list.lines().filter_map(kind).collect()
}

/// A seal as a device makes it, but with the key that a thief guesses.
fn forged(place: &str, id: &str, text: &str) -> Vec<u8> {
    let mut key = [0; 32];
    let root = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(b"the thief guesses");
    let info = [&b"pulsar page requests 1"[..]];
    root.expand(&info, hkdf::HKDF_SHA256.hmac_algorithm()).and_then(|okm| okm.fill(&mut key)).expect("a key");
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).expect("a key of AES-256"));
    let nonce = [7; 12];
    let mut body = text.as_bytes().to_vec();
    let to = format!("pulsar request\n{place}\n{id}");
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(to.as_bytes()), &mut body).expect("small");
    [&b"PSL1"[..], &nonce, &body].concat()
}

/// All that a request can change: the person's settings, the timers, the pause, the plans to stop, the talks, the jobs, and
/// GitHub.
fn all(page: &Page) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for name in ["config", "units", "state/paused", "state/routines", "state/stop", "state/jobs", "state/page/demo/talks"] {
        let mut left = vec![page.world.path(name)];
        while let Some(path) = left.pop() {
            if path.is_dir() {
                left.extend(std::fs::read_dir(&path).expect("a folder").flatten().map(|entry| entry.path()));
            } else if let Ok(data) = std::fs::read(&path) {
                found.push((path.display().to_string(), String::from_utf8_lossy(&data).into_owned()));
            }
        }
    }
    found.sort();
    found.extend(written(page.world).into_iter().map(|(call, body)| (call, body.to_string())));
    found
}

fn id_of(number: usize) -> String {
    format!("{number:08x}-6666-4000-8000-000000000000")
}

/// Push the file of one request with the token alone, and let the computer look. It goes, and nothing changed.
fn is_refused(page: &Page, what: &str, id: &str, file: Vec<u8>) {
    let before = all(page);
    let path = page.place_of(id);
    page.push_bytes(&owner(), &[(path.clone(), file)]);
    page.look();
    assert!(!page.files().contains(&path), "{what}: it stays");
    assert_eq!(all(page), before, "{what}: something changed");
}

#[test]
fn with_the_token_of_the_page_alone_no_request_is_done() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    page.look();
    let place = page.place.clone();
    let rows = each_kind();
    let kinds: BTreeSet<String> = rows.iter().map(|(kind, _)| kind.to_string()).collect();
    assert_eq!(kinds, listed(), "each kind of request has its row here");

    // Each kind, plain as an older page sends it, and under a seal of another key.
    for (number, (kind, keys)) in rows.into_iter().enumerate() {
        let mut request = page.request(kind, keys);
        let (id, other) = (id_of(number), id_of(number + 100));
        request["id"] = id.clone().into();
        let text = request.to_string();
        is_refused(&page, kind, &id, text.clone().into_bytes());
        is_refused(&page, kind, &other, forged(&place, &other, &text.replace(&id, &other)));
    }
    let said = page.troubles().join("\n");
    assert!(said.contains("refused unread") && !said.contains("words-of-a-thief"), "{said}");
    assert_eq!(files_with(page.world, "words-of-a-thief"), Vec::<std::path::PathBuf>::new());

    let fresh = || {
        let request = page.request("pause", json!({}));
        let id = request["id"].as_str().expect("its id").to_string();
        (id, request.to_string())
    };
    // A real request is done once. Sent again, with its name or another one, it does nothing.
    let (id, text) = fresh();
    let real = page.sealed(&place, &id, &text);
    page.push_bytes(&owner(), &[(page.place_of(&id), real.clone())]);
    page.look();
    assert!(page.home("paused/demo").exists(), "{:?}", page.result(&id));
    std::fs::remove_file(page.home("paused/demo")).expect("the pause");
    is_refused(&page, "sent again", &id, real.clone());
    is_refused(&page, "sent again with a new name", &id_of(200), real);

    // A real one that was not seen yet, sealed for somewhere else, or changed.
    let elsewhere = format!("acme.{}/demo", "c".repeat(32));
    for (what, sealed_for) in [("another computer", elsewhere.as_str()), ("another repository", &place.replace("/demo", "/other"))] {
        let (id, text) = fresh();
        is_refused(&page, what, &id, page.sealed(sealed_for, &id, &text));
    }
    let (id, text) = fresh();
    let mut changed = page.sealed(&place, &id, &text);
    *changed.last_mut().expect("bytes") ^= 1;
    is_refused(&page, "one changed byte", &id, changed);
    let mut git = page.world.command(std::path::Path::new("git"));
    git.arg("-C").arg(page.world.path("state.git")).args(["show", &format!("main:{place}/state.json")]);
    let state = git.output().expect("git starts").stdout;
    assert!(state.starts_with(b"PSL1"));
    is_refused(&page, "a state file of the computer", &id_of(201), state);

    // The secret changes. Not in an agent's session, and not without a terminal.
    let key = page.world.path("config/page.key");
    let secret = || std::fs::read_to_string(&key).expect("the secret").trim().to_string();
    let mut in_session = page.world.command(&program::under_test());
    let refused = in_session.args(["page", "--new-secret"]).env("PULSAR_CAN", "code").output().expect("it starts");
    assert!(!refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("agent session"), "{refused:?}");
    let refused = page.pulsar(&["page", "--new-secret"]);
    assert!(refused.code != Some(0) && format!("{refused:?}").contains("at a terminal only"), "{refused:?}");
    assert_eq!(secret(), SECRET);
    let done = at_terminal(page.world, &["page", "--new-secret"], &[("A nickname for the device", ""), ("Paste the token", "")]);
    assert_eq!(done.code, Some(0), "{done:?}");
    assert!(secret() != SECRET && !done.out.contains(&secret()), "{}", done.out);

    // A request of the old secret does nothing here.
    let (id, text) = fresh();
    is_refused(&page, "sealed before the change", &id, page.sealed(&place, &id, &text));

    // A computer that still has the old secret, and has not looked yet, is asked for the new code at `pulsar page`.
    assert_eq!(page.other_computer().publish().code, Some(0)); // one that has the new secret
    std::fs::write(&key, format!("{SECRET}\n")).expect("the old secret");
    let other = page.pulsar(&["page", "--repo", "demo", "--name", "Lyra"]);
    assert!(other.code != Some(0) && format!("{other:?}").contains("needs its code"), "{other:?}");
    assert_eq!(secret(), "changed");

    // Nor does one do what the old secret orders: it reads the note, gives the secret up and asks for the new one.
    std::fs::write(&key, format!("{SECRET}\n")).expect("the old secret");
    let (id, text) = fresh();
    page.push_bytes(&owner(), &[(page.place_of(&id), page.sealed(&place, &id, &text))]);
    let looked = page.pulsar(&["page-look"]);
    assert_ne!(looked.code, Some(0), "{looked:?}");
    assert!(!page.home("paused/demo").exists(), "the old secret still orders");
    assert_eq!(secret(), "changed");
    let status = format!("{:?}", page.pulsar(&["status", "demo"]));
    assert!(status.contains("was changed on another computer") && status.contains("pulsar page --code"), "{status}");
}
