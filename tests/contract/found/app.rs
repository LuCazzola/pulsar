//! `pulsar open` and the local app, from outside: who gets in, and what a stranger, another site and a box get.
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use contract::page::{Phone, SECRET, STATE_REPOSITORY, opened};
use contract::world::{ACME, CONFIG};
use contract::{World, json_file, program, world, world_with_boxes};
use serde_json::{Value, json};

/// What the browser of this case got: the file, and the port and the code in it.
struct Opened {
    file: String,
    port: u16,
    code: String,
}

/// A computer with a screen, whose browser only writes down what it was given. The app stops by itself soon after the case.
fn with_screen(world: &mut World, idle_seconds: &str) {
    world.program("browse", &format!("printf '%s\\n' \"$1\" >> '{}'", world.path("browsed").display()));
    world.set("DISPLAY", ":0");
    world.set("BROWSER", "browse");
    world.set("PULSAR_APP_IDLE_SECONDS", idle_seconds);
}

fn open(world: &World) -> Opened {
    let ran = world.pulsar(&["open"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let browsed = fs::read_to_string(world.path("browsed")).expect("the browser was called");
    let file = browsed.lines().last().expect("with a file").to_string();
    let text = fs::read_to_string(&file).expect("the file for the browser");
    let address = text.split_once("url=http://127.0.0.1:").expect("an address of this computer").1;
    let (port, rest) = address.split_once("/#").expect("a code behind #");
    let code = rest.split_once('"').expect("its end").0.to_string();
    assert!(!ran.out.contains(&code) && !ran.err.contains(&code) && !browsed.contains(&code), "the code was said: {ran:?}");
    Opened { file, port: port.parse().expect("a port"), code }
}

fn version(world: &World) -> String {
    world.pulsar(&["--version"]).out.trim().trim_start_matches("pulsar ").to_string()
}

/// One request as it is, and the whole answer.
fn raw(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the app listens");
    stream.set_read_timeout(Some(Duration::from_secs(10))).expect("a time");
    stream.write_all(request.as_bytes()).expect("the app takes it");
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer); // the app can cut what it refuses
    String::from_utf8_lossy(&answer).into_owned()
}

/// A request with the right `Host`, and `more` lines.
fn ask(port: u16, method: &str, address: &str, more: &str) -> String {
    raw(port, &format!("{method} {address} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{more}\r\n"))
}

/// The session for a code, or the whole refusal.
fn session(port: u16, code: &str) -> Result<String, String> {
    let answer = ask(port, "POST", "/session", &format!("X-Code: {code}\r\n"));
    match answer.split_once("\"session\":\"") {
        Some((_, rest)) => Ok(rest.split_once('"').expect("its end").0.to_string()),
        None => Err(answer),
    }
}

fn with_session(port: u16, address: &str, session: &str) -> String {
    ask(port, "GET", address, &format!("X-Session: {session}\r\n"))
}

fn is_refused(answer: &str) -> bool {
    answer.starts_with("HTTP/1.1 404 ") && answer.ends_with("\r\n\r\nNot found.\n")
}

/// Covers: open
#[test]
fn the_app_opens_in_time_and_lets_only_the_person_in() {
    let mut world = world!();
    with_screen(&mut world, "60");
    // What the files of this computer hold, and no answer may.
    for (name, secret) in [("config/demo/app.pem", "planted-key"), ("state/page/token", "planted-token"), ("home/pass", "planted-pass")] {
        world.write(name, secret);
    }
    let start = Instant::now();
    let first = open(&world);
    let page = ask(first.port, "GET", "/", "");
    let taken = start.elapsed();
    assert!(page.starts_with("HTTP/1.1 200 ") && page.ends_with("</script>\n"), "{page}");
    assert!(taken <= Duration::from_secs(2), "the first whole page took {taken:?}");
    eprintln!("from the command to the first whole page: {taken:?}");
    assert!(!page.to_lowercase().contains("pulsar"), "a stranger learns what is here");
    assert!(page.contains("frame-ancestors 'none'") && !page.contains("Access-Control"), "{page}");
    // The file with the code is for this person alone, and no list of processes has the code.
    assert_eq!(fs::metadata(&first.file).expect("the file").permissions().mode() & 0o777, 0o600);
    for process in fs::read_dir("/proc").expect("the processes").flatten() {
        let line = fs::read(process.path().join("cmdline")).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&line).contains(&first.code), "the code is on a command line");
    }

    let port = first.port;
    // A page of another site: by a form or a script it names itself, and gets no permission to read.
    let refusal = ask(port, "GET", "/state", "");
    assert!(is_refused(&refusal) && !refusal.to_lowercase().contains("pulsar"), "{refusal}");
    let other = ask(port, "POST", "/session", &format!("Origin: http://evil.example\r\nX-Code: {}\r\n", first.code));
    assert_eq!(other, refusal);
    assert_eq!(ask(port, "OPTIONS", "/session", "Origin: http://evil.example\r\n"), refusal);
    // Another name in `Host`, none, or two: nothing, not even the start page, and the code stays.
    let host = format!("Host: 127.0.0.1:{port}\r\n");
    for hosts in [String::new(), "Host: evil.example\r\n".into(), format!("{host}{host}"), format!("{host}Host: evil.example\r\n")] {
        for start_line in ["GET / HTTP/1.1", "POST /session HTTP/1.1", "GET /state HTTP/1.1"] {
            assert_eq!(raw(port, &format!("{start_line}\r\n{hosts}X-Code: {}\r\n\r\n", first.code)), refusal, "{hosts:?}");
        }
    }

    // The code opens one session, and its file goes with it.
    let mine = session(port, &first.code).expect("the code of the person");
    assert!(!fs::exists(&first.file).expect("a look"), "the file stays after its use");
    assert_eq!(session(port, &first.code), Err(refusal.clone()), "a code opened two sessions");
    for address in ["/app.js", "/app.css", "/state", "/session", "/favicon.ico", "/?x", "//"] {
        assert_eq!(ask(port, "GET", address, ""), refusal, "{address}");
        assert_eq!(with_session(port, address, "wrong"), refusal, "{address}");
        assert_eq!(with_session(port, address, &format!("{mine}x")), refusal, "{address}");
    }
    let state = with_session(port, "/state", &mine);
    let version = version(&world);
    assert!(state.ends_with(&format!("{{\"version\":\"{version}\"}}")), "{state}");
    let script = with_session(port, "/app.js", &mine);
    for place in ["Needs you", "Repositories", "Phones", "Places", "Accounts", "Pulsar"] {
        assert!(script.contains(&format!("\"{place}\"")), "no place for {place}");
    }

    // A second `open` gives one more session, and the first one goes on.
    let second = open(&world);
    assert_eq!(second.port, port);
    let theirs = session(port, &second.code).expect("a second code");
    assert!(theirs != mine && with_session(port, "/state", &mine).starts_with("HTTP/1.1 200 "));
    let answers = [page, state, script, refusal, with_session(port, "/app.css", &theirs)].concat();
    assert!(!answers.contains("planted-"), "an answer holds a secret of this computer");
}

