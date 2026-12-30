use super::*;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;

/// A program of the test in the place of `pulsar`. `tee` writes it: a child that another test starts at this moment would hold
/// the file open for writing, and Linux starts no such file ("Text file busy").
fn stands_in(folder: &Path, script: &str) -> std::path::PathBuf {
    let file = folder.join("pulsar");
    let mut tee = Command::new("tee").arg(&file).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().expect("tee starts");
    tee.stdin.take().expect("a pipe").write_all(format!("#!/bin/sh\n{script}").as_bytes()).expect("tee reads its input");
    assert!(tee.wait().expect("tee ends").success(), "no program");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).expect("its mode");
    file
}

/// The door to that program, and what it hears.
fn door(folder: &Path, script: &str) -> (Door, mpsc::Receiver<Heard>) {
    let (say, heard) = mpsc::channel();
    (Door::new(stands_in(folder, script), move |what| say.send(what).is_ok()), heard)
}

#[test]
fn a_question_goes_to_pulsar_and_its_answer_comes_back() {
    let folder = own_folder();
    let (mut door, heard) =
        door(folder.path(), "[ \"$*\" = 'open --pipe' ] || exit 1\nwhile read -r line; do echo \"{\\\"got\\\":$line}\"; done\n");
    for id in 0..3 {
        door.ask(&format!("{{\"id\":{id}}}"));
        assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(Heard::Answer(format!("{{\"got\":{{\"id\":{id}}}}}"))));
    }
}

/// What reaches the page is written as a script, so nothing but JSON may pass.
#[test]
fn what_is_no_json_never_reaches_the_page() {
    let folder = own_folder();
    let script = "read -r line\necho 'alert(1)'\necho '{\"a\":1});alert(1);({'\necho '\"text\"'\necho '{\"good\":\"</script>\"}'\n";
    let (mut door, heard) = door(folder.path(), script);
    door.ask("{}");
    assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(Heard::Answer("{\"good\":\"</script>\"}".into())));
    assert!(heard.recv_timeout(Duration::from_millis(200)).is_err());
}

/// Broken words of the page and broken answers of the program: only a whole JSON object on one line ever goes on.
#[test]
fn what_is_broken_on_either_side_goes_no_further() {
    let is_object = |text: &str| !text.contains('\n') && serde_json::from_str::<serde_json::Value>(text).is_ok_and(|one| one.is_object());
    let good = br#"{"id":1,"ask":{"pause":{"repo":"demo"}},"answer":["</script>",null]}"#;
    let mut lines = Vec::new();
    for seed in 1..=2_000 {
        let broken = generate::hostile::broken(&mut generate::Seeded::new(seed), good);
        if let Some(Said::Ask(line)) = from_page(&String::from_utf8_lossy(&broken)) {
            assert!(is_object(&line) && line.len() < ASK_MOST, "seed {seed}: {line:?}");
        }
        lines.extend(broken);
        lines.push(b'\n');
    }
    lines.extend(b"{\"last\":true}\n");
    let folder = own_folder();
    fs::write(folder.path().join("said"), &lines).expect("a file");
    let (mut door, heard) = door(folder.path(), &format!("read -r line\ncat '{}'\nread -r line\n", folder.path().join("said").display()));
    door.ask("{}");
    loop {
        let Ok(Heard::Answer(answer)) = heard.recv_timeout(Duration::from_secs(20)) else { panic!("the last answer never came") };
        assert!(is_object(&answer), "{answer:?}");
        if answer == "{\"last\":true}" {
            return;
        }
    }
}

#[test]
fn a_pulsar_that_ended_is_started_again_and_an_open_question_is_told() {
    let folder = own_folder();
    let (mut answers, heard) = door(folder.path(), "read -r line\necho \"$line\"\n");
    for id in 1..4 {
        answers.ask(&format!("{{\"id\":{id}}}"));
        assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(Heard::Answer(format!("{{\"id\":{id}}}"))));
        // Its end after the answer is no fault, and says nothing.
        assert!(heard.recv_timeout(Duration::from_millis(200)).is_err());
    }
    let folder = own_folder();
    let (mut silent, heard) = door(folder.path(), "read -r line\n");
    for _ in 0..2 {
        silent.ask("{}");
        assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(Heard::Gone));
    }
}

#[test]
fn without_a_pulsar_the_window_hears_it() {
    let folder = own_folder();
    let (say, heard) = mpsc::channel();
    Door::new(folder.path().join("none"), move |what| say.send(what).is_ok()).ask("{}");
    assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(Heard::Gone));
}

fn own_folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700)).expect("its mode");
    folder
}

#[test]
fn the_page_says_only_its_words_and_whole_questions() {
    assert_eq!(from_page("hide"), Some(Said::Word(Word::Hide)));
    assert_eq!(from_page("drag"), Some(Said::Word(Word::Drag)));
    assert_eq!(from_page("renew"), Some(Said::Word(Word::Renew)));
    assert_eq!(from_page("again"), Some(Said::Word(Word::Again)));
    for said in ["", "quit", "show", "Hide", "hide ", "hide\n", "hide;drag", "\"hide\"", "[1]", "1", "{\"id\":1", "{} {}"] {
        assert_eq!(from_page(said), None, "{said:?}");
    }
    assert_eq!(from_page("{\"id\":1,\n\"ask\":\"a\\nb\"}"), Some(Said::Ask("{\"ask\":\"a\\nb\",\"id\":1}".into())));
    assert_eq!(from_page(&format!("{{\"ask\":\"{}\"}}", "x".repeat(ASK_MOST))), None);
}

