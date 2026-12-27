//! `pulsar open` and the local app, from outside: who gets in, and what a stranger, another site and a box get.
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use contract::world::{ACME, CONFIG};
use contract::{World, program, world};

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
    let version = world.pulsar(&["--version"]).out.trim().trim_start_matches("pulsar ").to_string();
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
    let work = std::path::Path::new(one["work"].as_str().expect("its folder"));
    let read = |name: &str| fs::read_to_string(work.join(name)).unwrap_or_default();
    let got = read("got.txt");
    let ours = got.lines().find(|line| line.starts_with(&format!("{port} "))).expect("the box reaches the port");
    assert!(ours.contains("404 Not Found") && !ours.contains("version") && !ours.to_lowercase().contains("pulsar"), "{ours}");
    assert_eq!(read("files.txt"), "", "the setup read a file of the app");
    assert!(!read("open.txt").contains("is open"), "{}", read("open.txt"));
}

/// The box of a job has its own network, or with `network = true` that of the computer, and nothing of the home folder.
#[test]
fn a_box_without_the_home_folder_reaches_the_port_only_with_the_network() {
    if !program::box_for("app::a_box_without_the_home_folder_reaches_the_port_only_with_the_network") {
        return;
    }
    let mut world = world!();
    with_screen(&mut world, "60");
    let port = open(&world).port;
    let asks = format!(
        "import socket\ns = socket.create_connection(('127.0.0.1', {port}), 2)\n\
         s.sendall(b'GET /state HTTP/1.1\\r\\nHost: 127.0.0.1:{port}\\r\\n\\r\\n')\nprint(b''.join(iter(lambda: s.recv(1000), b'')).decode(), end='')"
    );
    for shared in [false, true] {
        let mut boxed = Command::new("bwrap");
        boxed.args(["--unshare-all", "--die-with-parent", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
        boxed.args(shared.then_some("--share-net"));
        for folder in ["/usr", "/bin", "/lib", "/lib64", "/etc"] {
            boxed.args(["--ro-bind-try", folder, folder]);
        }
        let done = boxed.args(["--", "python3", "-c", &asks]).output().expect("bwrap starts");
        let said = String::from_utf8_lossy(&done.stdout);
        if shared {
            assert!(is_refused(&said), "{said:?} {}", String::from_utf8_lossy(&done.stderr));
        } else {
            assert!(!done.status.success() && said.is_empty(), "a box with its own network reached the port: {said}");
        }
    }
}