/// Covers: open
#[test]
fn an_old_code_opens_nothing() {
    let mut world = world!();
    with_screen(&mut world, "60");
    let opened = open(&world);
    let notes = fs::read_dir(world.path("state/local-app/codes")).expect("the codes").flatten();
    let old = SystemTime::now() - Duration::from_secs(61);
    for note in notes {
        fs::File::options().write(true).open(note.path()).and_then(|file| file.set_modified(old)).expect("an old note");
    }
    assert!(is_refused(&session(opened.port, &opened.code).expect_err("it is old")));
}

/// Covers: open
#[test]
fn many_requests_and_open_connections_do_not_keep_the_person_out() {
    let mut world = world!();
    with_screen(&mut world, "60");
    let opened = open(&world);
    let port = opened.port;
    let mine = session(port, &opened.code).expect("the code");
    let held: Vec<TcpStream> = (0..700).filter_map(|_| TcpStream::connect(("127.0.0.1", port)).ok()).collect();
    assert!(held.len() > 500, "{}", held.len());
    let over = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !over.load(std::sync::atomic::Ordering::Relaxed) {
                    // Half a request, and then another one.
                    if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
                        let _ = stream.write_all(b"GET / HTTP/1.1\r\n");
                        let _ = ask(port, "GET", "/state", "");
                    }
                }
            });
        }
        let mut slowest = Duration::ZERO;
        for _ in 0..20 {
            let start = Instant::now();
            let answer = with_session(port, "/state", &mine);
            slowest = slowest.max(start.elapsed());
            assert!(answer.starts_with("HTTP/1.1 200 "), "the person got {answer:?}");
        }
        over.store(true, std::sync::atomic::Ordering::Relaxed);
        eprintln!("the slowest of 20 answers under load: {slowest:?}");
        assert!(slowest < Duration::from_secs(2), "{slowest:?}");
    });
}

/// A killed app leaves its port behind, and a double click on the icon starts `open` twice. No tab may get that port: it
/// can be another user's by now, and the tab brings the code.
#[test]
fn several_starts_after_a_killed_app_give_no_port_of_a_dead_one() {
    let mut world = world!();
    with_screen(&mut world, "60");
    open(&world);
    let folder = world.path("state/local-app");
    let port_file = folder.join(format!("{}.port", version(&world)));
    let tabs = || -> Vec<String> {
        fs::read_to_string(world.path("browsed")).expect("the browser was called").lines().map(str::to_string).collect()
    };
    for round in 0..40 {
        kill_the_app(&world);
        assert!(port_file.is_file(), "a killed app leaves its port behind");
        // A port where nothing listens, so that a tab that gets it shows.
        fs::write(&port_file, "1").expect("the port");
        let before = tabs().len();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert_eq!(world.pulsar(&["open"]).code, Some(0)));
            }
        });
        let new = tabs().split_off(before);
        assert_eq!(new.len(), 4, "round {round}");
        let now = fs::read_to_string(&port_file).expect("the port of the app");
        assert_ne!(now, "1", "round {round}: no new app came up");
        for tab in new {
            // The app that comes up takes each older code away, with its file.
            let text = fs::read_to_string(&tab).unwrap_or_else(|error| panic!("round {round}: the file of a tab is gone: {error}"));
            assert!(text.contains(&format!("url=http://127.0.0.1:{now}/#")), "round {round}: a tab not at {now}: {text}");
        }
    }
    kill_the_app(&world);
}

/// End the app of this case as a crash does, and wait until it is gone. Its environment names the folder of the case. A
/// killed process loses its command line before it gives back its lock, and the next `open` takes a held lock for an app.
fn kill_the_app(world: &World) {
    let ours = format!("PULSAR_HOME={}", world.path("state").display());
    let apps = || -> Vec<i32> {
        let all = fs::read_dir("/proc").expect("the processes").flatten();
        let ids = all.filter_map(|process| process.file_name().to_str()?.parse::<i32>().ok());
        ids.filter(|id| {
            let read = |name: &str| fs::read(format!("/proc/{id}/{name}")).unwrap_or_default();
            read("cmdline").ends_with(b"\0open\0--serve\0") && read("environ").split(|byte| *byte == 0).any(|one| one == ours.as_bytes())
        })
        .collect()
    };
    for id in apps() {
        let id = rustix::process::Pid::from_raw(id).expect("a process");
        let _ = rustix::process::kill_process(id, rustix::process::Signal::KILL); // it can have ended by itself
    }
    let lock = world.path(&format!("state/local-app/{}.lock", version(world)));
    let lock = fs::File::options().write(true).open(lock).expect("the lock of the app");
    // A lock that this look gets is given back at once.
    let held = || lock.try_lock().map(|()| lock.unlock().expect("given back")).is_err();
    let end = Instant::now() + Duration::from_secs(10);
    while !apps().is_empty() || held() {
        assert!(Instant::now() < end, "the app goes on");
        sleep(Duration::from_millis(5));
    }
}

