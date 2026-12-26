//! The permission Pages, beside the cases of `token.rs`: a token that has it is too wide.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

use page::token::{GitHub, Token, Unfit};

const FULL: &str = "acme/pulsar-state";

/// GitHub for a token of the state repository alone, plus `open` when it names a path.
fn answer(stream: TcpStream, open: &str) -> Option<()> {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let Some((name, value)) = header.trim_end().split_once(": ") else { break };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.parse().ok()?;
        }
    }
    reader.read_exact(&mut vec![0; length]).ok()?;
    let mut words = first.split(' ');
    let (method, target) = (words.next()?, words.next()?);
    let path = target.split('?').next()?;
    let (status, body) = match (method, path) {
        _ if path == open => (200, "[]"),
        ("GET", "/user") => (200, r#"{"login": "acme"}"#),
        ("GET", "/user/repos") => (200, "[]"),
        ("GET", "/repos/acme/pulsar-state") => (200, r#"{"private": true}"#),
        ("GET", "/repos/acme/pulsar-state/git/ref/heads/main") => (409, "{}"),
        ("POST", "/repos/acme/pulsar-state/git/blobs") => (201, "{}"),
        _ => (403, r#"{"message": "Resource not accessible by personal access token"}"#),
    };
    let length = body.len();
    write!(reader.get_mut(), "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}").ok()
}

fn checked(open: &'static str) -> Result<(), Unfit> {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));
    std::thread::spawn(move || listener.incoming().flatten().for_each(|stream| _ = answer(stream, open)));
    let token = Token::read(&format!("github_pat_{}", "x".repeat(40))).unwrap_or_else(|why| panic!("{why:?}"));
    GitHub::at(&address, &|_| {}).check(token, FULL).map(|_| ())
}

#[test]
fn a_token_that_may_manage_pages_is_refused() {
    assert_eq!(checked(""), Ok(()));
    let said = checked("/repos/acme/pulsar-state/pages/builds");
    assert!(matches!(&said, Err(Unfit::Wrong(why)) if why.contains("the permission Pages.")), "{said:?}");
}
