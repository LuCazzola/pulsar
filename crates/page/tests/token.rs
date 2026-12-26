//! The check of a phone's token, against a stand-in for GitHub on this computer.
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use page::seal::Link;
use page::token::{GitHub, Phone, Token, Unfit};
use serde_json::{Value, json};

const FULL: &str = "acme/pulsar-state";

fn text_of_token() -> String {
    format!("github_pat_{}", "x1".repeat(20))
}

/// What GitHub knows of the one token, and what it was asked.
struct Hosted {
    login: &'static str,
    ends: &'static str,
    private: bool,
    writes: bool,
    repositories: Vec<Value>,
    /// Paths that the token opens besides the contents of the state repository.
    more: HashSet<String>,
    /// A path that answers something else first: the status, the headers, and how often.
    first: (String, u16, &'static str, usize),
    /// Where each call is sent on to.
    moved: Option<String>,
    asked: Vec<String>,
}

fn repository(name: &str, private: bool) -> Value {
    json!({"full_name": name, "private": private, "owner": {"login": name.split('/').next()}})
}

impl Hosted {
    fn new() -> Hosted {
        Hosted {
            login: "acme",
            ends: "github-authentication-token-expiration: 2027-03-22 10:00:00 UTC\r\n",
            private: true,
            writes: true,
            repositories: vec![repository(FULL, true), repository("acme/demo", false), repository("team/open", false)],
            more: HashSet::new(),
            first: (String::new(), 0, "", 0),
            moved: None,
            asked: Vec::new(),
        }
    }

    fn opens(path: &str) -> Hosted {
        Hosted { more: HashSet::from([path.to_string()]), ..Hosted::new() }
    }

    /// The status, more headers and the body.
    fn answer(&mut self, method: &str, target: &str, authorization: &str) -> (u16, String, Value) {
        self.asked.push(format!("{method} {target}"));
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let say = |status: u16, body: Value| (status, String::new(), body);
        if let Some(to) = &self.moved {
            return (302, format!("Location: {to}\r\n"), json!({}));
        }
        if authorization != format!("Bearer {}", text_of_token()) {
            return say(401, json!({"message": "Bad credentials"}));
        }
        if path == self.first.0 && self.first.3 > 0 {
            self.first.3 -= 1;
            return (self.first.1, self.first.2.into(), json!({"message": "Not now."}));
        }
        let home = format!("/repos/{FULL}");
        match (method, path) {
            _ if self.more.contains(path) => say(if method == "GET" { 200 } else { 422 }, json!([])),
            ("GET", "/user") => (200, self.ends.into(), json!({"login": self.login})),
            ("GET", "/user/repos") => {
                let page: usize = query.rsplit('=').next().and_then(|page| page.parse().ok()).expect("a page");
                say(200, json!(self.repositories.chunks(100).nth(page - 1).unwrap_or_default()))
            }
            ("GET", _) if path == home => say(200, json!({"private": self.private})),
            ("GET", _) if path == format!("{home}/git/ref/heads/main") => say(409, json!({"message": "Git Repository is empty."})),
            ("POST", _) if path == format!("{home}/git/blobs") && self.writes => say(201, json!({})),
            _ => say(403, json!({"message": "Resource not accessible by personal access token"})),
        }
    }
}

/// Answers one call, and closes the line.
fn serve(stream: TcpStream, hosted: &Mutex<Hosted>) -> Option<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split(' ').map(str::to_string);
    let (method, target) = (words.next()?, words.next()?);
    let (mut length, mut authorization) = (0, String::new());
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let Some((name, value)) = header.trim_end().split_once(": ") else { break };
        match name.to_lowercase().as_str() {
            "content-length" => length = value.parse().ok()?,
            "authorization" => authorization = value.into(),
            _ => {}
        }
    }
    reader.read_exact(&mut vec![0; length]).ok()?;
    let (status, more, body) = hosted.lock().expect("no panic").answer(&method, &target, &authorization);
    let body = body.to_string();
    write!(reader.get_mut(), "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n{more}\r\n{body}", body.len()).ok()
}