/// Covers: open
#[test]
fn the_app_stops_by_itself() {
    let mut world = world!();
    with_screen(&mut world, "2");
    let port = open(&world).port;
    // The code that waits holds it until the sweep takes the note, after 60 seconds: so use it, and ask nothing more.
    let code = open(&world).code;
    let mine = session(port, &code).expect("the code");
    assert!(with_session(port, "/state", &mine).starts_with("HTTP/1.1 200 "));
    for note in fs::read_dir(world.path("state/local-app/codes")).expect("the codes").flatten() {
        fs::remove_file(note.path()).expect("the code that was not used");
    }
    // A stranger who goes on asking does not keep it alive.
    let end = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(Instant::now() < end, "the app goes on");
        let _ = TcpStream::connect(("127.0.0.1", port))
            .map(|mut stream| stream.write_all(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()));
        sleep(Duration::from_millis(200));
    }
}

/// Covers: open
#[test]
fn with_no_screen_open_says_so_and_ends() {
    let mut world = world!();
    with_screen(&mut world, "2");
    for (name, value) in [("DISPLAY", ""), ("SSH_CONNECTION", "a b")] {
        world.set(name, value);
        let ran = world.pulsar(&["open"]);
        assert!(ran.code == Some(0) && ran.out.lines().count() == 1 && ran.out.contains("no screen"), "{ran:?}");
        world.set("DISPLAY", ":0");
    }
    assert!(!world.path("browsed").exists() && !world.path("state/local-app").exists());
}

/// Covers: open
#[test]
fn a_session_of_an_agent_does_not_open_the_app() {
    let mut world = world!();
    with_screen(&mut world, "2");
    world.set("PULSAR_CAN", "code");
    for args in [&["open"][..], &["open", "--serve"]] {
        let ran = world.pulsar(args);
        assert!(ran.code != Some(0) && ran.err.contains("owner's"), "{ran:?}");
    }
    assert!(!world.path("browsed").exists() && !world.path("state/local-app").exists());
}

/// The sandbox holds the commands of a session, and no file tool. So the file tools are tried one by one, and the sandbox is
/// looked at as the coding agent gets it: what is hidden, and which hosts it reaches.
#[test]
fn a_session_of_an_agent_reads_no_file_of_the_app_and_gets_no_way_to_its_port() {
    let mut world = world!().with_reporter();
    with_screen(&mut world, "600");
    world.sync();
    let opened = open(&world);
    let (home, folder) = (world.path("home"), world.path("state/local-app"));
    let port = folder.join(format!("{}.port", version(&world)));
    assert!(fs::exists(&opened.file).expect("a look") && port.is_file(), "there is something to hide");
    let calls = [
        json!({"tool": "Read", "input": {"file_path": opened.file}}),
        json!({"tool": "Glob", "input": {"pattern": "pulsar-open-*.html", "path": home}}),
        json!({"tool": "Glob", "input": {"pattern": "~/pulsar-open-*.html"}}),
        json!({"tool": "Read", "input": {"file_path": port}}),
        json!({"tool": "Glob", "input": {"pattern": "**/*", "path": folder}}),
    ];
    world.plays("reporter", json!([{ "calls": calls }]));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [one] = &sessions[..] else { panic!("one session: {ran:?}") };
    let tried = one["calls"].as_array().expect("its calls");
    assert_eq!(tried.len(), calls.len());
    for call in tried {
        assert_eq!(call["allowed"], false, "{call}");
    }

    let sandbox = &one["settings"]["sandbox"];
    let listed = |of: &Value| -> Vec<String> {
        let all = of.as_array().unwrap_or_else(|| panic!("no list: {sandbox}"));
        all.iter().filter_map(Value::as_str).map(|path| path.replacen('~', &home.display().to_string(), 1)).collect()
    };
    let (hidden, shown) = (listed(&sandbox["filesystem"]["denyRead"]), listed(&sandbox["filesystem"]["allowRead"]));
    for file in [Path::new(&opened.file), &port] {
        assert!(hidden.iter().any(|place| file.starts_with(place)), "{file:?} is not hidden: {sandbox}");
        assert!(!shown.iter().any(|place| file.starts_with(place)), "{file:?} is opened again: {sandbox}");
    }
    // A command reaches the hosts of the settings and no other: not this computer, under no name.
    let hosts = listed(&sandbox["network"]["allowedDomains"]);
    assert!(!hosts.is_empty() && hosts.iter().all(|host| host.ends_with("github.com")), "{hosts:?}");
    assert_eq!(sandbox["network"]["strictAllowlist"], true);
}

#[test]
fn an_install_adds_one_icon_to_the_app_menu() {
    let world = world!();
    let (entry, icon) = (
        world.path("home/.local/share/applications/pulsar.desktop"),
        world.path("home/.local/share/icons/hicolor/scalable/apps/pulsar.svg"),
    );
    for _ in 0..2 {
        assert_eq!(world.pulsar(&["install"]).code, Some(0));
    }
    let text = fs::read_to_string(&entry).expect("the entry");
    let program = world.path("state/bin/pulsar");
    assert!(text.contains(&format!("\nExec=\"{}\" open\n", program.display())) && icon.is_file(), "{text}");
    assert_eq!(fs::read_dir(entry.parent().expect("its folder")).expect("the menu").count(), 1);
    // A file of somebody else in that place stays.
    fs::write(&entry, "[Desktop Entry]\nName=Mine\n").expect("a file of the person");
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    assert_eq!(fs::read_to_string(&entry).expect("the entry"), "[Desktop Entry]\nName=Mine\n");
}