#[test]
fn the_window_opens_its_one_page_and_no_other_address() {
    assert!(may_open(PAGE));
    let others = [
        "pulsar://client/client.js",
        "pulsar://client@example.invalid/",
        "pulsar://other/",
        "https://example.invalid/",
        "http://127.0.0.1/",
        "file:///etc/hostname",
        "javascript:alert(1)",
        "data:text/html,x",
        "about:blank",
        "",
    ];
    for address in others {
        assert!(!may_open(address), "{address}");
    }
}

#[test]
fn only_the_files_in_the_program_are_there() {
    for path in ["/", "/client.css", "/client.js", "/text.woff2", "/display.woff2"] {
        assert!(file(path).is_some_and(|(_, body)| !body.is_empty()), "{path}");
    }
    for path in ["", "/index.html", "/../Cargo.toml", "/etc/hostname", "//client.js", "/client.js/", "/%63lient.js"] {
        assert!(file(path).is_none(), "{path}");
    }
}

/// The policy lets nothing stand in the page itself, so a text that gets there by mistake runs nothing.
#[test]
fn the_page_holds_no_script_and_no_style_and_names_no_address() {
    assert!(!POLICY.contains("unsafe") && !POLICY.contains('*') && !POLICY.contains("http"));
    let page = include_str!("../ui/index.html");
    assert!(!page.contains("<style") && !page.contains(" style=") && !page.contains(" onclick="));
    assert_eq!(page.matches("<script").count(), page.matches("<script src=\"client.js\"").count());
    let all = [page, include_str!("../ui/client.css"), include_str!("../ui/client.js")].concat().replace("http://www.w3.org/2000/svg", "");
    for bad in ["http:", "https:", "innerHTML", "eval(", "url(//"] {
        assert!(!all.contains(bad), "{bad}");
    }
}

#[test]
fn a_second_start_shows_the_first_window() {
    let folder = own_folder();
    let Start::First(listener) = start(folder.path()).expect("the first start") else { panic!("nobody was there") };
    let (say, heard) = mpsc::channel();
    thread::spawn(move || listen(&listener, |word| say.send(word).is_ok()));
    // Another word, half a word and silence do nothing, and the next start is still heard.
    let socket = folder.path().join("pulsar-client.sock");
    for said in [&b"quit"[..], b"sh", b""] {
        UnixStream::connect(&socket).expect("the first one").write_all(said).expect("a text");
    }
    let _silent = UnixStream::connect(&socket).expect("the first one");
    // This process holds the lock, and another file handle of it is refused as one of another process is.
    assert!(matches!(start(folder.path()).expect("the second start"), Start::Shown));
    assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok(Word::Show));
    assert!(heard.recv_timeout(Duration::from_millis(200)).is_err(), "something else was heard");
}

#[test]
fn many_starts_at_one_moment_give_one_window() {
    let folder = own_folder();
    let starts: Vec<_> = (0..8)
        .map(|_| {
            let path = folder.path().to_owned();
            thread::spawn(move || start(&path).expect("a start"))
        })
        .collect();
    // The listeners stay open until all have started.
    let all: Vec<_> = starts.into_iter().map(|start| start.join().expect("a thread")).collect();
    assert_eq!(all.iter().filter(|start| matches!(start, Start::First(_))).count(), 1);
}

#[test]
fn a_socket_that_a_killed_client_left_does_not_stop_the_next() {
    let folder = own_folder();
    drop(UnixListener::bind(folder.path().join("pulsar-client.sock")).expect("a socket"));
    assert!(matches!(start(folder.path()).expect("a start"), Start::First(_)));
}

#[test]
fn a_folder_that_others_can_open_is_refused() {
    let folder = own_folder();
    for mode in [0o755, 0o770, 0o701] {
        fs::set_permissions(folder.path(), fs::Permissions::from_mode(mode)).expect("its mode");
        assert_eq!(start(folder.path()).expect_err("an open folder").kind(), io::ErrorKind::PermissionDenied, "{mode:o}");
    }
    let own = own_folder();
    let link = own.path().join("link");
    std::os::unix::fs::symlink(own.path(), &link).expect("a link");
    assert!(start(&link).is_err(), "a link in its place");
}

#[test]
fn after_another_version_is_installed_the_next_question_goes_to_a_new_child() {
    let folder = own_folder();
    let (mut door, heard) = door(folder.path(), "while read -r line; do echo \"{\\\"child\\\":$$}\"; done\n");
    let ask = |door: &mut Door| {
        door.ask("{}");
        heard.recv_timeout(Duration::from_secs(20)).expect("an answer")
    };
    let first = ask(&mut door);
    assert_eq!(ask(&mut door), first, "one child answers both");
    door.renew();
    let second = ask(&mut door);
    assert!(matches!(second, Heard::Answer(_)) && second != first, "{second:?}");
}
