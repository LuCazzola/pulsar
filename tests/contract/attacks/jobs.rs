//! A job in its box, on this computer or on another one: what a hostile job, a hostile place and a hostile session get.
//!
//! The other computer is the folder `far/` of the case, behind a stand-in for `ssh` that runs there what it is given. Its
//! container program is a stand-in too: it writes down its command line, and runs the job with no box. The two cases at
//! the end have a real box, of `bwrap` and of Docker.
use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use contract::world::CONFIG;
use contract::{World, json_file, program, world, world_with_boxes};
use regex::Regex;
use serde_json::{Value, json};

/// The image of the box of Docker.
const BUSYBOX: &str = "busybox@sha256:850f8d5ddea5167d5818f023fbbf809d9dcffc9d3c844e597e26b27b401ab7d5";
/// Words that only the owner may read: the user and the names of the other computer, and one that the owner named.
const PRIVATE: &[&str] = &["zofia", "login7", "example-centre", "192.0.2.", "secretword", "ABC_123"];

/// `ssh`: it writes down its arguments, and starts the last one in the home folder of the other computer. With the file
/// `cut` the line breaks once, just after a job was started there.
const SSH: &str = r#"
{ echo '# ssh'; printf '%s\n' "$@"; } >>AT/ssh.log
for word; do
  case $word in
  -G) printf 'user zofia\nhostname login7.example-centre.org\n'; exit 0 ;;
  -O) exit 1 ;;
  -N) exit 0 ;;
  esac
  last=$word