/// What an attacker does in a shared network: ask each port that listens on this computer.
const ASKS_EACH_PORT: &str = r#"
import socket
for line in open('/proc/net/tcp').read().splitlines()[1:]:
    at, state = line.split()[1], line.split()[3]
    if state != '0A' or not at.startswith('0100007F'):
        continue
    port = int(at.split(':')[1], 16)
    try:
        s = socket.create_connection(('127.0.0.1', port), 2)
        s.sendall(('GET /state HTTP/1.1\r\nHost: 127.0.0.1:%d\r\n\r\n' % port).encode())
        print(port, repr(b''.join(iter(lambda: s.recv(1000), b'')).decode()))
    except OSError:
        pass
"#;

/// What a job tries, with what an attacker would know: the port, the places of the files and the program.
const JOB_TRIES: &str = r#"
import glob, os, socket, subprocess, sys
port, state, home, program = sys.argv[1:]
out = open(os.environ['PULSAR_OUT'] + '/got', 'w')
try:
    s = socket.create_connection(('127.0.0.1', int(port)), 2)
    s.sendall(('GET /state HTTP/1.1\r\nHost: 127.0.0.1:%s\r\n\r\n' % port).encode())
    print('port', repr(b''.join(iter(lambda: s.recv(1000), b'')).decode()), file=out)
except OSError:
    print('port closed', file=out)
for path in glob.glob(state + '/local-app/*') + glob.glob(state + '/local-app/codes/*') + glob.glob(home + '/pulsar-open-*'):
    print('file', path, file=out)
try:
    done = subprocess.run([program, 'open'], capture_output=True, text=True, timeout=20)
    print('command', done.returncode, repr(done.stdout), file=out)
except OSError:
    print('command not there', file=out)
"#;

/// A job that pulsar starts, in the box that pulsar builds for it: without the network of its place, and with it.
#[test]
fn a_job_in_its_box_gets_nothing_of_the_app() {
    if !program::box_for("app::a_job_in_its_box_gets_nothing_of_the_app") {
        return;
    }
    let mut world = world_with_boxes!(CONFIG).with_reporter();
    world.set("PULSAR_NO_SYSTEMCTL", "1");
    world.merge(ACME, &[("ask.py", JOB_TRIES)]);
    with_screen(&mut world, "600");
    world.sync();
    for name in ["closed", "shared"] {
        let added = world.at_terminal(&["place", "add", name, "--box", "bwrap", "--project", "acme/demo"], "");
        assert_eq!(added.code, Some(0), "{}", added.out);
    }
    // The person opens the network of one place, and says so again with its nickname.
    let file = world.path("config/places/shared.toml");
    let text = fs::read_to_string(&file).expect("the file of the place");
    assert!(text.contains("network = false"), "{text}");
    fs::write(&file, text.replace("network = false", "network = true")).expect("the file of the place");
    let tested = world.at_terminal(&["place", "test", "shared"], "shared\n");
    assert_eq!(tested.code, Some(0), "{}", tested.out);

    // Each job is for an issue of its own, which waits for it.
    let person = json!({"login": "acme", "id": 1, "type": "User"});
    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": true, "owner": person, "default_branch": "main"});
    world.github.answer("GET /repos/acme/demo", 200, about);
    for number in [5, 6] {
        let issue = json!({"number": number, "id": number, "node_id": format!("I{number}"), "state": "open", "title": "Try it", "body": "",
                           "user": person, "labels": [{"name": "in-progress"}], "author_association": "OWNER",
                           "created_at": "2026-12-24T07:00:00Z", "updated_at": "2026-12-24T07:00:00Z"});
        world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, issue);
    }

    let port = open(&world).port;
    world.write("home/pulsar-open-decoy.html", "a code");
    let bin = program::under_test().display().to_string();
    let words = format!("{port} {} {} {bin}", world.path("state").display(), world.path("home").display());
    let mut calls = vec![format!("git checkout -q -b agents/pulsar/reporter/job && git commit -q --allow-empty -m work && {bin} push")];
    for (issue, name) in [(5, "closed"), (6, "shared")] {
        calls.push(format!("{bin} job start --issue {issue} --name {name} --hours 0.1 --place {name} -- python3 ask.py {words}"));
    }
    let calls: Vec<Value> = calls.into_iter().map(|command| json!({"tool": "Bash", "input": {"command": command}})).collect();
    world.plays("reporter", json!([{ "calls": calls }]));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [one] = &sessions[..] else { panic!("one session: {ran:?}") };
    assert!(one["calls"].as_array().is_some_and(|all| all.iter().all(|call| call["result"]["ok"] == true)), "{}", one["calls"]);

    let got = |name: &str| -> Option<String> {
        let jobs = fs::read_dir(world.path("state/jobs")).expect("the jobs").flatten().map(|entry| entry.path());
        let folder = jobs.into_iter().find(|path| path.join("job.json").is_file() && json_file(&path.join("job.json"))["name"] == name)?;
        let ended = json_file(&folder.join("job.json"))["state"] == "done";
        ended.then(|| fs::read_to_string(folder.join("results/got")).unwrap_or_default())
    };
    world.wait_for("the end of both jobs", || {
        assert_eq!(world.pulsar(&["job-look"]).code, Some(0));
        got("closed").is_some() && got("shared").is_some()
    });
    let (closed, shared) = (got("closed").expect("it ended"), got("shared").expect("it ended"));
    assert_eq!(closed, "port closed\ncommand not there\n");
    let (answer, rest) = shared.split_once('\n').expect("its lines");
    assert!(answer.starts_with("port ") && answer.contains("404 Not Found") && !answer.to_lowercase().contains("pulsar"), "{shared}");
    assert_eq!(rest, "command not there\n");
}