/// Its address, and what it is asked from now on.
fn started(hosted: Hosted) -> (String, Arc<Mutex<Hosted>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));
    let hosted = Arc::new(Mutex::new(hosted));
    let shared = Arc::clone(&hosted);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = serve(stream, &shared); // a caller that hangs up early gets no answer
        }
    });
    (address, hosted)
}

fn read(text: &str) -> Token {
    Token::read(text).unwrap_or_else(|why| panic!("{why:?}"))
}

/// The answer of the check, with the last day of a token that is taken, and all that a person heard meanwhile.
fn checked(hosted: Hosted) -> (Result<String, Unfit>, String, Vec<String>) {
    let (address, hosted) = started(hosted);
    let heard = Mutex::new(String::new());
    let tell = |line: &str| heard.lock().expect("no panic").push_str(line);
    let answer = GitHub::at(&address, &tell).check(read(&text_of_token()), FULL).map(|phone| phone.ends().to_string());
    let heard = heard.lock().expect("no panic").clone();
    assert!(!format!("{answer:?}{heard}").contains(&text_of_token()), "a message names the token");
    let asked = hosted.lock().expect("no panic").asked.clone();
    (answer, heard, asked)
}

fn refused(hosted: Hosted, words: &str) {
    match checked(hosted).0 {
        Err(Unfit::Wrong(why)) if why.contains(words) => {}
        other => panic!("{words}: {other:?}"),
    }
}

#[test]
fn a_token_for_the_state_repository_alone_is_taken() {
    let (answer, _, asked) = checked(Hosted::new());
    assert_eq!(answer, Ok("2027-03-22".into()));
    assert!(asked.contains(&"POST /repos/acme/demo/git/refs".into()), "the public repository of the person was tried: {asked:?}");
    assert!(!asked.iter().any(|call| call.contains("team/open")), "nobody writes to a repository of others: {asked:?}");
    let (answer, _, _) = checked(Hosted { ends: "", ..Hosted::new() });
    assert!(answer.is_ok_and(|day| day.len() == 10 && day.starts_with("20")), "GitHub names no day");
}

#[test]
fn a_token_that_is_too_wide_is_refused() {
    let also = |more: Value| Hosted { repositories: [Hosted::new().repositories, vec![more]].concat(), ..Hosted::new() };
    refused(also(repository("acme/secret", true)), "It also opens acme/secret");
    refused(also(repository("team/secret", true)), "It also opens team/secret");
    refused(Hosted::opens("/repos/acme/demo/git/refs"), "It can also change acme/demo");
    let of_the_repository = |path: &str| format!("/repos/{FULL}/{path}");
    for (path, permission) in [
        (of_the_repository("actions/permissions"), "Administration"),
        (of_the_repository("actions/runs"), "Actions"),
        (of_the_repository("actions/secrets"), "Secrets"),
        (of_the_repository("actions/variables"), "Variables"),
        (of_the_repository("labels"), "Issues or Pull requests"),
        (of_the_repository("hooks"), "Webhooks"),
        (of_the_repository("deployments"), "Deployments"),
        (of_the_repository("codespaces"), "Codespaces"),
        (of_the_repository("dependabot/secrets"), "Dependabot secrets"),
        ("/user/emails".into(), "Email addresses"),
        ("/user/keys".into(), "Git SSH keys"),
        ("/user/gpg_keys".into(), "GPG keys"),
        ("/user/ssh_signing_keys".into(), "SSH signing keys"),
        ("/user/codespaces/secrets".into(), "Codespaces user secrets"),
        ("/user/blocks".into(), "Block another user"),
        (of_the_repository(&format!("statuses/{}", "0".repeat(40))), "Commit statuses"),
        ("/gists".into(), "Gists"),
    ] {
        refused(Hosted::opens(&path), &format!("the permission {permission}."));
    }
    // GitHub gives 100 at a time.
    let mut many: Vec<Value> = (0..150).map(|number| repository(&format!("team/{number}"), false)).collect();
    many.push(repository("acme/last", true));
    refused(Hosted { repositories: many, ..Hosted::new() }, "acme/last");
    let mut late: Vec<Value> = (0..150).map(|number| repository(&format!("team/{number}"), false)).collect();
    late.push(repository("acme/late", false));
    let changes = HashSet::from(["/repos/acme/late/git/refs".to_string()]);
    refused(Hosted { repositories: late, more: changes, ..Hosted::new() }, "It can also change acme/late");
    let public = (0..501).map(|number| repository(&format!("acme/{number}"), false)).collect();
    refused(Hosted { repositories: public, ..Hosted::new() }, "501 public repositories");
}

