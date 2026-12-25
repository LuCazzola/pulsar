/// GitHub as the Python test served it: a path to its answer, and who changed which text.
struct Served<'a>(&'a Value);

impl GitHub for Served<'_> {
    fn get(&self, path: &str) -> Result<Value, String> {
        let path = format!("/{}", path.split('?').next().unwrap_or_default().replace("{owner}/{repo}", "acme/demo"));
        match self.0.get(&path).cloned() {
            Some(answer) if answer["status"].as_u64().is_some_and(|status| status >= 400) => Err(answer["message"].to_string()),
            Some(answer) => Ok(answer),
            None => Err(format!("nothing at {path}")),
        }
    }

    fn about(&self, _: &str, ids: &[&str]) -> Result<Value, String> {
        let one = |id: &&str| {
            let hands = &self.0["writers"][*id];
            let titles: Vec<Value> = hands.get("title").map(|who| serde_json::json!({"actor": who})).into_iter().collect();
            let counts = serde_json::json!({"totalCount": titles.len(), "filteredCount": titles.len(), "nodes": titles});
            serde_json::json!({"id": id, "lastEditedAt": hands.get("text").map(|_| "x"), "editor": hands.get("text"),
                               "userContentEdits": {"totalCount": 0, "nodes": []}, "timelineItems": counts})
        };
        Ok(serde_json::json!({"data": {"nodes": ids.iter().map(one).collect::<Vec<_>>()}}))
    }
}

/// Each case of one Python test: the two guards of an agent answer as the Python guards did.
fn expects(test: &str) {
    let all: Value = serde_json::from_str(include_str!("from_python.json")).expect("JSON");
    let cases = all["tests"][test].as_array().expect("the cases of the test");
    let mut wrong = Vec::new();
    for case in cases {
        let context = &all["contexts"][case[0].as_u64().expect("a context") as usize];
        let (command, refused, word) = (case[1].as_str().expect("a command"), case[2] == true, case[3].as_str().expect("a word"));
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path().canonicalize().expect("its real path");
        let work = top.join("work");
        std::fs::create_dir(&work).expect("a folder");
        // The files that the Python test writes into its working copy.
        std::fs::write(work.join("c.md"), "**builder** now\n\nask @alice").expect("a text");
        std::fs::write(work.join("c.json"), "{\"title\": \"x\", \"body\": \"a\\n@alice\"}").expect("a body");
        std::fs::write(top.join("session.json"), context["note"].to_string()).expect("a note");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary: top.join("tmp") };
        let github = Served(&context["github"]);
        let given = Given { work: &work, places: &places, github: &github, efforts: &[] };
        let asked = Asked { call: Call::Command(command.into()), cwd: None, unasked: true };
        // The session guard first: its words are the ones that the Python test reads.
        let said = check(&asked, &given).map(drop).and_then(|()| role::check(&asked, &work, &places));
        let fits = match &said {
            Ok(()) => !refused,
            Err(why) => refused && why.to_string().contains(word),
        };
        if !fits {
            wrong.push(format!("{command:?}: refused {refused} with {word:?} was wanted, not {said:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