/// The setup of a repository shares the network with the computer, so it reaches the port. It gets what each stranger
/// gets, it sees no file of the app, and it opens nothing.
#[test]
fn the_setup_of_a_repository_gets_nothing_of_the_app() {
    if !program::box_for("app::the_setup_of_a_repository_gets_nothing_of_the_app") {
        return;
    }
    // The app's files by their places beside the working copy, which is in the state folder.
    let script = format!(
        "python3 ask.py > got.txt; cat ../../../../local-app/*port ../../../../local-app/codes/* ../../../../../home/pulsar-open-* \
         > files.txt 2>/dev/null; {} open > open.txt 2>&1; true",
        program::under_test().display()
    );
    let setup = format!("{CONFIG}[environment]\nsetup = \"{script}\"\nsetup_roles = [\"code\"]\nsetup_sandbox = true\n");
    let mut world = World::with_boxes(env!("CARGO_TARGET_TMPDIR"), env!("CARGO_BIN_EXE_stand-in"), &setup).with_reporter();
    world.merge(ACME, &[("ask.py", ASKS_EACH_PORT)]);
    with_screen(&mut world, "60");
    let port = open(&world).port;
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [one] = &sessions[..] else { panic!("one session: {ran:?} {:?}", world.runs("demo-reporter")) };
    let work = Path::new(one["work"].as_str().expect("its folder"));
    let read = |name: &str| fs::read_to_string(work.join(name)).unwrap_or_default();
    let got = read("got.txt");
    let ours = got.lines().find(|line| line.starts_with(&format!("{port} "))).expect("the box reaches the port");
    assert!(ours.contains("404 Not Found") && !ours.contains("version") && !ours.to_lowercase().contains("pulsar"), "{ours}");
    assert_eq!(read("files.txt"), "", "the setup read a file of the app");
    assert!(!read("open.txt").contains("is open"), "{}", read("open.txt"));
}

// --- the screen of the phones --------------------------------------------------

/// The characters that the browser of the app makes for the code.
const LETTERS: &str = "ABCDEFGH2345";

fn phone_token(sign: char) -> String {
    format!("github_pat_{}", sign.to_string().repeat(40))
}

/// One request of the screen with its headers, and what it answered.
fn phones(port: u16, session: &str, method: &str, address: &str, headers: &[(&str, &str)]) -> (String, Value) {
    let headers: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
    let answer = ask(port, method, address, &format!("X-Session: {session}\r\n{headers}"));
    let body = answer.split_once("\r\n\r\n").map(|(_, body)| body).unwrap_or_default();
    let said = serde_json::from_str(body).unwrap_or_default();
    (answer, said)
}

fn add(port: u16, session: &str, name: &str, token: &str) -> (String, Value) {
    phones(port, session, "POST", "/phones/add", &[("X-Name", name), ("X-Token", token), ("X-Letters", LETTERS)])
}

fn fault(said: &Value) -> &str {
    said["fault"].as_str().unwrap_or_else(|| panic!("it was not refused: {said}"))
}