#[test]
fn a_token_that_cannot_do_its_work_is_refused() {
    refused(Hosted { login: "eve", ..Hosted::new() }, "is of eve");
    refused(Hosted { private: false, ..Hosted::new() }, "is not private");
    refused(Hosted { first: (format!("/repos/{FULL}"), 404, "", 1), ..Hosted::new() }, "does not open");
    refused(Hosted { writes: false, ..Hosted::new() }, "cannot read and write");
    for text in
        ["", "ghp_abc", "github_pat_short", "github_pat_with a space in the middle of it", &format!("{}\r\nHost: x", text_of_token())]
    {
        assert!(matches!(Token::read(text), Err(Unfit::Wrong(_))), "{text}");
    }
    let (address, _) = started(Hosted::new());
    let another = read(&format!("github_pat_{}", "y".repeat(40)));
    let answer = GitHub::at(&address, &|_| {}).check(another, FULL).map(|phone| phone.ends().to_string());
    assert!(matches!(&answer, Err(Unfit::Wrong(why)) if why.contains("does not know this token")), "{answer:?}");
}

#[test]
fn githubs_limit_is_no_missing_permission() {
    let secrets = format!("/repos/{FULL}/actions/secrets");
    let limited = |headers, times| Hosted { first: (secrets.clone(), 403, headers, times), ..Hosted::opens(&secrets) };
    let (answer, heard, _) = checked(limited("retry-after: 1\r\n", 2));
    assert!(matches!(&answer, Err(Unfit::Wrong(why)) if why.contains("the permission Secrets")), "{answer:?}");
    assert_eq!(heard.matches("a pause of 1 seconds").count(), 2, "{heard}");
    // Too long to wait, or again and again: then nobody knows, and that is no yes.
    for (headers, times) in
        [("retry-after: 3600\r\n", 1), ("x-ratelimit-remaining: 0\r\nx-ratelimit-reset: 9999999999\r\n", 1), ("retry-after: 1\r\n", 9)]
    {
        let (answer, _, _) = checked(limited(headers, times));
        assert!(matches!(&answer, Err(Unfit::Unchecked(why)) if why.to_string().contains("was not checked")), "{headers}: {answer:?}");
    }
}

/// One path for each kind of call that looks for more than Contents: a permission of the repository, one of the account, the
/// two writes, and a public repository.
fn each_kind() -> [String; 5] {
    let of_the_repository = |path: &str| format!("/repos/{FULL}/{path}");
    [
        of_the_repository("actions/secrets"),
        "/user/keys".into(),
        of_the_repository(&format!("statuses/{}", "0".repeat(40))),
        "/gists".into(),
        "/repos/acme/demo/git/refs".into(),
    ]
}

/// The answer for a token that has the permission of `path`, when that path answers `status` first.
fn after(path: &str, status: u16, times: usize) -> Result<String, Unfit> {
    checked(Hosted { first: (path.into(), status, "", times), ..Hosted::opens(path) }).0
}