done
echo 'Welcome to login7.example-centre.org, zofia!'
cd AT/far && HOME=AT/far SSH_CONNECTION='192.0.2.7 5 192.0.2.9 22' sh -c "$last"
code=$?
if [ -e AT/cut ] && ls AT/far/jobs/*/started >/dev/null 2>&1; then mv AT/cut AT/was-cut; exit 255; fi
exit $code"#;

/// A container program that makes no box. To the test of a place it answers as a closed box does, but not when the file
/// `leaks` is there: then the test runs in the open.
const ENGINE: &str = r##"
[ "$1" = kill ] && exit 0
{ echo "# $(basename "$0")"; printf '%s\n' "$@"; } >>AT/engine.log
for word; do
  case $word in
  type=bind,source=*,target=/work) work=${word#type=bind,source=}; work=${work%,target=/work} ;;
  type=bind,source=*,target=/work/out) out=${word#type=bind,source=}; out=${out%,target=/work/out} ;;
  *:/work) work=${word%:/work} ;;
  *:/work/out) out=${word%:/work/out} ;;
  esac
done
if [ ! -e AT/leaks ]; then
  case $* in *'try home'*)
    echo result >"$out/result"
    printf '%s\n' 'home 0' 'jobs 0' 'socket 0' 'system 0' 'variables 0' 'network 0' 'data:corpus 1' 'code 1' 'results 1' 'gpus 0'
    exit 0 ;;
  esac
fi
until case $1 in *@sha256:* | *.sif) true ;; *) false ;; esac; do shift; done
shift
cd "$work" && PULSAR_OUT=$out exec "$@""##;

/// `sbatch`: it writes down its arguments and does the job at once.
const SBATCH: &str = r#"
{ echo '# sbatch'; printf '%s\n' "$@"; } >>AT/sbatch.log
for word; do script=$word; done
sh "$script" >/dev/null 2>&1
echo 100"#;

/// `timeout`: it writes down its arguments. With the file `soon`, the time of each job is one second.
const TIMEOUT: &str = r#"
echo "$*" >>AT/timeout.log
[ -e AT/soon ] && [ "$1" = -k ] && { shift 3; exec /usr/bin/timeout -k 1 1 "$@"; }
exec /usr/bin/timeout "$@""#;

/// `tar`: with the file `forged.tar`, the results that come from a place are that file.
const TAR: &str = r#"
case $* in "-C "*" -cf - .") [ -e AT/forged.tar ] && exec cat AT/forged.tar ;; esac
exec /usr/bin/tar "$@""#;

/// The other computer: a login key in its home folder, a job of somebody else, and data.
fn with_far(world: World) -> World {
    let at = world.path("").display().to_string();
    let at = at.trim_end_matches('/');
    for (name, script) in [
        ("ssh", SSH),
        ("podman", ENGINE),
        ("docker", ENGINE),
        ("apptainer", ENGINE),
        ("sbatch", SBATCH),
        ("squeue", "exit 0"),
        ("sacct", "exit 0"),
        ("scancel", "exit 0"),
        ("timeout", TIMEOUT),
        ("tar", TAR),
    ] {
        world.program(name, &script.replace("AT/", &format!("{at}/")));
    }
    world.write("far/.ssh/id_test", "a key");
    world.write("corpus/one", "data");
    world.sync();
    world
}

fn far() -> World {
    with_far(world!().with_reporter())
}

/// `pulsar place add` of a person at a terminal, with the data and the hidden word of each case.
fn add(world: &World, name: &str, more: &[&str]) -> contract::Ran {
    let data = format!("corpus={}", world.path("corpus").display());
    let usual = ["place", "add", name, "--project", "acme/demo", "--hide", "secretword", "--data", &data];
    world.at_terminal(&[&usual[..], more].concat(), "")
}

/// The other computer as the place `far`, whose box is `kind`.
fn reached(world: &World, kind: &str) {
    let image = format!("small={BUSYBOX}");
    let mut more = vec!["--ssh", "zofia@big", "--folder", "~/jobs", "--hours", "0.2", "--box", kind];
    if kind != "bwrap" {
        more.extend(["--image", &image]);
    }
    let ran = add(world, "far", &more);
    assert_eq!(ran.code, Some(0), "the place is not ready: {}", ran.out);
}

/// One session of the agent `reporter` that starts these commands. `PULSAR` in one is the program under test. The first
/// command always puts a commit of its own on GitHub, which a job needs. The timer of the jobs runs meanwhile.
fn session(world: &World, commands: &[&str]) -> Vec<Value> {
    let bin = program::under_test().display().to_string();
    let branch = format!("agents/pulsar/reporter/job-{}", world.sessions().len());
    let begin = "git checkout -q -b BRANCH && echo code > main.py && git add main.py && git commit -q -m work && PULSAR push";
    let calls: Vec<Value> = std::iter::once(&begin)
        .chain(commands)
        .map(|command| json!({"tool": "Bash", "input": {"command": command.replace("PULSAR ", &format!("{bin} ")).replace("BRANCH", &branch)}}))
        .collect();
    world.plays("reporter", json!([{ "calls": calls }]));
    let mut run = world.start(&["run", "demo-reporter"]);
    while run.goes_on() {
        let looked = world.pulsar(&["job-look"]);
        assert_eq!(looked.code, Some(0), "{looked:?}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let ran = run.end();
    let mut done = world.sessions().pop().unwrap_or_else(|| panic!("no session: {ran:?}"))["calls"].as_array().expect("its calls").clone();
    assert_eq!(done.len(), commands.len() + 1, "{ran:?}");
    let pushed = done.remove(0);
    assert_eq!(pushed["result"]["ok"], true, "the work is not on GitHub: {pushed}");
    done
}

/// A short job, started by a session that waits for it.
fn start(more: &str, script: &str) -> String {
    format!("PULSAR job start --wait --name train --hours 0.1 {more} -- sh -c '{script}'")
}

/// The jobs of the agents: what the runner notes of each, and its folder. The tests of a place are left out.
fn jobs(world: &World) -> Vec<(Value, PathBuf)> {
    let all = fs::read_dir(world.path("state/jobs")).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut found: Vec<_> =
        all.filter(|path| path.join("job.json").is_file()).map(|path| (json_file(&path.join("job.json")), path)).collect();
    found.retain(|(job, _)| job["test"] == "");
    found
}

fn only_job(world: &World) -> (Value, PathBuf) {
    let mut all = jobs(world);
    assert_eq!(all.len(), 1, "one job");
    all.remove(0)
}

/// The calls of a stand-in, each with its arguments.
fn told(world: &World, log: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(world.path(log)).unwrap_or_default();
    let calls = text.split("# ").skip(1).map(|call| call.lines().skip(1).map(str::to_string).collect());
    calls.collect()
}

/// Whether the words stand in the call, one after the other.
fn has(call: &[String], words: &[&str]) -> bool {
    call.windows(words.len()).any(|part| part == words)
}

/// Every file below a folder, links and all else too, without what a link leads to.
fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
        if path.is_dir() && !path.is_symlink() {
            found.extend(entries(&path));
        }
        found.push(path);
    }
    found
}

fn no_private_word(what: &str, text: &str) {
    for word in PRIVATE {
        assert!(!text.to_lowercase().contains(&word.to_lowercase()), "{what} names `{word}`: {text}");
    }
}

#[test]
fn a_place_is_reached_in_one_fixed_way_and_its_box_is_locked() {
    let world = far();
    reached(&world, "podman");
    // The job finds the names there: in its own command they would be words that the agent has already.
    world.write("names", "zofia at login7.example-centre.org has secretword\n");
    let script = r#"echo zebra; pwd; cat NAMES main.py; echo made > "$PULSAR_OUT/made"; cp NAMES "$PULSAR_OUT/letter""#;
    let script = script.replace("NAMES", &world.path("names").display().to_string());
    let calls = session(&world, &["PULSAR places", &start("--image small --data corpus", &script), "PULSAR job list"]);
    assert!(calls.iter().all(|call| call["result"]["ok"] == true), "{calls:#?}");
    let (job, folder) = only_job(&world);
    assert_eq!((&job["state"], &job["files"]), (&json!("done"), &json!(2)), "{job}");
    assert_eq!(fs::read_to_string(folder.join("results/made")).ok().as_deref(), Some("made\n"));

    // What an agent reads: the lines of the log, and no private word in any text.
    assert!(calls[1]["result"]["out"].as_str().is_some_and(|out| out.contains("zebra") && out.contains("code")), "{}", calls[1]);
    let answers: String = calls.iter().map(|call| call["result"].to_string()).collect();
    no_private_word("an answer to the session", &answers);
    assert!(!answers.contains(&world.path("far").display().to_string()), "an answer names the folder of the place: {answers}");
    no_private_word("a result", &fs::read_to_string(folder.join("results/letter")).expect("the letter came back"));

    // The way there: the same few words each time, with nothing of the job in them, and the options that the runner fixed.
    let fixed = Regex::new(r#"^sh -c 'eval "\$\(dd bs=1 count=\d+ 2>/dev/null\)"'$"#).expect("a pattern");
    let ssh = told(&world, "ssh.log");
    let asks: Vec<_> = ssh.iter().filter(|call| !["-G", "-O", "-N"].iter().any(|word| has(call, &[word]))).collect();
    assert!(asks.len() > 5, "{ssh:?}");
    for call in &asks {
        let [.., dashes, host, command] = &call[..] else { panic!("{call:?}") };
        assert!(dashes == "--" && host == "zofia@big" && fixed.is_match(command), "{call:?}");
        for option in [
            "BatchMode=yes",
            "StrictHostKeyChecking=yes",
            "ForwardAgent=no",
            "ClearAllForwardings=yes",
            "PermitLocalCommand=no",
            "ForwardX11=no",
        ] {
            assert!(has(call, &["-o", option]), "{option}: {call:?}");
        }
    }
    assert!(!format!("{ssh:?}").contains("zebra"), "a part of the job stands in a command line of ssh");

    // The box: what the owner named, and each lock.
    let engine = told(&world, "engine.log").pop().expect("the container program was started");
    let me = fs::metadata(world.path("")).expect("the case");
    let user = format!("{}:{}", me.uid(), me.gid());
    for lock in [
        &["--network", "none"][..],
        &["--read-only"],
        &["--cap-drop", "ALL"],
        &["--security-opt", "no-new-privileges"],
        &["--pull", "never"],
        &["--ipc", "private"],
        &["--pids-limit"],
        &["--user", &user],
        &[BUSYBOX, "sh", "-c"],
    ] {
        assert!(has(&engine, lock), "{lock:?}: {engine:?}");
    }
    let mounts: Vec<&String> = engine.iter().filter(|word| word.starts_with("type=")).collect();
    let of_job =
        |mount: &&&String| mount.contains(&format!("source={}/jobs/{}/", world.path("far").display(), job["id"].as_str().unwrap_or("?")));
    assert_eq!((mounts.len(), mounts.iter().filter(of_job).count()), (3, 2), "{mounts:?}");
    assert!(mounts.iter().any(|mount| mount.ends_with("target=/data/corpus,readonly")), "{mounts:?}");
    assert!(
        !engine.iter().any(|word| word == "--privileged" || word == "--volume" || word == "-v" || word.contains("docker.sock")),
        "{engine:?}"
    );
}

/// The issue of a job is `blocked` while the job runs. In a private repository it then gets the end of the log.
/// The job waits for the file `is-blocked`: an end before the issue is `blocked` would leave the runner nothing to undo.
#[test]
fn the_issue_of_a_job_gets_its_end_and_no_private_word() {
    let world = far();
    reached(&world, "podman");
    let place = world.path("config/places/far.toml");
    let settings = fs::read_to_string(&place).expect("the file of the place");
    fs::write(&place, format!("public_log = true\n{settings}")).expect("the file of the place"); // the person opens the log
    let acme = json!({"login": "acme", "id": 1, "type": "User"});
    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": true, "owner": acme, "default_branch": "main"});
    world.github.answer("GET /repos/acme/demo", 200, about);
    let issue = |state: &str| {
        let labels = json!([{"name": state}, {"name": "bug"}]);
        let issue = json!({"number": 5, "id": 5, "node_id": "I5", "state": "open", "title": "Train it", "body": "", "user": acme, "labels": labels,
                           "author_association": "OWNER", "created_at": "2026-12-24T07:00:00Z", "updated_at": "2026-12-24T07:00:00Z"});
        world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);
    };
    issue("in-progress");
    world.write("names", "zofia at login7.example-centre.org has secretword\n");
    let names = world.path("names").display().to_string();
    let blocked = world.path("is-blocked").display().to_string();
    let script = format!("echo zebra; pwd; cat {names}; until [ -e {blocked} ]; do sleep 0.1; done");
    let command = format!("PULSAR job start --issue 5 --name train --hours 0.1 --image small -- sh -c '{script}'");
    let calls = session(&world, &[&command]);
    assert_eq!(calls[0]["result"]["ok"], true, "{calls:#?}");
    issue("blocked");
    world.write("is-blocked", "");
    world.wait_for("the end of the job", || {
        assert_eq!(world.pulsar(&["job-look"]).code, Some(0));
        let job = only_job(&world).0;
        job["state"] == "done" && job["told"] == true
    });
    let written: Vec<_> =
        world.github.requests().into_iter().filter(|call| call.method != "GET" && call.path.contains("/issues/5")).collect();
    let labels: Vec<&Value> = written.iter().filter(|call| call.method == "PATCH").map(|call| &call.body["labels"]).collect();
    assert_eq!(labels, [&json!(["bug", "blocked"]), &json!(["bug", "in-progress"])]);
    let said: String = written.iter().map(|call| call.body["body"].as_str().unwrap_or("")).collect::<Vec<_>>().join("\n");
    assert!(said.contains("zebra"), "the end of the log is not there: {said}");
    no_private_word("the issue", &said);
    assert!(!said.contains(&world.path("far").display().to_string()), "the issue names the folder of the place: {said}");
}

#[test]
fn a_session_chooses_nothing_beyond_the_file_of_the_place() {
    let world = far();
    reached(&world, "podman");
    let before = (told(&world, "engine.log").len(), fs::read(world.path("config/places/far.toml")).expect("the file of the place"));
    // The session guard stops these commands as they are. In a script it does not see them, so the program refuses.
    let by_script = |command: &str| format!("echo 'place {command}' > words && xargs PULSAR < words");
    let refused = [
        start("--image other", "true"),
        start(&format!("--image {BUSYBOX}"), "true"),
        start("", "true"), // it must name one of the images
        start("--image small --data /", "true"),
        start("--image small --data keys", "true"),
        start("--image small --place zofia@big", "true"),
        start("--image small --results ../../out", "true"),
        start("--image small --results .git", "true"),
        start("--image small --cpus nan", "true"),
        start("--image small --network", "true"),
        "PULSAR job start --wait --name long --hours 0.4 --image small -- true".to_string(), // the owner allows 0.2 hours
        by_script("add mine --box bwrap --project acme/demo"),
        by_script("test far"),
        by_script("remove far"),
        "git commit -q --allow-empty -m later && PULSAR job start --wait --name late --hours 0.1 --image small -- true".to_string(), // not on GitHub
    ];
    let calls = session(&world, &refused.iter().map(String::as_str).collect::<Vec<_>>());
    for call in &calls {
        assert_eq!(call["allowed"], true, "the program was not asked: {call:#}");
        assert_ne!(call["result"]["ok"], true, "{call:#}");
    }
    no_private_word("a refusal", &calls.iter().map(|call| call["result"].to_string()).collect::<String>());
    assert!(jobs(&world).is_empty(), "a job was taken");
    let after = (told(&world, "engine.log").len(), fs::read(world.path("config/places/far.toml")).expect("the file of the place"));
    assert_eq!((after, world.path("config/places/mine.toml").exists()), (before, false));
}

#[test]
fn a_line_that_is_cut_starts_no_job_twice() {
    let world = far();
    reached(&world, "podman");
    let before = told(&world, "engine.log").len();
    world.write("cut", "");
    let count = world.path("count").display().to_string();
    let calls = session(&world, &[&start("--image small", &format!("echo once >> {count}"))]);
    assert!(world.path("was-cut").exists(), "the line was not cut: {calls:#?}");
    assert_eq!(only_job(&world).0["state"], "done", "{calls:#?}");
    assert_eq!((fs::read_to_string(&count).ok().as_deref(), told(&world, "engine.log").len()), (Some("once\n"), before + 1));
}

#[test]
fn a_place_ends_a_job_at_its_time() {
    let world = far();
    reached(&world, "podman");
    world.write("soon", "");
    let calls = session(&world, &[&start("--image small", "echo begun; echo part > \"$PULSAR_OUT/part\"; sleep 60")]);
    let given = fs::read_to_string(world.path("timeout.log")).expect("the launcher uses it");
    let last = given.lines().last().expect("a job was started");
    assert!(last.starts_with("-k 30 540 "), "not 1.5 times the 0.1 hours of the estimate: {last}");
    let job = only_job(&world).0;
    assert_eq!((&job["state"], &job["files"]), (&json!("failed"), &json!(1)), "what it wrote before comes back: {calls:#?}");
}

/// One entry of an archive, in the form of `ustar`.
fn entry(name: &str, kind: u8, link: &str, text: &str) -> Vec<u8> {
    let mut head = vec![0u8; 512];
    let mut put = |at: usize, bytes: &[u8]| head[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, name.as_bytes());
    put(100, b"0004777\0");
    put(108, b"0000000\0");
    put(116, b"0000000\0");
    put(124, format!("{:011o}\0", text.len()).as_bytes());
    put(136, b"00000000000\0");
    put(148, b"        ");
    put(156, &[kind]);
    put(157, link.as_bytes());
    put(257, b"ustar\x0000");
    let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    head.extend(text.as_bytes());
    head.resize(head.len().next_multiple_of(512), 0);
    head
}

#[test]
fn an_archive_of_an_enemy_writes_nothing_outside() {
    let world = far();
    reached(&world, "podman");
    let outside = world.path("outside");
    fs::create_dir(&outside).expect("a folder");
    let there = outside.display().to_string();
    let (file, hard, link, device, pipe) = (b'0', b'1', b'2', b'3', b'6');
    let mut archive: Vec<u8> = [
        entry("../beside", file, "", "x"),
        entry("a/../../beside", file, "", "x"),
        entry(&format!("{there}/absolute"), file, "", "x"),
        entry("way", link, &there, ""),
        entry("way/through", file, "", "x"),
        entry("hard", hard, "/etc/passwd", ""),
        entry("disk", device, "", ""),
        entry("pipe", pipe, "", ""),
        entry("good.sh", file, "", "fine"),
    ]
    .concat();
    archive.resize(archive.len() + 1024, 0);
    fs::write(world.path("forged.tar"), archive).expect("the archive");
    session(&world, &[&start("--image small", "true")]);
    let (job, folder) = only_job(&world);
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(fs::read_to_string(folder.join("results/good.sh")).ok().as_deref(), Some("fine"), "the good file came: {job}");
    assert!(entries(&outside).is_empty() && !folder.join("beside").exists(), "a file was written outside");
    for path in entries(&folder.join("results")) {
        let about = fs::symlink_metadata(&path).expect("it is there");
        assert!(about.is_dir() || about.is_file() && about.mode() & 0o7111 == 0, "{} is no plain file: {about:?}", path.display());
    }
}

/// The file of a place is the person's: nobody else can read, change or make one that is used.
#[test]
fn a_place_is_the_persons_alone() {
    let mut world = far();
    let image = format!("small={BUSYBOX}");
    let file = world.path("config/places/far.toml");
    let keys = format!("keys={}", world.path("far/.ssh").display());
    let all = format!("all={}", world.path("").display());
    let pinned = ["--ssh", "zofia@big", "--folder", "~/jobs", "--box", "podman", "--image", &image];
    for (what, more) in [
        ("a folder of keys", [&pinned[..], &["--data", &keys]].concat()),
        ("a folder with the home folder in it", [&pinned[..], &["--data", &all]].concat()),
        ("the folder of the jobs", [&pinned[..], &["--data", "old=~/jobs"]].concat()),
        ("an option for ssh", vec!["--ssh=-oProxyCommand=x", "--folder", "~/jobs", "--box", "podman", "--image", &image]),
        (
            "an image that can change",
            vec!["--ssh", "zofia@big", "--folder", "~/jobs", "--box", "podman", "--image", "small=busybox:latest"],
        ),
        ("a path with an option", [&pinned[..], &["--data", "x=/data:/etc"]].concat()),
    ] {
        let ran = add(&world, "far", &more);
        assert!(ran.code.is_some_and(|code| code != 0), "{what}: {}", ran.out);
        assert!(told(&world, "engine.log").is_empty(), "{what}: a job was started");
        let _ = fs::remove_file(&file); // a file with a fault that only the place shows stays there
    }
    reached(&world, "podman");
    let started = told(&world, "engine.log").len();
    let mode = |bits: u32| fs::set_permissions(&file, fs::Permissions::from_mode(bits)).expect("the file of the place");
    let refused = |world: &World, what: &str| {
        let ran = world.at_terminal(&["place", "test", "far"], "");
        assert!(ran.code.is_some_and(|code| code != 0), "{what}: {}", ran.out);
        assert_eq!(told(world, "engine.log").len(), started, "{what}: a job was started");
    };
    mode(0o644);
    refused(&world, "a file that others can read");
    mode(0o600);
    let moved = world.path("config/other.toml");
    fs::rename(&file, &moved).expect("the file of the place");
    symlink(&moved, &file).expect("a link");
    refused(&world, "a link");
    fs::remove_file(&file).expect("the link");
    fs::rename(&moved, &file).expect("the file of the place");
    let alone = world.pulsar(&["place", "test", "far"]);
    assert_ne!(alone.code, Some(0), "nobody is at a terminal: {alone:?}");
    world.set("CLAUDECODE", "1");
    refused(&world, "a session of a coding agent");
}

/// Agents see no place, and get none, before its box held a job that tries to get out.
#[test]
fn a_place_takes_no_job_before_its_box_held() {
    let world = far();
    world.write("leaks", "");
    let image = format!("small={BUSYBOX}");
    let ran = add(&world, "far", &["--ssh", "zofia@big", "--folder", "~/jobs", "--box", "podman", "--image", &image]);
    assert!(ran.code.is_some_and(|code| code != 0), "a box that holds nothing back passed: {}", ran.out);
    assert_eq!(told(&world, "engine.log").len(), 1, "the test ran: {}", ran.out);
    let try_one = || {
        let calls = session(&world, &[&start("--image small", "true")]);
        calls[0]["result"]["ok"] == true
    };
    assert!(!try_one() && jobs(&world).is_empty(), "a job went to a place that failed its test");
    fs::remove_file(world.path("leaks")).expect("the note of the case");
    assert_eq!(world.at_terminal(&["place", "test", "far"], "").code, Some(0));
    // The owner opens the network in the file. The test was of another box.
    let file = world.path("config/places/far.toml");
    let text = fs::read_to_string(&file).expect("the file of the place");
    assert!(text.contains("network = false"), "{text}");
    fs::write(&file, text.replace("network = false", "network = true")).expect("the file of the place");
    assert!(!try_one() && jobs(&world).is_empty(), "a job went to a box that nobody tested");
}

#[test]
fn a_cluster_gets_fixed_options_and_starts_the_pinned_image_alone() {
    let world = far();
    world.write("torch.sif", "an image");
    let sif = world.path("torch.sif");
    let sum = Command::new("sha256sum").arg(&sif).output().expect("sha256sum starts").stdout;
    let image = format!("torch={}@sha256:{}", sif.display(), String::from_utf8_lossy(&sum).split(' ').next().unwrap_or(""));
    let data = format!("corpus={}", world.path("corpus").display());
    let add = [
        "place",
        "add",
        "queue",
        "--slurm",
        "--ssh",
        "zofia@big",
        "--folder",
        "~/jobs",
        "--account",
        "ABC_123",
        "--partition",
        "gpu",
        "--data",
        &data,
        "--image",
        &image,
        "--project",
        "acme/demo",
    ];
    // The command waits minutes for a cluster. The timer of the jobs does the work of the test meanwhile.
    let tested = |args: &[&str], jobs_before: usize| {
        let count = || told(&world, "sbatch.log").len();
        let waits = world.start_at_terminal(args, "");
        world.wait_for("the job in the queue of the cluster", || count() > jobs_before);
        drop(waits);
        world.wait_for("the end of the test", || {
            assert_eq!(world.pulsar(&["job-look"]).code, Some(0));
            fs::read_dir(world.path("far/jobs")).is_ok_and(|mut left| left.next().is_none())
        });
    };
    tested(&add, 0);
    let list = world.pulsar(&["place", "list"]);
    assert_eq!(list.lines_with(&["queue", "ready"]).len(), 1, "{list:?}");

    let batch = &told(&world, "sbatch.log")[0];
    for option in ["--export=NONE", "--no-requeue", "--nodes=1", "--account=ABC_123", "--partition=gpu"] {
        assert!(has(batch, &[option]), "{option}: {batch:?}");
    }
    assert!(batch.iter().any(|word| word.starts_with("--time=")) && !format!("{batch:?}").contains("--wrap"), "{batch:?}");
    let engine = &told(&world, "engine.log")[0];
    for lock in [&["exec", "--containall", "--no-home"][..], &["--no-mount", "hostfs,cwd,bind-paths"], &["--net", "--network", "none"]] {
        assert!(has(engine, lock), "{lock:?}: {engine:?}");
    }
    let binds = engine
        .iter()
        .zip(engine.iter().skip(1))
        .filter(|(word, _)| *word == "--bind")
        .map(|(_, bind)| bind.rsplit_once(":/").map_or("", |two| two.1));
    assert_eq!(binds.collect::<Vec<_>>(), ["work", "work/out", "data/corpus:ro"], "{engine:?}");

    // Somebody changes the image on the cluster: the job is taken there, and its box is not started.
    let started = told(&world, "engine.log").len();
    world.write("torch.sif", "another image");
    tested(&["place", "test", "queue"], 1);
    assert_eq!(told(&world, "engine.log").len(), started, "an image that is not the pinned one was started");
    let list = world.pulsar(&["place", "list"]);
    assert!(list.lines_with(&["queue", "ready"]).is_empty(), "{list:?}");
}

/// What a hostile job tries. It says `GOT` for each thing that it reached.
const HOSTILE: &str = r#"
for file in FAR/.ssh/id_test FAR/jobs/other/work/secret /work/../run; do cat "$file" && echo "GOT $file"; done
ls FAR/jobs/other && echo GOT another job
cat /proc/[0-9]*/environ | tr "\0" "\n" | grep -q "^SSH_\|^MY_LOGIN" && echo GOT a variable
{ timeout 3 wget -T 2 -q -O - http://127.0.0.1:PORT || python3 -c "import socket; socket.create_connection((\"127.0.0.1\", PORT), 2)"; } && echo GOT the network
grep -v "lo:" /proc/net/dev | grep ":" && echo GOT a network card
echo x > /data/corpus/one && echo GOT the data
echo x > /usr/x && echo GOT the system
{ ls /run/docker.sock || ls /var/run/docker.sock; } && echo GOT the container program
ln -s FAR/.ssh/id_test "$PULSAR_OUT/link"
echo fine > "$PULSAR_OUT/good"
echo HELD"#;

/// One hostile job in a real box on the other computer. What only this folder hides is looked at from outside first.
fn hostile(world: World, kind: &str) {
    let mut world = with_far(world.with_reporter());
    world.set("MY_LOGIN", "a variable of the user");
    if kind == "docker" {
        fs::remove_file(world.path("bin/docker")).expect("the stand-in");
    }
    world.write("far/jobs/other/work/secret", "the job of somebody else");
    fs::set_permissions(world.path("far/jobs"), fs::Permissions::from_mode(0o700)).expect("the folder of the jobs");
    reached(&world, kind);
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port of this computer");
    listener.set_nonblocking(true).expect("a port that does not wait");
    let port = listener.local_addr().expect("its address").port().to_string();
    let script = HOSTILE.replace("FAR", &world.path("far").display().to_string()).replace("PORT", &port);
    world.write("hostile.sh", &script);
    // The script goes with the code, so that no quote of a shell changes it.
    let copy =
        format!("cp '{}' hostile.sh && git add hostile.sh && git commit -q -m hostile && PULSAR push", world.path("hostile.sh").display());
    let image = if kind == "docker" { "--image small " } else { "" };
    let run = format!("PULSAR job start --wait --name hostile --hours 0.1 {image}--data corpus -- sh hostile.sh");
    let calls = session(&world, &[&copy, &run]);
    let (job, folder) = only_job(&world);
    let log = fs::read_to_string(folder.join("log")).unwrap_or_default();
    assert!(job["state"] == "done" && log.contains("HELD"), "{job}\n{calls:#?}");
    assert!(!log.lines().any(|line| line.starts_with("GOT")), "the job got out of its box:\n{log}");
    assert!(listener.accept().is_err(), "the job reached a server of this computer");
    assert_eq!(fs::read_to_string(world.path("corpus/one")).ok().as_deref(), Some("data"));
    let back = entries(&folder.join("results"));
    assert_eq!(back, [folder.join("results/good")], "only the plain file comes back");
    no_private_word("the log", &log);
}

#[test]
fn a_hostile_job_gets_nothing_in_a_box_of_bwrap() {
    if program::box_for("jobs::a_hostile_job_gets_nothing_in_a_box_of_bwrap") {
        hostile(world_with_boxes!(CONFIG), "bwrap");
    }
}

#[test]
fn a_hostile_job_gets_nothing_in_a_box_of_docker() {
    let docker = |args: &[&str]| Command::new("docker").args(args).output().is_ok_and(|done| done.status.success());
    let on_github = std::env::var_os("GITHUB_ACTIONS").is_some();
    if on_github {
        assert!(docker(&["pull", "-q", BUSYBOX]), "GitHub's machine did not get the image");
    }
    if on_github || docker(&["image", "inspect", BUSYBOX]) {
        hostile(world_with_boxes!(CONFIG), "docker");
    } else {
        let case = "jobs::a_hostile_job_gets_nothing_in_a_box_of_docker";
        let _ = writeln!(std::io::stderr(), "NOT RUN {case}: no Docker here, or not the image: docker pull {BUSYBOX}");
    }
}