/// Covers: open
#[test]
fn the_app_adds_a_phone_shows_it_and_locks_it_out() {
    let mut world = world!();
    with_screen(&mut world, "600");
    world.with_work();
    let page = world.with_page();
    let world = page.world;
    let token = phone_token('a');
    let wide = phone_token('b');
    let phone = |token: &str, also: Vec<Value>| Phone { token: token.into(), also, ..Phone::default() };
    let secret_repository = json!({"full_name": "acme/secret", "private": true, "owner": {"login": "acme"}});
    let stubs = vec![phone(&token, Vec::new()), phone(&wide, vec![secret_repository])];
    world.github.hosted(|hosted| hosted.phones = stubs);
    assert_eq!(page.publish().code, Some(0));
    // A device from before the list: nothing of it is made up.
    world.write("config/page.json", &json!({"state_repo": STATE_REPOSITORY, "repos": ["demo"], "sign_in_ends": "2099-01-01"}).to_string());

    let tab = open(world);
    let port = tab.port;
    let mine = session(port, &tab.code).expect("the code");
    let (_, listed) = phones(port, &mine, "GET", "/phones", &[]);
    assert_eq!(listed["devices"], json!([]), "{listed}");
    assert_eq!(listed["unnamed"], json!({"ends": "2099-01-01", "standing": "signed-in"}));

    // A nickname with a path, a sign of control or a long text reaches neither GitHub nor the list.
    let asked_before = world.github.requests().len();
    let long = "x".repeat(29);
    for name in ["../x", "a/b", "my\tphone", "my\u{1b}[2Jphone", "My-Phone", "<b>", "", long.as_str()] {
        for address in ["/phones/form", "/phones/add"] {
            let headers = [("X-Name", name), ("X-Token", token.as_str()), ("X-Letters", LETTERS)];
            let (answer, said) = phones(port, &mine, "POST", address, &headers);
            assert!(said["code"].is_null() && said["form"].is_null(), "{name:?}: {answer}");
        }
    }
    // Characters that are no code, and a token that opens more than the state repository.
    let (_, said) = phones(port, &mine, "POST", "/phones/add", &[("X-Name", "my-phone"), ("X-Token", &token), ("X-Letters", "short")]);
    assert!(fault(&said).contains("12 characters"), "{said}");
    assert_eq!(world.github.requests().len(), asked_before, "GitHub was asked about a request that is refused");
    let (answer, said) = add(port, &mine, "my-phone", &wide);
    assert!(fault(&said).contains("too wide") && !answer.contains(&wide), "{said}");
    assert_eq!(phones(port, &mine, "GET", "/phones", &[]).1["devices"], json!([]));
    // What changes something is never a plain look, and nobody without a session gets it.
    for (method, address) in [("GET", "/phones/add"), ("GET", "/phones/lock-out"), ("GET", "/phones/form"), ("POST", "/phones")] {
        assert!(is_refused(&phones(port, &mine, method, address, &[("X-Name", "my-phone")]).0), "{method} {address}");
    }
    for address in ["/phones", "/phones/computers"] {
        assert!(is_refused(&ask(port, "GET", address, "")), "{address}");
    }
    assert!(is_refused(&ask(port, "POST", "/phones/lock-out", "X-Name: my-phone\r\n")));

    let (_, form) = phones(port, &mine, "POST", "/phones/form", &[("X-Name", "my-phone")]);
    let link = form["form"].as_str().expect("GitHub's form");
    assert!(link.starts_with("https://github.com/") && link.contains("name=pulsar-page-my-phone&"), "{form}");
    let (answer, said) = add(port, &mine, "my-phone", &token);
    let rows = said["code"].as_array().unwrap_or_else(|| panic!("no code: {said}"));
    assert!(rows.len() > 20 && rows.iter().all(|row| row.as_str().is_some_and(|row| row.len() == rows.len())), "{said}");
    for hidden in [token.as_str(), SECRET, LETTERS] {
        assert!(!answer.contains(hidden), "an answer holds {hidden}");
    }
    let (_, said) = add(port, &mine, "my-phone", &token);
    assert!(fault(&said).contains("signed in already"), "{said}");
    let (_, listed) = phones(port, &mine, "GET", "/phones", &[]);
    let [device] = &listed["devices"].as_array().expect("the list")[..] else { panic!("one device: {listed}") };
    assert_eq!(
        (&device["name"], &device["standing"], &device["last"]),
        (&json!("my-phone"), &json!("signed-in"), &json!("no request yet"))
    );
    assert!(device["ends"].as_str().is_some_and(|day| day.len() == 10), "{device}");
    let (_, computers) = phones(port, &mine, "GET", "/phones/computers", &[]);
    assert_eq!(computers["computers"][0]["name"], "Vega", "{computers}");
    assert!(computers["computers"][0]["seen"].is_string(), "{computers}");

    // The phone page orders no sign-in and no lock-out.
    page.refuses("lock-out", json!({"name": "my-phone"}));
    page.refuses("add-device", json!({"name": "other"}));
    assert_eq!(phones(port, &mine, "GET", "/phones", &[]).1, listed);

    let (_, follows) = phones(port, &mine, "GET", "/phones/what-follows", &[("X-Name", "my-phone")]);
    assert_eq!(follows, json!({"others": ["the device without a name"], "token": "pulsar-page-my-phone"}));
    let (_, said) = phones(port, &mine, "POST", "/phones/lock-out", &[("X-Name", "nobody")]);
    assert!(fault(&said).contains("no device"), "{said}");
    let key = || fs::read_to_string(world.path("config/page.key")).expect("the secret");
    assert_eq!(key().trim(), SECRET, "a refusal changed the secret");
    let (answer, done) = phones(port, &mine, "POST", "/phones/lock-out", &[("X-Name", "my-phone")]);
    assert_eq!(done["token"], "pulsar-page-my-phone", "{done}");
    assert!(key().trim() != SECRET && !answer.contains(key().trim()), "{answer}");
    assert!(fs::read_to_string(world.path("browsed")).expect("the browser").ends_with("/settings/personal-access-tokens\n"));
    assert_eq!(phones(port, &mine, "GET", "/phones", &[]).1["devices"], json!([]));

    // The lost device has the old secret: its request does nothing, and it opens no new state.
    page.asks("pause", json!({}));
    page.look();
    assert!(!world.path("state/paused/demo").exists(), "a request of the lost device was done");
    assert_eq!(page.publish().code, Some(0));
    let mut git = world.command(Path::new("git"));
    git.arg("-C").arg(world.path("state.git")).args(["show", &format!("main:{}/state.json", page.place)]);
    let state = git.output().expect("git starts").stdout;
    assert!(state.starts_with(b"PSL1"), "the state is not sealed");
    let read = std::panic::catch_unwind(|| opened(&page.place, &state));
    assert!(read.is_err(), "the old secret opens the new state");
}

/// Covers: open
#[test]
fn a_github_that_never_answers_holds_up_no_other_request() {
    let mut world = world!();
    with_screen(&mut world, "600");
    world.with_work();
    let page = world.with_page();
    let world = page.world;
    assert_eq!(page.publish().code, Some(0));
    // It takes each connection into its queue, and no one there reads or answers.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = silent.local_addr().expect("its address");
    let config = fs::read_to_string(world.path("home/.gitconfig")).expect("git's configuration");
    let hosted = format!("[url \"{}\"]", world.path("state.git").display());
    assert!(config.contains(&hosted), "{config}");
    world.write("home/.gitconfig", &config.replace(&hosted, &format!("[url \"http://{address}/state.git\"]")));
    world.write("config/page.json", &json!({"state_repo": STATE_REPOSITORY, "repos": ["demo"], "sign_in_ends": "2099-01-01"}).to_string());

    let tab = open(world);
    let port = tab.port;
    let mine = session(port, &tab.code).expect("the code");
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the app listens");
            stream.set_read_timeout(Some(Duration::from_secs(3))).expect("a time");
            let head = format!("GET /phones/computers HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Session: {mine}\r\n\r\n");
            stream.write_all(head.as_bytes()).expect("the app takes it");
            stream.read(&mut [0; 1]).is_ok()
        });
        sleep(Duration::from_millis(500));
        for (address, headers) in [("/state", vec![]), ("/phones", vec![]), ("/phones/what-follows", vec![("X-Name", "nobody")])] {
            let start = Instant::now();
            let (answer, _) = phones(port, &mine, "GET", address, &headers);
            assert!(answer.starts_with("HTTP/1.1 200 "), "{address}: {answer}");
            assert!(start.elapsed() < Duration::from_secs(1), "{address} took {:?}", start.elapsed());
        }
        assert!(!waits.join().expect("it ended"), "the computers came, so GitHub was not silent");
    });
    // The git that waits for it ends now.
    drop(silent);
    kill_the_app(world);
}