#[test]
fn a_fault_of_github_is_no_missing_permission() {
    std::thread::scope(|scope| {
        for path in each_kind() {
            scope.spawn(move || {
                let once = after(&path, 502, 1);
                assert!(matches!(&once, Err(Unfit::Wrong(why)) if why.contains("too wide")), "{path}, asked again: {once:?}");
                let always = after(&path, 502, usize::MAX);
                assert!(matches!(&always, Err(Unfit::Unchecked(why)) if why.to_string().contains("502")), "{path}: {always:?}");
            });
        }
        // Before that, a fault says nothing of the token either: the person need not make another one.
        for path in ["/user".into(), format!("/repos/{FULL}"), format!("/repos/{FULL}/git/blobs")] {
            scope.spawn(move || {
                let always = after(&path, 503, usize::MAX);
                assert!(matches!(&always, Err(Unfit::Unchecked(why)) if why.to_string().contains("503")), "{path}: {always:?}");
            });
        }
    });
}

#[test]
fn an_answer_that_pulsar_does_not_know_is_no_missing_permission() {
    for path in each_kind() {
        for status in [204, 301, 400, 401, 410, 451] {
            let answer = after(&path, status, 1);
            assert!(matches!(&answer, Err(Unfit::Unchecked(why)) if why.to_string().contains(&status.to_string())), "{path}: {answer:?}");
        }
    }
    for status in [403, 404] {
        let missing = Hosted { first: ("/user/keys".into(), status, "", 1), ..Hosted::new() };
        assert_eq!(checked(missing).0, Ok("2027-03-22".into()), "{status} is a missing permission");
    }
}

#[test]
fn an_empty_public_repository_leaves_a_doubt() {
    let answer = after("/repos/acme/demo/git/refs", 409, 1);
    let helps = |why: &str| why.contains("acme/demo is empty") && why.contains("first commit");
    assert!(matches!(&answer, Err(Unfit::Unchecked(why)) if helps(&why.to_string())), "{answer:?}");
}

#[test]
fn a_redirect_does_not_take_the_token_along() {
    let (elsewhere, asked) = started(Hosted::new());
    let (answer, _, _) = checked(Hosted { moved: Some(format!("{elsewhere}/user")), ..Hosted::new() });
    assert!(matches!(&answer, Err(Unfit::Wrong(why)) if why.contains("302")), "{answer:?}");
    assert_eq!(asked.lock().expect("no panic").asked, [""; 0]);
}

#[test]
fn no_answer_says_nothing_of_the_token() {
    // Nobody listens on the near end of a connection, and no server of another case gets its port while it is open. A port
    // that is only free again can go to one.
    let far = TcpListener::bind("127.0.0.1:0").expect("a port");
    let near = TcpStream::connect(far.local_addr().expect("its address")).expect("a connection");
    let unheard = near.local_addr().expect("its address");
    let answer =
        GitHub::at(&format!("http://{unheard}"), &|_| {}).check(read(&text_of_token()), FULL).map(|phone| phone.ends().to_string());
    assert!(matches!(&answer, Err(Unfit::Unchecked(why)) if why.to_string().contains("could not be asked")), "{answer:?}");
    let odd = Hosted { repositories: vec![json!({"full_name": "acme/odd"})], ..Hosted::new() };
    assert!(matches!(checked(odd).0, Err(Unfit::Unchecked(_))), "a repository about which GitHub does not say whether it is private");
}

/// Whether a type can be printed. The compiler takes the first answer only where it can.
macro_rules! prints {
    ($type:ty) => {{
        struct Probe<T>(std::marker::PhantomData<T>);
        #[allow(dead_code)]
        impl<T: std::fmt::Debug> Probe<T> {
            const DEBUG: bool = true;
        }
        #[allow(dead_code)]
        impl<T: std::fmt::Display> Probe<T> {
            const DISPLAY: bool = true;
        }
        #[allow(dead_code)]
        trait No {
            const DEBUG: bool = false;
            const DISPLAY: bool = false;
        }
        impl<T> No for Probe<T> {}
        (Probe::<$type>::DEBUG, Probe::<$type>::DISPLAY)
    }};
}

#[test]
fn nothing_prints_a_token() {
    assert_eq!(prints!(String), (true, true), "the question itself works");
    assert_eq!([prints!(Token), prints!(Phone), prints!(Link)], [(false, false); 3]);
}
