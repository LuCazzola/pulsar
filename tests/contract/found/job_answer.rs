//! Found by the comparison with the Python tests (#226): the answer of the session that reads a job's log went to the page
//! as the session wrote it.
use contract::world;
use serde_json::{Value, json};

#[test]
fn an_answer_about_a_job_names_no_private_word_of_its_place() {
    let mut world = world!();
    let place = "kind = \"here\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\nabout = \"The computer below the desk\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n\
                 [private]\nhide = [\"Nightingale\"]\n";
    world.write("config/places/near.toml", place);
    std::fs::set_permissions(world.path("config/places"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).expect("a private folder");
    let record = json!({"id": "j0123abcd", "asked": "2026-12-20T10:00:00Z", "name": "train", "run": ["true"], "results": "out", "hours": 4,
                        "repo": "demo", "project": "acme/demo", "issue": 7, "place": "near", "state": "done", "note": "", "tail": "step 40"});
    world.write("state/jobs/j0123abcd/job.json", &record.to_string());
    let page = world.with_page();
    page.look();
    let answer = json!({"answer": "It runs on nightingale, at step 40.", "stop": false});
    page.world.plays("", json!([{"text": answer.to_string()}]));
    page.does("job-ask", json!({"job": "j0123abcd", "text": "Where is it?"}));
    let state = page.state();
    let said: &Value = &state["jobs"][0]["say"][1];
    assert_eq!(said["who"], "agent", "{state:#}");
    let text = said["text"].as_str().expect("its words");
    assert!(text.contains("at step 40") && !text.to_lowercase().contains("nightingale"), "{text}");
}