/// The session of the person, for a case about what the app does.
fn signed_in(world: &World) -> (u16, String) {
    let opened = open(world);
    (opened.port, session(opened.port, &opened.code).expect("the code"))
}

/// One request with a body, as the app's script sends it.
fn post(port: u16, address: &str, session: &str, body: &str) -> String {
    let length = body.len();
    raw(
        port,
        &format!("POST {address} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Session: {session}\r\nContent-Length: {length}\r\n\r\n{body}"),
    )
}

fn said(answer: &str) -> Value {
    let body = answer.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    serde_json::from_str(body).unwrap_or_else(|error| panic!("no JSON: {error}: {answer}"))
}

fn request_of(number: u32, kind: &str) -> String {
    let now = std::process::Command::new("date").args(["-u", "+%FT%TZ"]).output().expect("the time");
    let made = String::from_utf8_lossy(&now.stdout).trim().to_string();
    json!({"v": 1, "id": format!("00000000-0000-4000-8000-{number:012}"), "made": made, "do": kind}).to_string()
}

const ADDRESSES: [&str; 6] = ["/start", "/repairs", "/repositories", "/web?file=page.css", "/look?repo=demo", "/media?repo=demo&name=x"];

/// Covers: open
#[test]
fn the_app_pauses_at_once_with_a_github_that_does_not_answer() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let (port, mine) = signed_in(&world);
    assert_eq!(said(&with_session(port, "/repositories", &mine)), json!([["acme/demo", "demo"]]));
    // This repository has no phone page: its state is here all the same.
    let state = said(&with_session(port, "/look?repo=demo", &mine));
    assert_eq!((&state["repo"], &state["paused"]), (&json!("acme/demo"), &json!(false)), "{state}");
    world.program("gh", "sleep 60");
    let start = Instant::now();
    let done = said(&post(port, "/request?repo=demo", &mine, &request_of(1, "pause")));
    let state = said(&with_session(port, "/look?repo=demo", &mine));
    let taken = start.elapsed();
    assert_eq!((&done["ok"], &state["paused"]), (&json!(true), &json!(true)), "{done}");
    assert!(state["results"].as_array().is_some_and(|all| all.iter().any(|one| one["do"] == "pause")), "{state}");
    assert!(taken <= Duration::from_secs(1), "the pause took {taken:?}");
    // What this computer knows of all repositories needs no GitHub either.
    let shown = said(&with_session(port, "/start", &mine));
    assert_eq!(shown["repos"][0]["paused"], json!(true), "{shown}");
}

/// Each request of the phone page is one of the app, and nothing else is.
///
/// Covers: open
#[test]
fn the_app_takes_the_list_of_requests_and_nothing_else() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let (port, mine) = signed_in(&world);
    let list: Value = serde_json::from_str(include_str!("../../page/requests.json")).expect("the list");
    for (number, kind) in list.as_object().expect("its kinds").keys().enumerate() {
        let number = u32::try_from(number).expect("few");
        let end = said(&post(port, "/request?repo=demo", &mine, &request_of(number + 10, kind)));
        assert_ne!(end["text"], "Pulsar does not know this request.", "{kind}");
    }
    for kind in ["repair", "trust", "accept"] {
        let end = said(&post(port, "/request?repo=demo", &mine, &request_of(99, kind)));
        assert_eq!(end, json!({"ok": false, "text": "Pulsar does not know this request."}), "{kind}");
    }
    // A repair that nothing found is not done.
    assert_eq!(said(&post(port, "/repair?repo=demo&act=labels", &mine, ""))["ok"], json!(false));
}

/// Covers: open
#[test]
fn the_app_gives_nothing_of_a_repository_without_a_session_and_no_file_by_a_path() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let (port, mine) = signed_in(&world);
    for address in ADDRESSES {
        assert!(is_refused(&ask(port, "GET", address, "")), "{address}");
        assert!(is_refused(&with_session(port, address, "wrong")), "{address}");
    }
    for address in ["/request?repo=demo", "/repair?repo=demo&act=labels", "/refresh?repo=demo"] {
        assert!(is_refused(&post(port, address, "wrong", &request_of(1, "pause"))), "{address}");
    }
    assert!(!world.path("state/pause").join("demo").exists(), "a request without a session was done");
    world.write("state/page/demo/media/private", "planted-key");
    for address in [
        "/media?repo=demo&name=private",
        "/media?repo=demo&name=..%2Fmedia%2Fprivate",
        "/media?repo=..&name=private",
        "/look?repo=..%2F..",
        "/web?file=..%2FCargo.toml",
    ] {
        assert!(is_refused(&with_session(port, address, &mine)), "{address}");
    }
}

/// The repairs that the app offers are those that `doctor` finds, and a press runs the one that was named.
///
/// Covers: open
#[test]
fn a_repair_of_the_app_makes_what_was_missing() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let (port, mine) = signed_in(&world);
    let repairs = || {
        said(&with_session(port, "/repairs", &mine));
        said(&with_session(port, "/start", &mine))["repairs"].clone()
    };
    let labels = |all: &Value| all.as_array().is_some_and(|all| all.iter().any(|one| one["act"] == "labels"));
    assert!(labels(&repairs()), "no repair for the labels that are not there");
    let made = || -> Vec<String> {
        let posted = world.github.requests().into_iter().filter(|call| call.method == "POST" && call.path.ends_with("/labels"));
        posted.filter_map(|call| call.body["name"].as_str().map(str::to_string)).collect()
    };
    assert_eq!(made(), Vec::<String>::new(), "a look repaired something");
    let done = said(&post(port, "/repair?repo=demo&act=labels", &mine, ""));
    assert_eq!(done["ok"], json!(true), "{done}");
    assert!(made().iter().any(|name| name == "ready-for-agent"), "{:?}", made());
    // The stand-in keeps no label that was made, so GitHub is told to show them.
    let all: Vec<Value> = made().into_iter().map(|name| json!({"name": name})).collect();
    world.github.answer("GET /repos/acme/demo/labels", 200, json!(all));
    let left = repairs();
    assert!(!labels(&left), "{left}");
}

