use super::*;
use std::sync::mpsc;
use std::thread;

fn own_folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700)).expect("its mode");
    folder
}

#[test]
fn the_page_says_only_its_words() {
    assert_eq!(from_page("hide"), Some(Word::Hide));
    assert_eq!(from_page("drag"), Some(Word::Drag));
    for said in ["", "quit", "show", "Hide", "hide ", "hide\n", "hide;drag", "{\"word\":\"hide\"}"] {
        assert_eq!(from_page(said), None, "{said:?}");
    }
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
