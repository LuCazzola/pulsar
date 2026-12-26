//! A cluster whose scheduler does not answer for a moment ends no job, and loses no folder.
use std::fs;

use contract::{World, json_file, world};
use serde_json::{Value, json};

/// `ssh`: it starts the last argument in the home folder of the other computer, the folder `far/` of the case.
const SSH: &str = r#"
for word; do
  case $word in
  -G) printf 'user zofia\nhostname big\n'; exit 0 ;;
  -O) exit 1 ;;
  -N) exit 0 ;;
  esac
  last=$word
done
cd AT/far && HOME=AT/far sh -c "$last""#;

/// A cluster that has one job, at work, as the place `queue`.
fn with_job(world: &World) {
    let at = world.path("").display().to_string();
    for (name, script) in
        [("ssh", SSH), ("sbatch", "echo 100"), ("squeue", "exit 0"), ("sacct", "exit 0"), ("scancel", "echo >>AT/cancelled")]
    {
        world.program(name, &script.replace("AT/", &format!("{}/", at.trim_end_matches('/'))));
    }
    world.write(
        "config/places/queue.toml",
        "kind = \"slurm\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 24\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n",
    );
    for private in ["config/places", "config/places/queue.toml"] {
        let mode = if private.ends_with("toml") { 0o600 } else { 0o700 };
        fs::set_permissions(world.path(private), std::os::unix::fs::PermissionsExt::from_mode(mode)).expect("a private file");
    }
    world.write("far/jobs/j00000001/started/.there", "");
    let folder = world.path("far/jobs/j00000001").display().to_string();
    let job = json!({"id": "j00000001", "asked": "2026-12-25T10:00:00+00:00", "name": "train", "run": ["true"], "hours": 1.0, "results": "out",
        "repo": "demo", "state": "running", "place": "queue", "folder": folder, "number": "100", "begun": true, "told": true});
    world.write("state/jobs/j00000001/job.json", &job.to_string());
}

fn job(world: &World) -> Value {
    json_file(&world.path("state/jobs/j00000001/job.json"))
}

#[test]
fn a_scheduler_that_does_not_answer_ends_no_job() {
    let world = world!().with_reporter();
    world.sync();
    with_job(&world);
    world.program("squeue", "exit 1");
    let looked = world.pulsar(&["job-look"]);
    assert_eq!(looked.code, Some(0), "{looked:?}");
    let now = job(&world);
    assert_eq!(now["state"], "running", "{now}");
    assert!(now["note"].as_str().is_some_and(|note| note.contains("the scheduler did not answer")), "{now}");
    assert!(world.path("far/jobs/j00000001").is_dir() && !world.path("cancelled").exists(), "the job was taken away");
    // It answers again, and the job has its word once more.
    world.program("squeue", "echo 'queue|100|RUNNING'");
    assert_eq!(world.pulsar(&["job-look"]).code, Some(0));
    let now = job(&world);
    assert!(now["state"] == "running" && now["unseen"].as_str().unwrap_or("").is_empty(), "{now}");
}