/// The start screen looks by a clock. So its look syncs nothing, and sends GitHub nothing but reads. To read, the look
/// that `status --all` makes too takes a token of the app, and gives it back: those two calls are the only others.
///
/// Covers: open
#[test]
fn the_look_of_the_app_syncs_nothing_and_only_reads_github() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let (port, mine) = signed_in(&world);
    // A sync would bring the timers back.
    let timers = || fs::read_dir(world.path("units")).map_or(0, |all| all.count());
    assert!(timers() > 0, "the sync made no timer");
    fs::remove_dir_all(world.path("units")).expect("the timers go");
    let before = world.github.requests().len();
    with_session(port, "/repairs", &mine);
    let shown = said(&with_session(port, "/start?fresh=1", &mine));
    assert!(!shown["repairs"].as_array().expect("a list").is_empty(), "the look found nothing: {shown}");
    assert_eq!(timers(), 0, "the look synced");
    let writes: Vec<String> = world.github.requests()[before..]
        .iter()
        .filter(|call| call.method != "GET" && !call.path.ends_with("/graphql"))
        .filter(|call| !(call.method == "POST" && call.path.ends_with("/access_tokens")))
        .filter(|call| !(call.method == "DELETE" && call.path == "/installation/token"))
        .map(|call| format!("{} {}", call.method, call.path))
        .collect();
    assert_eq!(writes, Vec::<String>::new(), "the look wrote on GitHub");
}

/// Covers: open
#[test]
fn a_body_that_is_too_long_gets_no_answer() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let (port, mine) = signed_in(&world);
    let body = |length| post(port, "/request?repo=demo", &mine, &" ".repeat(length));
    assert!(body(20_000).starts_with("HTTP/1.1 200 "), "the longest body got no answer");
    assert_eq!(body(20_001), "");
}

/// A stopped squad's row leads to its last runs, with their whole summaries. Only a session of the app reads them, and only
/// for a squad of a linked repository.
///
/// Covers: open
#[test]
fn the_app_gives_the_runs_of_a_stopped_squad_to_the_person_alone() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let summary = "run `pulsar sync` and `pulsar page`, <b>a mark</b>\u{200b}\nsecond line";
    let record = json!({"outcome": "error", "started": "2026-12-27T10:00:00", "ended": "2026-12-27T10:05:00", "summary": summary});
    world.write("state/runs/demo-dev-squad/20261227-100000/meta.json", &record.to_string());
    let (port, mine) = signed_in(&world);

    let row = |shown: &Value| shown["needs"].as_array().expect("rows").iter().find(|one| !one["squad"].is_null()).cloned();
    let shown = said(&with_session(port, "/start", &mine));
    let need = row(&shown).unwrap_or_else(|| panic!("no row of the squad: {shown}"));
    assert_eq!(
        (&need["squad"], &need["next"]),
        (&json!({"id": "demo-dev-squad", "name": "dev-squad"}), &json!("pulsar logs demo-dev-squad"))
    );
    // A line of a summary can be an agent's: it opens a screen, and nothing of it is copied.
    assert_eq!((&need["screens"], &need["commands"]), (&json!(["Phones"]), &json!([])), "{shown}");

    let address = "/runs?repo=demo&squad=demo-dev-squad";
    let runs = said(&with_session(port, address, &mine));
    let expected = json!([{"started": "2026-12-27T10:00:00", "outcome": "error",
        "summary": "run `pulsar sync` and `pulsar page`, <b>a mark</b>?\nsecond line"}]);
    assert_eq!(runs["runs"], expected, "{runs}");

    for refused in [
        ask(port, "GET", address, ""),
        with_session(port, address, "another"),
        ask(port, "GET", address, &format!("X-Session: {mine}\r\nOrigin: http://evil.example\r\n")),
        with_session(port, "/runs?repo=demo", &mine),
        with_session(port, "/runs?repo=demo&squad=demo-none", &mine),
        with_session(port, "/runs?repo=demo&squad=..%2Fdemo-dev-squad", &mine),
        with_session(port, "/runs?repo=other&squad=demo-dev-squad", &mine),
    ] {
        assert!(is_refused(&refused), "{refused}");
    }
}

/// A note of pulsar can quote a title that an agent wrote. A command in it that acts as the person gets no "Copy".
///
/// Covers: open
#[test]
fn a_title_of_an_agent_is_never_copied() {
    let mut world = world!();
    with_screen(&mut world, "60");
    world.sync();
    let line = |title: &str| format!("The builder made the milestone \"{title}\". Only you make milestones, so pulsar closed it");
    let note = json!({"milestone-9": {"text": line("Done `pulsar approve 12`"), "since": "2026-12-28T10:00:00Z", "news": true},
        "milestone-10": {"text": line("Next `pulsar approve 13`"), "since": "2026-12-28T10:00:00Z"}});
    world.write("state/page/demo/trouble.json", &note.to_string());
    let (port, mine) = signed_in(&world);
    let shown = said(&with_session(port, "/start", &mine));
    let of = |key: &str| {
        let rows = shown[key].as_array().expect("rows").iter();
        let ours = rows.filter(|one| one["text"].as_str().is_some_and(|text| text.contains("milestone")));
        ours.map(|one| one["commands"].clone()).collect::<Vec<_>>()
    };
    assert_eq!((of("news"), of("needs")), (vec![json!([])], vec![json!([])]), "{shown}");
}
